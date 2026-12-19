//! Win32 output used by the WebView2-focused keyboard fallback.
//!
//! When a Chromium/WebView2 window is foreground, Windows can stop delivering
//! global low-level keyboard-hook callbacks. The settings page forwards the
//! hold key and mouse-button keys to the backend, which uses these functions
//! to synthesize the mouse buttons directly and to undo the OS `CapsLock`
//! toggle made by a held key. The state machine lives in the backend.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE,
    MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT, MapVirtualKeyW,
    SendInput,
};

/// Virtual-key code for `CapsLock`.
const VK_CAPITAL: u16 = 0x14;
/// Size of `INPUT` passed to `SendInput` on x86_64.
const INPUT_SIZE: i32 = 40;

const _: () = assert!(
    size_of::<INPUT>() == 40,
    "windows-sys INPUT layout changed for x86_64"
);

/// A mouse button the fallback can press and release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    /// Primary mouse button.
    Left,
    /// Middle mouse button.
    Middle,
    /// Secondary mouse button.
    Right,
}

impl MouseButton {
    /// `SendInput` flag for pressing this button.
    fn down_flag(self) -> u32 {
        match self {
            Self::Left => MOUSEEVENTF_LEFTDOWN,
            Self::Middle => MOUSEEVENTF_MIDDLEDOWN,
            Self::Right => MOUSEEVENTF_RIGHTDOWN,
        }
    }

    /// `SendInput` flag for releasing this button.
    fn up_flag(self) -> u32 {
        match self {
            Self::Left => MOUSEEVENTF_LEFTUP,
            Self::Middle => MOUSEEVENTF_MIDDLEUP,
            Self::Right => MOUSEEVENTF_RIGHTUP,
        }
    }
}

/// Inject one mouse-button event.
#[expect(
    unsafe_code,
    reason = "SendInput is the Win32 mouse injection path for the focused WebView2 fallback"
)]
fn send_mouse(flags: u32) -> Result<(), String> {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // SAFETY: `input` is a fully initialised INPUT value and one event is
    // requested; SendInput copies the array synchronously.
    let sent = unsafe { SendInput(1, &input, INPUT_SIZE) };
    if sent != 1 {
        return Err(format!(
            "SendInput sent {sent} of 1 mouse events for flags {flags:#x}"
        ));
    }
    Ok(())
}

/// Press one mouse button.
///
/// # Errors
///
/// Returns an error when `SendInput` rejects the event.
pub fn press_mouse(button: MouseButton) -> Result<(), String> {
    send_mouse(button.down_flag())
}

/// Release one mouse button.
///
/// # Errors
///
/// Returns an error when `SendInput` rejects the event.
pub fn release_mouse(button: MouseButton) -> Result<(), String> {
    send_mouse(button.up_flag())
}

/// Tap `CapsLock` once, restoring the OS toggle made by a held physical key
/// while the global hook was bypassed.
///
/// # Errors
///
/// Returns an error when the virtual key cannot be translated or `SendInput`
/// rejects either event.
#[expect(
    unsafe_code,
    reason = "MapVirtualKeyW and SendInput are the Win32 keyboard injection path"
)]
pub fn tap_capslock() -> Result<(), String> {
    // SAFETY: MapVirtualKeyW is a pure translation call.
    let scancode = unsafe { MapVirtualKeyW(u32::from(VK_CAPITAL), MAPVK_VK_TO_VSC) };
    if scancode == 0 {
        return Err("MapVirtualKeyW returned 0 for CapsLock".to_owned());
    }
    let scan = u16::try_from(scancode)
        .map_err(|_| format!("MapVirtualKeyW returned out-of-range scancode {scancode}"))?;
    let down = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: scan,
                dwFlags: KEYEVENTF_SCANCODE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let up = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: scan,
                dwFlags: KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [down, up];
    // SAFETY: both INPUT values are fully initialised and SendInput copies
    // the slice synchronously.
    let sent = unsafe { SendInput(2, inputs.as_ptr(), INPUT_SIZE) };
    if sent != 2 {
        return Err(format!(
            "SendInput sent {sent} of 2 CapsLock restore events"
        ));
    }
    Ok(())
}
