//! Secondary keyboard hook for the mouse layer.
//!
//! While the mouse layer is held, the physical layer keys (the three keys
//! configured as mouse buttons) are held down, and Windows auto-repeat
//! re-delivers their keydowns at ~30 Hz. kanata's repeat handling re-emits
//! the *currently held output* for each repeat — for a held left click that
//! means re-injecting LEFT-DOWN thirty times a second, which stutters
//! touchpad drags.
//!
//! This module installs a low-level keyboard hook **after** kanata's. LL
//! hooks run last-installed-first, so this one sees auto-repeat keydowns of
//! the layer keys before kanata and eats them while the mouse layer is
//! active: the button is injected exactly once per press and drags are
//! clean. Key-ups always pass through, so kanata's state stays correct.
//!
//! The hook is installed on a dedicated thread that pumps messages, because
//! Windows delivers low-level hook callbacks on the installing thread.
//!
//! The hook also does two safety jobs:
//! - it swallows the final key of kanata's hard-coded
//!   `LControl+Space+Escape` emergency-exit chord, because that chord calls
//!   `process::exit` and would terminate the whole tray app;
//! - it forwards physical key-ups for CapsLock and the configured layer keys
//!   to an engine callback, which relays a duplicate release to kanata. This
//!   recovers when kanata misses a release even though the hook saw it.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_CAPITAL, VK_ESCAPE, VK_LCONTROL, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
    SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

/// The mouse layer is currently active. When inactive, repeats pass through
/// so normal typing auto-repeat is untouched.
static LAYER_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Bit `i` = the key in `FILTER_KEYS[i]` is currently held down (as seen by
/// this hook). A keydown for an already-held key is an auto-repeat.
static HELD_BITS: AtomicU32 = AtomicU32::new(0);
/// Virtual-key codes currently bound to layer actions.
static FILTER_KEYS: Mutex<[u16; MAX_FILTER_KEYS]> = Mutex::new([0; MAX_FILTER_KEYS]);
/// Last keydown time for each filter slot, used to recover from a missed keyup.
static LAST_DOWN: Mutex<[Option<Instant>; MAX_FILTER_KEYS]> =
    Mutex::new([const { None }; MAX_FILTER_KEYS]);
/// Serializes filter-state changes against hook callbacks.
static STATE_LOCK: Mutex<()> = Mutex::new(());
/// How many entries of [`FILTER_KEYS`] are meaningful.
static FILTER_KEY_COUNT: AtomicUsize = AtomicUsize::new(0);
/// The installed hook handle, for `CallNextHookEx`.
static HHOOK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Set after the hook thread has installed the hook successfully.
static INSTALLED: OnceLock<()> = OnceLock::new();
/// Serializes concurrent installation attempts.
static INSTALL_LOCK: Mutex<()> = Mutex::new(());
/// Which keys of kanata's hard-coded emergency exit chord are currently down.
static EXIT_COMBO_BITS: AtomicU32 = AtomicU32::new(0);
/// Callback for relaying a physical key release (Windows VK) to the engine.
pub type ReleaseHandler = Arc<dyn Fn(u16) + Send + Sync>;
/// Optional engine callback invoked for physical releases while the layer is
/// active.
static RELEASE_HANDLER: Mutex<Option<ReleaseHandler>> = Mutex::new(None);

/// At most the three mouse buttons plus headroom are filterable.
const MAX_FILTER_KEYS: usize = 8;
/// A gap larger than this is a new press, not auto-repeat. Windows' longest
/// repeat delay is about one second; the extra margin avoids false positives.
const MAX_REPEAT_GAP: std::time::Duration = std::time::Duration::from_secs(2);
/// Virtual-key code for Caps Lock, shared with the engine's release relay.
pub const CAPSLOCK_VK: u16 = VK_CAPITAL;
/// Bits in [`EXIT_COMBO_BITS`].
const EXIT_CTRL_BIT: u32 = 1 << 0;
const EXIT_SPACE_BIT: u32 = 1 << 1;
const EXIT_ESC_BIT: u32 = 1 << 2;
const EXIT_COMBO_MASK: u32 = EXIT_CTRL_BIT | EXIT_SPACE_BIT | EXIT_ESC_BIT;

/// Configure which virtual keys are filtered while the mouse layer is
/// active. Derived from the current config at startup.
///
/// Stale held-bits are cleared (the key set changed).
pub fn set_keys(vks: &[u16]) {
    let mut filtered = [0_u16; MAX_FILTER_KEYS];
    for (index, vk) in vks.iter().take(MAX_FILTER_KEYS).enumerate() {
        filtered[index] = *vk;
    }
    let count = filtered
        .iter()
        .position(|vk| *vk == 0)
        .unwrap_or(MAX_FILTER_KEYS);
    let _state = STATE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Ok(mut keys) = FILTER_KEYS.lock() {
        *keys = filtered;
        FILTER_KEY_COUNT.store(count, Ordering::Relaxed);
        HELD_BITS.store(0, Ordering::Relaxed);
        *LAST_DOWN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = [const { None }; MAX_FILTER_KEYS];
        log::info!(
            "repeat filter keys: [{}] (count {count})",
            filtered
                .iter()
                .take(count)
                .map(|vk| format!("{vk:#04x}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
}

/// Mark the mouse layer active/inactive. Deactivating also clears the
/// held-key bits so a key still physically held cannot be mistaken for a
/// repeat after the layer exits.
pub fn set_active(active: bool) {
    let _state = STATE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !active {
        HELD_BITS.store(0, Ordering::Relaxed);
        *LAST_DOWN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = [const { None }; MAX_FILTER_KEYS];
    }
    LAYER_ACTIVE.store(active, Ordering::Relaxed);
}

/// Install the filter hook. Call **after** the embedded kanata hook.
///
/// The hook runs on its own message-pumping thread, so callers do not need a
/// message loop. Later calls return the cached result.
///
/// # Errors
///
/// Returns a message when the hook could not be installed or its thread
/// could not be started.
pub fn install() -> Result<(), String> {
    if INSTALLED.get().is_some() {
        return Ok(());
    }
    let _guard = INSTALL_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if INSTALLED.get().is_some() {
        return Ok(());
    }
    let (result_tx, result_rx) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("repeat-filter".to_string())
        .spawn(move || run_filter_thread(result_tx))
        .map_err(|error| format!("repeat filter thread failed to start: {error}"))?;
    result_rx
        .recv()
        .map_err(|error| format!("repeat filter thread exited: {error}"))??;
    let _ = INSTALLED.set(());
    Ok(())
}

/// Register the callback that relays physical CapsLock/layer-key releases to
/// kanata. It runs on the hook thread, in input-event order.
pub fn set_release_handler(handler: ReleaseHandler) {
    *RELEASE_HANDLER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(handler);
}

/// Install the hook and pump messages on the hook thread.
#[allow(unsafe_code)]
fn run_filter_thread(result_tx: std::sync::mpsc::SyncSender<Result<(), String>>) {
    // SAFETY: WH_KEYBOARD_LL with the static hook procedure below.
    let handle =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0) };
    if handle.is_null() {
        let error = std::io::Error::last_os_error();
        let _ = result_tx.send(Err(format!(
            "keyboard repeat filter hook failed to install: {error}"
        )));
        return;
    }
    HHOOK.store(handle, Ordering::Relaxed);
    log::info!("repeat filter hook installed");
    let _ = result_tx.send(Ok(()));
    message_loop();
}

/// Pump the thread's window messages so the low-level hook can fire.
#[allow(unsafe_code)]
fn message_loop() {
    // SAFETY: MSG is a plain Win32 message structure and is overwritten by
    // GetMessageW before it is read.
    let mut message: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: The pointer refers to a valid, owned MSG variable.
        let result = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
        if result <= 0 {
            return;
        }
        // SAFETY: The message was produced by GetMessageW.
        unsafe {
            let _ = TranslateMessage(&message);
            let _ = DispatchMessageW(&message);
        }
    }
}

/// Decide whether a keydown for `vk` is an auto-repeat that should be eaten.
fn is_repeat_to_eat(vk: u32) -> bool {
    let _state = STATE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !LAYER_ACTIVE.load(Ordering::Relaxed) {
        return false;
    }
    let keys = FILTER_KEYS
        .lock()
        .map_or([0_u16; MAX_FILTER_KEYS], |keys| *keys);
    let count = FILTER_KEY_COUNT.load(Ordering::Relaxed);
    let Some(slot) = keys
        .iter()
        .take(count)
        .position(|key| *key == u16::try_from(vk).unwrap_or_default())
    else {
        return false;
    };
    let bit = 1_u32 << slot;
    let now = Instant::now();
    let mut last_down = LAST_DOWN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if HELD_BITS.load(Ordering::Relaxed) & bit != 0 {
        let stale =
            last_down[slot].is_none_or(|last| now.saturating_duration_since(last) > MAX_REPEAT_GAP);
        last_down[slot] = Some(now);
        if stale {
            log::warn!(
                "repeat filter: key {vk:#04x} was held without a key-up; treating this keydown as a new press"
            );
            false
        } else {
            true // already held: this keydown is an auto-repeat
        }
    } else {
        HELD_BITS.fetch_or(bit, Ordering::Relaxed);
        last_down[slot] = Some(now);
        log::info!(
            "repeat filter: key {vk:#04x} pressed while the layer is active; \
             its auto-repeats will be eaten"
        );
        false // first press: let it through
    }
}

/// Clear the held-bit for `vk` on key-up so the next press passes through.
fn clear_held_bit(vk: u32) -> bool {
    let _state = STATE_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let keys = FILTER_KEYS
        .lock()
        .map_or([0_u16; MAX_FILTER_KEYS], |keys| *keys);
    let count = FILTER_KEY_COUNT.load(Ordering::Relaxed);
    if let Some(slot) = keys
        .iter()
        .take(count)
        .position(|key| *key == u16::try_from(vk).unwrap_or_default())
    {
        HELD_BITS.fetch_and(!(1_u32 << slot), Ordering::Relaxed);
        if let Ok(mut last_down) = LAST_DOWN.lock() {
            last_down[slot] = None;
        }
        true
    } else {
        false
    }
}

/// Update the emergency-exit chord bits. Returns `true` when the key-down
/// would complete the chord and must be swallowed.
fn next_exit_combo(state: u32, vk: u32, down: bool) -> (u32, bool) {
    let bit = match u16::try_from(vk) {
        Ok(VK_LCONTROL) => EXIT_CTRL_BIT,
        Ok(VK_SPACE) => EXIT_SPACE_BIT,
        Ok(VK_ESCAPE) => EXIT_ESC_BIT,
        _ => return (state, false),
    };
    if down {
        let next = state | bit;
        (next, next & EXIT_COMBO_MASK == EXIT_COMBO_MASK)
    } else {
        (state & !bit, false)
    }
}

/// Track the chord on the hook thread.
fn track_exit_combo(vk: u32, down: bool) -> bool {
    let current = EXIT_COMBO_BITS.load(Ordering::Relaxed);
    let (next, block) = next_exit_combo(current, vk, down);
    EXIT_COMBO_BITS.store(next, Ordering::Relaxed);
    block
}

/// LL keyboard hook procedure.
///
/// # Safety
///
/// Standard hook signature; `lparam` points to a `KBDLLHOOKSTRUCT` provided
/// by Windows for the duration of the call.
#[allow(unsafe_code)]
unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: Windows guarantees the struct is valid for the hook call.
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let injected = info.flags & LLKHF_INJECTED != 0;
        if !injected {
            let message = u32::try_from(wparam).unwrap_or_default();
            if matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN) {
                if track_exit_combo(info.vkCode, true) {
                    return 1; // swallow the final key of kanata's exit chord
                }
                if is_repeat_to_eat(info.vkCode) {
                    return 1; // eat the auto-repeat
                }
            } else if matches!(message, WM_KEYUP | WM_SYSKEYUP) {
                let _ = track_exit_combo(info.vkCode, false);
                let tracked = clear_held_bit(info.vkCode);
                if LAYER_ACTIVE.load(Ordering::Relaxed)
                    && (tracked || info.vkCode == u32::from(CAPSLOCK_VK))
                    && let Ok(vk) = u16::try_from(info.vkCode)
                {
                    let handler = RELEASE_HANDLER
                        .lock()
                        .ok()
                        .and_then(|handler| handler.clone());
                    if let Some(handler) = handler {
                        handler(vk);
                    }
                }
            }
        }
    }
    // SAFETY: mandatory continuation for LL hooks that do not block.
    unsafe { CallNextHookEx(HHOOK.load(Ordering::Relaxed), code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::{EXIT_COMBO_MASK, next_exit_combo};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_LCONTROL, VK_SPACE};

    #[test]
    fn exit_chord_is_swallowed_only_when_the_third_key_goes_down() {
        let (state, blocked) = next_exit_combo(0, u32::from(VK_LCONTROL), true);
        assert!(!blocked);
        let (state, blocked) = next_exit_combo(state, u32::from(VK_SPACE), true);
        assert!(!blocked);
        let (state, blocked) = next_exit_combo(state, u32::from(VK_ESCAPE), true);
        assert!(blocked);
        assert_eq!(state & EXIT_COMBO_MASK, EXIT_COMBO_MASK);
        let (state, blocked) = next_exit_combo(state, u32::from(VK_ESCAPE), false);
        assert!(!blocked);
        assert_eq!(state & EXIT_COMBO_MASK, EXIT_COMBO_MASK & !(1 << 2));
    }

    #[test]
    fn unrelated_keys_do_not_change_the_exit_chord() {
        let (state, blocked) = next_exit_combo(0, u32::from(b'A'), true);
        assert_eq!(state, 0);
        assert!(!blocked);
    }
}
