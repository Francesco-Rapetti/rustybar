//! Where the text cursor of an app is on the screen, as Accessibility says it: for what shows by
//! the text being typed (the hints of the compose key).
//!
//! Which element has the keyboard is asked of the system-wide element, not of the app in front:
//! a panel may take the keyboard without its app coming in front (Raycast, Spotlight), and then
//! the app in front is the one behind it. Only when that has no answer is the app in front asked.
//!
//! The element is then asked where its cursor is, in the ways apps answer: the bounds of its selected text
//! markers (the pages of WebKit and of Chromium, which answers the bounds of a range with an empty
//! rectangle at the bottom of the screen), then the bounds of the characters beside its selected
//! range (AppKit's text, which puts an empty range a line higher than the cursor is), and at last
//! the element itself, when it's a field of a line or two. Every answer is checked, as some are no
//! place at all.
//!
//! An app made with Electron or Chromium (Claude, VS Code, Slack, a browser) keeps its pages from
//! Accessibility until it's asked for them, and has no focused element till then. It's asked, if
//! the config lets (`ask`), with `AXManualAccessibility`, once for each process: from then on it
//! keeps what it shows described for Accessibility, which is some more work for it, and from its
//! next change of focus it answers. Not every app that takes it says it does (Dia has no such
//! attribute, and shows its pages all the same), and one that doesn't know it says nothing: so
//! any app with no focused element is asked. Never with `AXEnhancedUserInterface`, which does
//! the same and more: a window manager then moves the app's windows badly.
//!
//! The answer comes from another process and may take a while, or never come: `locate` is for a
//! thread that may wait, never the main one, and gives up on a question after `TIMEOUT`.

use std::ffi::c_void;
use std::sync::Mutex;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSNumber, NSString};

use crate::iokit::{CFTypeRef, cf, owned};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementCreateSystemWide() -> CFTypeRef;
    fn AXUIElementGetPid(element: CFTypeRef, pid: *mut i32) -> i32;
    fn AXUIElementCopyAttributeValue(element: CFTypeRef, attribute: CFTypeRef, value: *mut CFTypeRef) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(element: CFTypeRef, attribute: CFTypeRef, parameter: CFTypeRef, value: *mut CFTypeRef) -> i32;
    fn AXUIElementSetAttributeValue(element: CFTypeRef, attribute: CFTypeRef, value: CFTypeRef) -> i32;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> CFTypeRef;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, out: *mut c_void) -> u8;
    fn AXValueGetTypeID() -> usize;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFGetTypeID(cf: CFTypeRef) -> usize;
}

/// `kAXValueCGPointType`, `kAXValueCGSizeType`, `kAXValueCGRectType`, `kAXValueCFRangeType`.
const POINT: u32 = 1;
const SIZE: u32 = 2;
const RECT: u32 = 3;
const RANGE: u32 = 4;

/// `CFRange`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Range {
    location: isize,
    length: isize,
}

/// How long an app has to answer a question, in seconds.
const TIMEOUT: f32 = 0.25;
/// How tall a cursor, or the text selected, may be, in points: an answer outside is none.
const TALLEST: f64 = 200.0;
/// How tall a field may be to stand for its cursor: a line or two of text.
const FIELD: f64 = 80.0;
/// The roles of the elements that are a field to type in.
const FIELDS: [&str; 3] = ["AXTextField", "AXTextArea", "AXComboBox"];

/// A place on the screen, in the coordinates of Accessibility: from the top left corner of the
/// main display, y down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub rect: CGRect,
    /// The text cursor, or the selected text; false: the field with the keyboard, no more.
    pub cursor: bool,
}

fn attribute(element: &AnyObject, name: &str) -> Option<Retained<AnyObject>> {
    let mut value: CFTypeRef = std::ptr::null();
    if unsafe { AXUIElementCopyAttributeValue(cf(element), cf(&*NSString::from_str(name)), &mut value) } != 0 {
        return None;
    }
    unsafe { owned(value) }
}

fn parameterized(element: &AnyObject, name: &str, parameter: CFTypeRef) -> Option<Retained<AnyObject>> {
    let mut value: CFTypeRef = std::ptr::null();
    if unsafe { AXUIElementCopyParameterizedAttributeValue(cf(element), cf(&*NSString::from_str(name)), parameter, &mut value) } != 0 {
        return None;
    }
    unsafe { owned(value) }
}

/// An `AXValue` of the kind asked for; none if it's of another, or no `AXValue`.
fn value<T: Default>(v: Option<Retained<AnyObject>>, kind: u32) -> Option<T> {
    let v = v?;
    if unsafe { CFGetTypeID(cf(&*v)) != AXValueGetTypeID() } {
        return None;
    }
    let mut out = T::default();
    (unsafe { AXValueGetValue(cf(&*v), kind, (&raw mut out).cast()) } != 0).then_some(out)
}

/// An answer is a place: the cursor's has some height and no more than a few lines' (width it may
/// have none), and is in the element it's of, `within`, when that says where it is.
fn sane(r: CGRect, within: Option<CGRect>) -> bool {
    const SLACK: f64 = 8.0;
    [r.origin.x, r.origin.y, r.size.width, r.size.height].iter().all(|v| v.is_finite())
        && r.size.height >= 4.0
        && r.size.height <= TALLEST
        && r.size.width >= 0.0
        && within.is_none_or(|f| {
            r.origin.x >= f.origin.x - SLACK
                && r.origin.x <= f.origin.x + f.size.width + SLACK
                && r.origin.y >= f.origin.y - SLACK
                && r.origin.y + r.size.height <= f.origin.y + f.size.height + SLACK
        })
}

/// A field can stand for its cursor: it types text, and is no taller than a line or two.
fn field(role: &str, frame: CGRect) -> bool {
    FIELDS.contains(&role) && frame.size.width > 0.0 && frame.size.height > 0.0 && frame.size.height <= FIELD
}

/// The processes asked for their pages, or found to answer without: neither is asked again.
static KNOWN: Mutex<Vec<i32>> = Mutex::new(Vec::new());

fn app(pid: i32) -> Option<Retained<AnyObject>> {
    let app: Retained<AnyObject> = unsafe { owned(AXUIElementCreateApplication(pid)) }?;
    unsafe { AXUIElementSetMessagingTimeout(cf(&*app), TIMEOUT) };
    Some(app)
}

/// The element of `app` that has the keyboard. An app that has none is asked for its pages, with
/// `ask` and once: true if it was, just now (an app that doesn't know what it's asked takes it
/// all the same, and nothing changes for it).
fn focused(pid: i32, app: &AnyObject, ask: bool) -> (Option<Retained<AnyObject>>, bool) {
    let focused = attribute(app, "AXFocusedUIElement");
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if known.contains(&pid) {
        return (focused, false);
    }
    if focused.is_some() || ask {
        known.push(pid);
    }
    if focused.is_some() || !ask {
        return (focused, false);
    }
    let asked = unsafe { AXUIElementSetAttributeValue(cf(app), cf(&*NSString::from_str("AXManualAccessibility")), cf(&*NSNumber::new_bool(true))) } == 0;
    (None, asked)
}

/// The element that has the keyboard and the process it's of, whichever app is in front
/// (`front`, asked when nobody else answers); true if that app was asked for its pages just now.
fn keyboard(front: Option<i32>, ask: bool) -> (Option<Retained<AnyObject>>, Option<i32>, bool) {
    let pid_of = |element: &AnyObject| {
        let mut pid = 0;
        (unsafe { AXUIElementGetPid(cf(element), &mut pid) } == 0 && pid > 0).then_some(pid)
    };
    let system: Option<Retained<AnyObject>> = unsafe { owned(AXUIElementCreateSystemWide()) };
    let mut pid = front;
    if let Some(system) = &system {
        if let Some(element) = attribute(system, "AXFocusedUIElement") {
            let pid = pid_of(&element);
            return (Some(element), pid, false);
        }
        // An app that keeps its pages to itself still says it has the keyboard
        pid = attribute(system, "AXFocusedApplication").and_then(|a| pid_of(&a)).or(front);
    }
    let Some(pid) = pid else { return (None, None, false) };
    let Some(app) = app(pid) else { return (None, Some(pid), false) };
    let (element, asked) = focused(pid, &app, ask);
    (element, Some(pid), asked)
}

/// Gets the app `pid` ready to say where its cursor is, ahead of the first time it matters: one
/// that needs to be asked for its pages answers only from its next change of focus. For a thread
/// that may wait.
pub fn prepare(pid: i32, ask: bool) {
    if !KNOWN.lock().unwrap_or_else(|e| e.into_inner()).contains(&pid)
        && let Some(app) = app(pid)
    {
        focused(pid, &app, ask);
    }
}

/// The text cursor, or the field that has the keyboard, and the process it's in, with `front`
/// the app in front. It asks that app, and waits for each answer: for a thread that may.
pub fn locate(front: Option<i32>, ask: bool) -> (Option<Spot>, Option<i32>) {
    let (element, pid, _) = keyboard(front, ask);
    (element.and_then(|e| place(&e)), pid)
}

/// Where the cursor of the element `focused` is, or the element itself if it's a field.
fn place(focused: &AnyObject) -> Option<Spot> {
    unsafe { AXUIElementSetMessagingTimeout(cf(focused), TIMEOUT) };
    let frame = value::<CGPoint>(attribute(focused, "AXPosition"), POINT).zip(value::<CGSize>(attribute(focused, "AXSize"), SIZE)).map(|(p, s)| CGRect::new(p, s));
    // An empty field of a page answers with all of itself: then it's the field, not the cursor
    let cursor = |r: CGRect| sane(r, frame).then_some(Spot { rect: r, cursor: frame != Some(r) });
    if let Some(markers) = attribute(focused, "AXSelectedTextMarkerRange")
        && let Some(spot) = value::<CGRect>(parameterized(focused, "AXBoundsForTextMarkerRange", cf(&*markers)), RECT).and_then(cursor)
    {
        return Some(spot);
    }
    if let Some(selected) = value::<Range>(attribute(focused, "AXSelectedTextRange"), RANGE) {
        let at = selected.location;
        let ranged = |location: isize, length: isize| {
            let range = Range { location, length };
            unsafe { owned::<AnyObject>(AXValueCreate(RANGE, (&raw const range).cast())) }
        };
        let bounds = |location: isize, length: isize| value::<CGRect>(parameterized(focused, "AXBoundsForRange", cf(&*ranged(location, length)?)), RECT);
        // The text selected, which typing replaces; else the cursor, from the characters beside
        // it, as AppKit puts an empty range a line higher than it is: the right edge of the one
        // before, unless that ends the line before, then the left edge of the one after, and the
        // empty range only in the end
        let before = (at > 0).then(|| ranged(at - 1, 1)).flatten().and_then(|one| parameterized(focused, "AXStringForRange", cf(&*one))).and_then(|v| v.downcast::<NSString>().ok()).map(|s| s.to_string());
        let asks = [
            (selected.length > 0).then(|| bounds(at, selected.length)).flatten(),
            before.filter(|c| !c.is_empty() && !c.contains(['\n', '\r', '\u{2028}', '\u{2029}'])).and_then(|_| bounds(at - 1, 1)).map(|r| CGRect::new(CGPoint::new(r.origin.x + r.size.width, r.origin.y), CGSize::new(0.0, r.size.height))),
            (selected.length == 0).then(|| bounds(at, 1)).flatten().map(|r| CGRect::new(r.origin, CGSize::new(0.0, r.size.height))),
            (selected.length == 0).then(|| bounds(at, 0)).flatten(),
        ];
        if let Some(spot) = asks.into_iter().flatten().find_map(cursor) {
            return Some(spot);
        }
    }
    let role = attribute(focused, "AXRole").and_then(|v| v.downcast::<NSString>().ok()).map(|s| s.to_string()).unwrap_or_default();
    frame.filter(|f| field(&role, *f)).map(|rect| Spot { rect, cursor: false })
}

/// For `rustybar msg caret`: who has the keyboard and what it answers, to see why the hints of
/// the compose key show where they do; or what the app `pid` answers. The place and the kind of
/// the element alone, never the text.
pub fn report(pid: Option<i32>, front: Option<i32>, ask: bool) -> String {
    let (focused, pid, asked) = match pid {
        Some(pid) => match app(pid) {
            Some(app) => {
                let (focused, asked) = focused(pid, &app, ask);
                (focused, Some(pid), asked)
            }
            None => (None, Some(pid), false),
        },
        None => keyboard(front, ask),
    };
    let who = pid.map(|p| format!("pid {p}")).unwrap_or_else(|| "nobody".to_string());
    let behind = match (pid, front) {
        (Some(p), Some(f)) if p != f => format!(" (the app in front is pid {f})"),
        _ => String::new(),
    };
    let Some(focused) = focused else {
        return format!(
            "{who}{behind}: no element has the keyboard{}\n",
            if asked { "; asked to show its pages to Accessibility: one made with Electron or Chromium answers from its next change of focus" } else { ", or the app doesn't show its pages to Accessibility" }
        );
    };
    let role = attribute(&focused, "AXRole").and_then(|v| v.downcast::<NSString>().ok()).map(|s| s.to_string()).unwrap_or_default();
    let place = match place(&focused) {
        Some(Spot { rect: r, cursor }) => format!("{} at {:.0},{:.0}, {:.0} by {:.0}", if cursor { "the cursor" } else { "the field" }, r.origin.x, r.origin.y, r.size.width, r.size.height),
        None => "no place for the cursor, nor a field of a line or two".to_string(),
    };
    format!("{who}{behind}: the keyboard is in an {role}: {place}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
    }

    #[test]
    fn answers_that_are_no_place() {
        let composer = Some(rect(529.0, 915.0, 2018.0, 85.0));
        // A cursor has no width
        assert!(sane(rect(1385.0, 943.0, 0.0, 19.0), composer));
        assert!(sane(rect(1385.0, 943.0, 0.0, 19.0), None));
        // Chromium's bounds of a range: nothing, at the bottom left corner of the screen
        assert!(!sane(rect(0.0, 1440.0, 0.0, 0.0), composer));
        assert!(!sane(rect(0.0, 1440.0, 0.0, 0.0), None));
        // Somewhere else than its element, a whole page selected, not a number
        assert!(!sane(rect(100.0, 100.0, 0.0, 19.0), composer));
        assert!(!sane(rect(600.0, 100.0, 800.0, 900.0), None));
        assert!(!sane(rect(f64::NAN, 943.0, 0.0, 19.0), None));
        // The text selected on the line
        assert!(sane(rect(600.0, 940.0, 120.0, 19.0), composer));
    }

    #[test]
    fn fields_that_stand_for_their_cursor() {
        assert!(field("AXTextField", rect(0.0, 0.0, 250.0, 22.0)));
        assert!(field("AXTextArea", rect(0.0, 0.0, 600.0, 60.0)));
        // An editor is no place to hang something from, nor is what types nothing
        assert!(!field("AXTextArea", rect(0.0, 0.0, 1200.0, 900.0)));
        assert!(!field("AXGroup", rect(0.0, 0.0, 250.0, 22.0)));
        assert!(!field("AXTextField", rect(0.0, 0.0, 0.0, 0.0)));
    }
}
