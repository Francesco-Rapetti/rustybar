//! The window macOS 27 keeps over the menu bar's row while the menu bar is hidden: MenuBarAgent's,
//! transparent, at the status windows' level (25), as wide as the screen. It waits there for the
//! mouse to reach the top edge, and takes every click and hover in the row: the bar, at a lower
//! level, shows through it and gets none. It goes as the menu bar starts to slide in, and a new
//! one comes as it starts to slide away. So the bar goes just over it while it's there, and back
//! to its own level while it isn't, under the menu bar (see `App::follow_cover`).
//!
//! When it comes and goes is told by the window server's events for any window made and destroyed
//! (private, in SkyLight: what yabai and JankyBorders follow), so nothing polls. Before macOS 27
//! there is no such window, and the bar stays where it was.

use std::cell::RefCell;
use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSMainMenuWindowLevel;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, ns_string};

use crate::runtime;

/// The process of the menu bar, as the window server names it: not translated, and readable
/// without the permission to record the screen, unlike a window's title.
const OWNER: &str = "MenuBarAgent";

/// The window server's events: a window is made, a window is destroyed. Their data is the space
/// (8 bytes) and the window (4).
const MADE: u32 = 1325;
const DESTROYED: u32 = 1326;

/// How long the menu bar takes to slide away, from when the new cover comes: over it any sooner,
/// the bar would cut it off halfway.
const SLIDE: f64 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    id: u32,
    level: isize,
    /// From the top left corner of the main screen, as the window server has it.
    frame: CGRect,
}

thread_local! {
    /// The covers last read, on the main thread: a window destroyed has nothing left to ask, so
    /// what it was is known by its number.
    static COVERS: RefCell<Vec<Cover>> = const { RefCell::new(Vec::new()) };
}

fn windows(option: CGWindowListOption, window: u32) -> Vec<Cover> {
    let Some(list) = CGWindowListCopyWindowInfo(option, window) else { return Vec::new() };
    // CFArray of CFDictionary, toll-free bridged
    let list: &NSArray<NSDictionary<NSString, AnyObject>> = unsafe { &*(&*list as *const _ as *const NSArray<NSDictionary<NSString, AnyObject>>) };
    let num = |d: &NSDictionary<NSString, AnyObject>, k: &NSString| -> Option<f64> { d.objectForKey(k)?.downcast::<NSNumber>().ok().map(|n| n.doubleValue()) };
    list.iter()
        .filter_map(|d| {
            let owner = d.objectForKey(ns_string!("kCGWindowOwnerName"))?.downcast::<NSString>().ok()?;
            if owner.to_string() != OWNER {
                return None;
            }
            let b = d.objectForKey(ns_string!("kCGWindowBounds"))?.downcast::<NSDictionary>().ok()?;
            let b: Retained<NSDictionary<NSString, AnyObject>> = unsafe { Retained::cast_unchecked(b) };
            Some(Cover {
                id: num(&d, ns_string!("kCGWindowNumber"))? as u32,
                level: num(&d, ns_string!("kCGWindowLayer"))? as isize,
                frame: CGRect::new(
                    CGPoint::new(num(&b, ns_string!("X"))?, num(&b, ns_string!("Y"))?),
                    CGSize::new(num(&b, ns_string!("Width"))?, num(&b, ns_string!("Height"))?),
                ),
            })
        })
        .collect()
}

/// Reads the covers on screen now, one per screen whose menu bar is hidden.
pub fn read() -> Vec<Cover> {
    let covers = windows(CGWindowListOption::OptionOnScreenOnly, 0);
    COVERS.set(covers.clone());
    covers
}

/// The level that is over the covers on `row` (from the top left corner of the main screen), or
/// `level`, where the bar would be, with none there. What MenuBarAgent has at the menu bar's own
/// level is the menu bar, not a cover: that one stays over the bar.
pub fn level_over(covers: &[Cover], row: CGRect, level: isize) -> isize {
    let on_row = |c: &&Cover| {
        let (a, b) = (c.frame, row);
        a.origin.x < b.origin.x + b.size.width && b.origin.x < a.origin.x + a.size.width && a.origin.y < b.origin.y + b.size.height && b.origin.y < a.origin.y + a.size.height
    };
    covers.iter().filter(on_row).filter(|c| c.level > NSMainMenuWindowLevel && c.level >= level).map(|c| c.level + 1).max().unwrap_or(level)
}

/// Follows the covers from now on: `App::follow_cover` at each that comes or goes. Called once,
/// on the main thread, where AppKit's run loop then delivers the events.
pub fn watch() {
    type Handler = extern "C" fn(u32, *const c_void, usize, *mut c_void);
    type Register = unsafe extern "C" fn(Handler, u32, *mut c_void) -> i32;
    unsafe {
        let lib = libc::dlopen(c"/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight".as_ptr(), libc::RTLD_NOW);
        let register = if lib.is_null() { std::ptr::null_mut() } else { libc::dlsym(lib, c"SLSRegisterNotifyProc".as_ptr()) };
        if register.is_null() {
            crate::log("menu bar: can't follow its window, no SLSRegisterNotifyProc");
            return;
        }
        let register: Register = std::mem::transmute(register);
        for event in [MADE, DESTROYED] {
            let err = register(changed, event, std::ptr::null_mut());
            if err != 0 {
                crate::log(&format!("menu bar: can't follow its window, event {event}: error {err}"));
            }
        }
    }
}

/// A window of any app was made or destroyed. Most are nobody's here: only the numbers of those
/// made are looked up, one window at a time.
extern "C" fn changed(event: u32, data: *const c_void, len: usize, _context: *mut c_void) {
    if data.is_null() || len < 12 {
        return;
    }
    let id = unsafe { data.cast::<u8>().add(8).cast::<u32>().read_unaligned() };
    if event == DESTROYED {
        // The menu bar is about to slide in: under it at once
        if COVERS.with_borrow(|covers| covers.iter().any(|c| c.id == id)) {
            runtime::after(0.0, |app| app.follow_cover());
        }
    } else if !windows(CGWindowListOption::OptionIncludingWindow, id).is_empty() {
        runtime::after(SLIDE, |app| app.follow_cover());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> CGRect {
        CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
    }

    #[test]
    fn goes_over_the_cover_of_its_own_row() {
        let covers = [Cover { id: 1, level: 25, frame: rect(0.0, 0.0, 1800.0, 39.0) }];
        // In the row, whether under the menu bar's level or at the cover's own (`topmost`)
        assert_eq!(level_over(&covers, rect(0.0, 0.0, 1800.0, 40.0), 20), 26);
        assert_eq!(level_over(&covers, rect(0.0, 0.0, 1800.0, 40.0), 25), 26);
        // Moved down with `offset`, or on another screen, nothing covers it
        assert_eq!(level_over(&covers, rect(0.0, 40.0, 1800.0, 40.0), 20), 20);
        assert_eq!(level_over(&covers, rect(1800.0, 0.0, 1920.0, 40.0), 20), 20);
        // The menu bar is down, or it's macOS 26
        assert_eq!(level_over(&[], rect(0.0, 0.0, 1800.0, 40.0), 20), 20);
        // The menu bar itself, down in its row: the bar stays under it
        let menu = [Cover { id: 2, level: 24, frame: rect(0.0, 0.0, 1800.0, 39.0) }];
        assert_eq!(level_over(&menu, rect(0.0, 0.0, 1800.0, 40.0), 20), 20);
    }
}
