//! Minimal Win32 FFI surface for enable-touchpad: the precision-touchpad
//! state query, the soft-toggle chord injection, the emergency-exit keyboard
//! guard, and the WebView2-focused fallback injection.
#![cfg(windows)]
//!
//! This lives in its own crate because the workspace root forbids unsafe code.
//! This leaf crate denies it too, but every unavoidable Win32 call is isolated
//! in a small safe function with its own safety argument and an `expect`
//! attribute that expires if the call disappears.
//!
//! The touchpad state API is the Windows 11 `TOUCHPAD_PARAMETERS_V1` struct
//! from `WinUser.h`. Callers treat [`TouchpadStateError`] as "state control
//! unavailable" and never guess.

use std::os::raw::c_void;
use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW;

/// `SystemParametersInfoW` action code `SPI_GETTOUCHPADPARAMETERS`.
///
/// Declared in `WinUser.h` as `0x00AE`; redeclared here because the
/// windows-sys metadata does not generate this constant.
const SPI_GETTOUCHPADPARAMETERS: u32 = 0x00AE;

/// Struct version requested from the OS (`TOUCHPAD_PARAMETERS_VERSION_1`).
const TOUCHPAD_PARAMETERS_VERSION_1: u32 = 1;

/// Bit 3 of the first bit-field word: `touchpadEnabled`.
const BIT_TOUCHPAD_ENABLED: u32 = 1 << 3;

/// Bit 0 of the first bit-field word: `touchpadPresent`.
const BIT_TOUCHPAD_PRESENT: u32 = 1 << 0;

/// Mirror of `TOUCHPAD_PARAMETERS_V1` from `WinUser.h`.
///
/// Eleven 4-byte fields: three scalars, two raw C bit-field words (MSVC
/// allocates bit-fields least-significant-bit first), and six trailing
/// scalars. The compile-time size assert below fails the build if the
/// layout ever drifts from the 44-byte SDK contract.
#[repr(C)]
#[derive(Clone, Copy)]
struct TouchpadParametersV1 {
    version_number: u32,
    max_supported_contacts: u32,
    legacy_touchpad_features: u32,
    /// Bit-field word 1: touchpadPresent, legacyTouchpadPresent,
    /// externalMousePresent, touchpadEnabled, touchpadActive,
    /// feedbackSupported, clickForceSupported, then 25 reserved bits.
    status_bits: u32,
    /// Bit-field word 2: ten user-setting flags, then 22 reserved bits.
    setting_bits: u32,
    sensitivity_level: u32,
    cursor_speed: u32,
    feedback_intensity: u32,
    click_force_sensitivity: u32,
    right_click_zone_width: u32,
    right_click_zone_height: u32,
}

const _: () = assert!(
    size_of::<TouchpadParametersV1>() == 44,
    "TOUCHPAD_PARAMETERS_V1 no longer matches the 44-byte WinUser.h layout"
);

/// Why the touchpad state could not be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchpadStateError {
    /// The OS rejected the query: the build or the touchpad stack does not
    /// expose the Windows 11 precision-touchpad parameters.
    SpiUnavailable,
    /// The machine reports no precision touchpad (`touchpadPresent` is 0),
    /// so "enabled" would be meaningless.
    NoTouchpad,
}

/// Direct Ctrl+Win+F24 chord injection (the documented Precision Touchpad
/// driver soft toggle).
pub mod chord;

/// Hidden-console guard for kanata's Windows hook startup.
pub mod console;

/// Emergency-exit keyboard guard.
pub mod exit_guard;

/// Mouse and CapsLock injection for the WebView2-focused fallback.
pub mod webview;

/// Read whether the precision touchpad is currently enabled.
///
/// This is the same OS state the Settings app and the documented
/// Ctrl+Win+F24 driver hotkey act on — no device is touched.
///
/// # Errors
///
/// Returns [`TouchpadStateError::NoTouchpad`] when no precision touchpad is
/// present and [`TouchpadStateError::SpiUnavailable`] when the OS rejects the
/// query.
#[expect(
    unsafe_code,
    reason = "SystemParametersInfoW reads the Windows 11 touchpad parameters"
)]
pub fn touchpad_enabled() -> Result<bool, TouchpadStateError> {
    let mut params = TouchpadParametersV1 {
        version_number: TOUCHPAD_PARAMETERS_VERSION_1,
        max_supported_contacts: 0,
        legacy_touchpad_features: 0,
        status_bits: 0,
        setting_bits: 0,
        sensitivity_level: 0,
        cursor_speed: 0,
        feedback_intensity: 0,
        click_force_sensitivity: 0,
        right_click_zone_width: 0,
        right_click_zone_height: 0,
    };
    let size = TOUCHPAD_PARAMETERS_V1_SIZE;
    // SAFETY: `params` is a fully initialised 44-byte struct and the API only
    // writes into it. On failure the API leaves the struct untouched and
    // returns 0.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETTOUCHPADPARAMETERS,
            size,
            std::ptr::from_mut(&mut params).cast::<c_void>(),
            0,
        )
    };
    if ok == 0 {
        return Err(TouchpadStateError::SpiUnavailable);
    }
    if params.status_bits & BIT_TOUCHPAD_PRESENT == 0 {
        return Err(TouchpadStateError::NoTouchpad);
    }
    Ok(params.status_bits & BIT_TOUCHPAD_ENABLED != 0)
}

/// Size of `TOUCHPAD_PARAMETERS_V1` passed to `SystemParametersInfoW`.
const TOUCHPAD_PARAMETERS_V1_SIZE: u32 = 44;
