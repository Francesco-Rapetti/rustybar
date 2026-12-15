//! The permission to read other apps and act in them: is it given, asking for it, and what macOS
//! calls it.
//!
//! Until macOS 27.2 it's the Accessibility list, and macOS shows a dialog that leads there. From
//! 27.3 that list is only for assistive apps, such as screen readers: the others go in a new one,
//! "System & App Protection Override". An app allowed before stays allowed. The API is the same
//! one, with two differences:
//!
//! - macOS doesn't show its dialog any more. The call that did only puts the app among those that
//!   asked lately, for the `+` of the list: so at start RustyBar says it itself (`ask`).
//! - The permission may be for some apps only, so what needs it says for which app (`granted`):
//!   the badges need the Dock alone, a reply WhatsApp alone, the compose key every app (`ALL`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSNumber, NSString, ns_string};

use crate::i18n::t;
use crate::iokit::{CFTypeRef, cf};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    #[allow(clippy::too_many_arguments)]
    fn CFUserNotificationDisplayAlert(
        timeout: f64,
        flags: usize,
        icon: CFTypeRef,
        sound: CFTypeRef,
        localization: CFTypeRef,
        header: CFTypeRef,
        message: CFTypeRef,
        default_button: CFTypeRef,
        alternate_button: CFTypeRef,
        other_button: CFTypeRef,
        response: *mut usize,
    ) -> i32;
}

/// Every app, for `granted` (`kAXTrustedCheckTargetAllApplications`).
pub const ALL: &str = "*";

/// macOS has the new list, from 27.3: it's there with the constants of its check, which the SDK
/// RustyBar is built with may not have.
fn new_list() -> bool {
    static NEW: OnceLock<bool> = OnceLock::new();
    *NEW.get_or_init(|| !unsafe { libc::dlsym(libc::RTLD_DEFAULT, c"kAXTrustedCheckTargetAllApplications".as_ptr()) }.is_null())
}

fn check(prompt: bool, target: &str) -> bool {
    let prompt = NSNumber::new_bool(prompt);
    let target = NSString::from_str(target);
    let (mut keys, mut values): (Vec<&NSString>, Vec<&AnyObject>) = (vec![ns_string!("AXTrustedCheckOptionPrompt")], vec![&prompt]);
    if new_list() {
        keys.push(ns_string!("AXTrustedCheckOptionTargetBundleIdentifier"));
        values.push(&target);
    }
    let options = NSDictionary::from_slices(&keys, &values);
    unsafe { AXIsProcessTrustedWithOptions(cf(&*options)) != 0 }
}

/// RustyBar may read and control the app `target`, a bundle id, or `ALL`. From any thread; about
/// a microsecond.
pub fn granted(target: &str) -> bool {
    check(false, target)
}

/// What macOS calls the permission, which is the name of its list in Privacy & Security.
pub fn name() -> &'static str {
    if new_list() { t("Ignora protezioni di sistema e app", "System & App Protection Override") } else { t("Accessibilità", "Accessibility") }
}

/// Where it's given.
pub fn place() -> String {
    format!("{} → {}", t("Privacy e sicurezza", "Privacy & Security"), name())
}

/// Opens the list, for a click on what lacks the permission. RustyBar is then among the apps to
/// choose there; before macOS 27.3 macOS's dialog shows too.
pub fn open() {
    check(true, ALL);
    // The same address leads to the new list
    crate::runtime::open("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
}

/// Asks for it without a click, at start: macOS's dialog or, where there is none any more, one of
/// ours. That one is drawn by macOS for us (`CFUserNotification`), on a thread that waits for the
/// answer: an `NSAlert` would hold the bar until then, and take the keyboard from the app in use.
pub fn ask() {
    check(true, ALL);
    if new_list() {
        explain();
    }
}

fn explain() {
    static SHOWN: AtomicBool = AtomicBool::new(false);
    if SHOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    crate::runtime::spawn("accessibility", || {
        let header = NSString::from_str(t("RustyBar ha bisogno di un permesso", "RustyBar needs a permission"));
        let message = NSString::from_str(&words());
        let (settings, later) = (NSString::from_str(t("Apri Impostazioni", "Open Settings")), NSString::from_str(t("Non ora", "Not Now")));
        let none: CFTypeRef = std::ptr::null();
        let mut response = 0;
        // 3: no icon of a warning (`kCFUserNotificationPlainAlertLevel`)
        let failed = unsafe { CFUserNotificationDisplayAlert(0.0, 3, none, none, none, cf(&*header), cf(&*message), cf(&*settings), cf(&*later), none, &mut response) };
        SHOWN.store(false, Ordering::SeqCst);
        if failed != 0 {
            crate::log(&format!("accessibility: no dialog to ask for the permission ({failed}): it's in {}", place()));
        } else if response & 3 == 0 {
            // The first button (`kCFUserNotificationDefaultResponse`)
            crate::runtime::on_main(open);
        }
    });
}

/// What the dialog says: what it's for, where it's given, and that macOS will warn about it.
fn words() -> String {
    let uses = t(
        "Serve per i numeri sulle icone del Dock, le chiamate di Slack, Teams e WhatsApp, le risposte in WhatsApp, i comandi di Guitar Pro e il tasto Compose: solo per ciò che usi.",
        "It's for the numbers on the icons of the Dock, the calls of Slack, Teams and WhatsApp, the replies in WhatsApp, the commands of Guitar Pro and the compose key: only for what you use.",
    );
    let place = place();
    let how = t("Aggiungi RustyBar in", "Add RustyBar in");
    let warning = t(
        "macOS ti avviserà che è un permesso molto ampio: puoi anche darlo solo per alcune app (il tasto Compose le vuole tutte).",
        "macOS will warn you that it's a very broad permission: you can also give it for some apps only (the compose key takes all of them).",
    );
    format!("{uses}\n\n{how} {place}.\n\n{warning}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_list_of_this_macos() {
        let v = objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersion();
        let new = (v.majorVersion, v.minorVersion) >= (27, 3);
        assert_eq!(new_list(), new);
        assert_eq!(name() == t("Accessibilità", "Accessibility"), !new);
        assert!(place().ends_with(name()));
        assert!(words().contains(&place()));
    }

    /// Allowed for every app, it's allowed for each.
    #[test]
    fn all_is_each() {
        if granted(ALL) {
            assert!(granted("com.apple.dock"));
        }
    }
}
