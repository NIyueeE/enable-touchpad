//! Windows display-language lookup.
//!
//! The app has only Simplified Chinese and English interface text. Chinese
//! (`LANG_CHINESE`, primary language ID 0x04) resolves to Chinese; every
//! other display language resolves to English.

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// Return the Windows user-interface language identifier (`LANGID`).
///
/// The low ten bits are the primary language ID, so callers can classify
/// Chinese variants without caring about the sublanguage.
#[must_use]
#[allow(unsafe_code)]
pub fn user_ui_language_id() -> u16 {
    // SAFETY: `GetUserDefaultUILanguage` takes no arguments and returns a
    // LANGID value; it has no pointers or ownership contract.
    unsafe { GetUserDefaultUILanguage() }
}
