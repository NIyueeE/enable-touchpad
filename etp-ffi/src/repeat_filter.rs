//! Auto-repeat filter for the mouse layer.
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

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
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
/// How many entries of [`FILTER_KEYS`] are meaningful.
static FILTER_KEY_COUNT: AtomicUsize = AtomicUsize::new(0);
/// The installed hook handle, for `CallNextHookEx`.
static HHOOK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Installation result, so concurrent first events share one attempt.
static INSTALL: OnceLock<Result<(), String>> = OnceLock::new();

/// At most the three mouse buttons plus headroom are filterable.
const MAX_FILTER_KEYS: usize = 8;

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
    if let Ok(mut keys) = FILTER_KEYS.lock() {
        *keys = filtered;
        FILTER_KEY_COUNT.store(count, Ordering::Relaxed);
        HELD_BITS.store(0, Ordering::Relaxed);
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
    if !active {
        HELD_BITS.store(0, Ordering::Relaxed);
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
    INSTALL
        .get_or_init(|| {
            let (result_tx, result_rx) = std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("repeat-filter".to_string())
                .spawn(move || run_filter_thread(result_tx))
                .map_err(|error| format!("repeat filter thread failed to start: {error}"))?;
            result_rx
                .recv()
                .map_err(|error| format!("repeat filter thread exited: {error}"))?
        })
        .clone()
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
    if HELD_BITS.load(Ordering::Relaxed) & bit != 0 {
        true // already held: this keydown is an auto-repeat
    } else {
        HELD_BITS.fetch_or(bit, Ordering::Relaxed);
        log::info!(
            "repeat filter: key {vk:#04x} pressed while the layer is active; \
             its auto-repeats will be eaten"
        );
        false // first press: let it through
    }
}

/// Clear the held-bit for `vk` on key-up so the next press passes through.
fn clear_held_bit(vk: u32) {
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
    }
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
            match u32::try_from(wparam).unwrap_or_default() {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    if is_repeat_to_eat(info.vkCode) {
                        return 1; // eat the auto-repeat
                    }
                }
                WM_KEYUP | WM_SYSKEYUP => clear_held_bit(info.vkCode),
                _ => {}
            }
        }
    }
    // SAFETY: mandatory continuation for LL hooks that do not block.
    unsafe { CallNextHookEx(HHOOK.load(Ordering::Relaxed), code, wparam, lparam) }
}
