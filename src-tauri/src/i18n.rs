//! German or English. Both texts stand side by side where they are used.

/// The user's choice, "de" or "en". Unset: as the Mac.
pub const LANGUAGE: &str = "language";

pub fn t(de: &'static str, en: &'static str) -> &'static str {
    if english() { en } else { de }
}

/// "de" or "en".
pub fn current() -> &'static str {
    t("de", "en")
}

/// `choice` as stored; anything else means the language of the Mac.
pub fn choose(choice: Option<&str>) {
    set(match choice {
        Some("de") => false,
        Some("en") => true,
        _ => !system_is_german(),
    });
}

#[cfg(target_os = "macos")]
fn system_is_german() -> bool {
    let languages = objc2_foundation::NSLocale::preferredLanguages();
    languages
        .firstObject()
        .is_some_and(|l| l.to_string().starts_with("de"))
}

#[cfg(not(target_os = "macos"))]
fn system_is_german() -> bool {
    false
}

#[cfg(not(test))]
mod state {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ENGLISH: AtomicBool = AtomicBool::new(false);
    pub fn english() -> bool {
        ENGLISH.load(Ordering::Relaxed)
    }
    pub fn set(english: bool) {
        ENGLISH.store(english, Ordering::Relaxed);
    }
}

/// Tests run side by side, so each has its own language. German unless it says otherwise.
#[cfg(test)]
mod state {
    use std::cell::Cell;
    thread_local!(static ENGLISH: Cell<bool> = const { Cell::new(false) });
    pub fn english() -> bool {
        ENGLISH.get()
    }
    pub fn set(english: bool) {
        ENGLISH.set(english);
    }
}
use state::{english, set};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;

    #[test]
    fn the_choice_decides() {
        choose(Some("en"));
        assert_eq!((current(), t("ja", "yes")), ("en", "yes"));
        assert_eq!(Error::SignedOut.to_string(), "Please sign in again.");
        choose(Some("de"));
        assert_eq!((current(), t("ja", "yes")), ("de", "ja"));
    }
}
