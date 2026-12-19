//! Direct Ctrl+Win+F24 chord injection (the touchpad soft toggle).
//!
//! This mirrors kanata's Windows output path
//! (`oskbd/windows::send_key_sendinput` with the
//! `win_sendinput_send_scancodes` feature): scancodes from
//! `MapVirtualKeyW(VK, MAPVK_VK_TO_VSC)`, `KEYEVENTF_SCANCODE`, and
//! `KEYEVENTF_EXTENDEDKEY` for keys in kanata's extended list (LWin).
//! Events go out one `SendInput` per key with a small gap between them —
//! the same pacing a kanata macro produces on the processing loop.
//!
//! The Windows Precision Touchpad hardware documentation defines exactly
//! this hotkey as the driver-level enable/disable toggle.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY,
};

/// Virtual-key codes for the chord.
const VK_LCONTROL: u16 = 0xA2;
const VK_LWIN: u16 = 0x5B;
const VK_F24: u16 = 0x87;

/// Gap between injected events (ms); kanata paces macro steps similarly.
const EVENT_GAP_MS: u64 = 12;

/// Keys kanata treats as extended (LWin is the only chord member on that
/// list).
fn is_extended(vk: u16) -> bool {
    matches!(vk, VK_LWIN | 0x5C)
}

const _: () = assert!(
    size_of::<INPUT>() == 40,
    "windows-sys INPUT layout changed for x86_64"
);

/// Inject one key event for `vk` (scancode-based, kanata-mirrored).
#[expect(
    unsafe_code,
    reason = "MapVirtualKeyW and SendInput are the Win32 keyboard injection path"
)]
fn send_one(vk: VIRTUAL_KEY, key_up: bool) -> Result<(), String> {
    // SAFETY: MapVirtualKeyW is a pure translation call.
    let scancode = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) };
    if scancode == 0 {
        return Err(format!("MapVirtualKeyW returned 0 for VK {vk:#x}"));
    }
    let mut flags = KEYEVENTF_SCANCODE;
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }
    if is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    let scan = u16::try_from(scancode)
        .map_err(|_| format!("MapVirtualKeyW returned out-of-range scancode {scancode}"))?;
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let size = INPUT_SIZE;
    // SAFETY: `input` is a fully initialised INPUT value and one event is
    // requested; SendInput copies the array synchronously.
    let sent = unsafe { SendInput(1, &input, size) };
    if sent != 1 {
        return Err(format!("SendInput sent {sent} of 1 events for VK {vk:#x}"));
    }
    Ok(())
}

/// Size of `INPUT` passed to `SendInput`.
const INPUT_SIZE: i32 = 40;

/// Tap the full Ctrl+Win+F24 chord: keys down in order, released in reverse,
/// with a small gap between events. This is the same output the proven
/// kanata config macro produced on the device.
///
/// # Errors
///
/// Returns an error when a key cannot be translated or `SendInput` rejects
/// an event.
pub fn tap() -> Result<(), String> {
    let mut pressed = Vec::new();
    let result = (|| {
        for vk in [VK_LCONTROL, VK_LWIN, VK_F24] {
            send_one(vk, false)?;
            pressed.push(vk);
            std::thread::sleep(std::time::Duration::from_millis(EVENT_GAP_MS));
        }
        for vk in [VK_F24, VK_LWIN, VK_LCONTROL] {
            send_one(vk, true)?;
            pressed.retain(|pressed_vk| *pressed_vk != vk);
            std::thread::sleep(std::time::Duration::from_millis(EVENT_GAP_MS));
        }
        Ok(())
    })();
    if result.is_err() {
        // Never leave Ctrl/Win/F24 held down if a SendInput step fails.
        for vk in pressed.into_iter().rev() {
            let _ = send_one(vk, true);
        }
    }
    result
}
