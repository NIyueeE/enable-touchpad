//! Keyboard hook that blocks kanata's hard-coded emergency-exit chord.
//!
//! kanata's non-GUI Windows build exits the whole process when it sees the
//! physical `LControl+Space+Escape` chord (`check_for_exit`). Since the engine
//! is embedded in the tray app, that would also terminate settings, the
//! watchdog and the tray. This module installs a low-level keyboard hook
//! *after* kanata's, so it sees keyboard input first and swallows the key-down
//! that would complete the chord.
//!
//! The hook does no allocations, locking, logging or input injection. It asks
//! Windows for the physical state of the other two chord keys, updates
//! lock-free tracking state and calls `CallNextHookEx` for every event it does
//! not block. That keeps the callback far inside Windows' low-level-hook
//! timeout and makes the physical key state authoritative, so a missed key-up
//! cannot leave Escape permanently blocked.
//!
//! The hook also records the physical `CapsLock` down/up state for the engine
//! supervisor, using only atomics in the callback. [`capslock_observation`]
//! is the event-driven source for turning the touchpad off and repairing a
//! layer that outlived the key; [`capslock_hardware_is_down`] is a separate
//! diagnostic comparison.
//!
//! Per-virtual-key key-up counts and optional swallow-key-down-until-key-up
//! flags let the focused-WebView2 fallback release a held mouse button after
//! focus moves to a native window without letting kanata misread auto-repeat
//! as a fresh key press.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CAPITAL, VK_ESCAPE, VK_LCONTROL, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
    SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

/// The installed hook handle, for `CallNextHookEx`.
static HHOOK: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// Set once the hook thread has installed the hook successfully.
static INSTALLED: OnceLock<()> = OnceLock::new();
/// Serializes concurrent installation attempts.
static INSTALL_LOCK: Mutex<()> = Mutex::new(());
/// Whether the hook has observed any physical `CapsLock` event.
static CAPSLOCK_SEEN: AtomicBool = AtomicBool::new(false);
/// Whether the latest hook-observed physical `CapsLock` event was a key-down.
static CAPSLOCK_DOWN: AtomicBool = AtomicBool::new(false);
/// Number of hook-observed `CapsLock` down/up transitions (auto-repeat excluded).
static CAPSLOCK_TRANSITIONS: AtomicU64 = AtomicU64::new(0);
/// Number of hook-observed physical `CapsLock` key-up events. Unlike the
/// transition count, this advances even when the matching key-down was missed
/// while a Chromium window held focus.
static CAPSLOCK_KEYUPS: AtomicU64 = AtomicU64::new(0);
/// Number of tracked virtual keys (0 through 255).
const TRACKED_VK_COUNT: usize = 256;
/// Monotonic physical key-up counts per virtual key, used by the WebView2
/// fallback to release a mouse button whose key-up happened after focus left.
static KEYUP_COUNTS: [AtomicU64; TRACKED_VK_COUNT] =
    [const { AtomicU64::new(0) }; TRACKED_VK_COUNT];
/// Virtual keys whose key-down/auto-repeat events are swallowed until their
/// next physical key-up. The key-up itself is recorded and passed through so
/// the OS does not see a stuck key.
static SWALLOW_UNTIL_KEYUP: [AtomicBool; TRACKED_VK_COUNT] =
    [const { AtomicBool::new(false) }; TRACKED_VK_COUNT];

/// Event-driven physical `CapsLock` state observed by the exit-guard hook.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CapsLockObservation {
    /// Whether this hook has seen at least one physical `CapsLock` event.
    pub seen: bool,
    /// Whether the latest physical `CapsLock` event was a key-down.
    pub down: bool,
    /// Count of observed down/up transitions, excluding key auto-repeat.
    pub transitions: u64,
}

/// Install the exit-guard hook. Call **after** kanata installed its hook.
///
/// The hook runs on its own message-pumping thread, so callers do not need a
/// message loop. Later calls return the cached result.
///
/// # Errors
///
/// Returns a message when the hook could not be installed, its thread could
/// not be started, or the install did not complete in time.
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
        .name("exit-guard".to_string())
        .spawn(move || run_hook_thread(result_tx))
        .map_err(|error| format!("exit guard thread failed to start: {error}"))?;
    result_rx
        .recv_timeout(Duration::from_secs(5))
        .map_err(|error| format!("exit guard installation did not complete: {error}"))??;
    let _ = INSTALLED.set(());
    Ok(())
}

/// Physical `CapsLock` state recorded by the exit-guard hook.
///
/// This is event-driven and independent of `GetAsyncKeyState`, which can
/// disagree in background or non-active-desktop situations. `seen` is `false`
/// until the hook observes a `CapsLock` event, letting callers avoid acting on
/// an uninitialised state.
#[must_use]
pub fn capslock_observation() -> CapsLockObservation {
    CapsLockObservation {
        seen: CAPSLOCK_SEEN.load(Ordering::Acquire),
        down: CAPSLOCK_DOWN.load(Ordering::Acquire),
        transitions: CAPSLOCK_TRANSITIONS.load(Ordering::Acquire),
    }
}

/// Count of physical `CapsLock` key-up events observed by the hook.
///
/// This is monotonic and also advances when the hook missed the preceding
/// key-down, which lets the WebView2 fallback detect a release after focus
/// moves away from Chromium.
#[must_use]
pub fn capslock_keyup_count() -> u64 {
    CAPSLOCK_KEYUPS.load(Ordering::Acquire)
}

/// Number of physical key-up events observed for virtual key `vk`.
///
/// This also counts a key-up whose key-down was missed while a Chromium
/// window suppressed low-level hooks.
#[must_use]
pub fn keyup_count(vk: u16) -> u64 {
    KEYUP_COUNTS
        .get(usize::from(vk))
        .map_or(0, |counter| counter.load(Ordering::Acquire))
}

/// Swallow physical key-down and auto-repeat events for `vk` until its next
/// physical key-up, which is recorded and passed through.
///
/// The WebView2 fallback uses this during focus handoff for click keys that
/// were already down when the settings window lost focus, so kanata does not
/// misread an auto-repeat as a fresh press.
pub fn set_swallow_keydown(vk: u16, swallow: bool) {
    if let Some(flag) = SWALLOW_UNTIL_KEYUP.get(usize::from(vk)) {
        flag.store(swallow, Ordering::Release);
    }
}

/// Whether physical `CapsLock` is currently held down according to Windows'
/// asynchronous hardware state. Used for diagnostics only.
///
/// This reads the high bit of `GetAsyncKeyState`. It has documented failure
/// cases when the desktop is not active, so it must not gate the layer.
#[must_use]
pub fn capslock_hardware_is_down() -> bool {
    key_is_down(VK_CAPITAL)
}

/// Record one physical `CapsLock` key-down/key-up in the hook.
fn observe_capslock(vk: u32, down: bool) {
    if vk != u32::from(VK_CAPITAL) {
        return;
    }
    let previous_down = CAPSLOCK_DOWN.swap(down, Ordering::AcqRel);
    CAPSLOCK_SEEN.store(true, Ordering::Release);
    if previous_down != down {
        let _ = CAPSLOCK_TRANSITIONS.fetch_add(1, Ordering::AcqRel);
    }
    if !down {
        let _ = CAPSLOCK_KEYUPS.fetch_add(1, Ordering::AcqRel);
    }
}

/// Index into the per-key tracking arrays when `vk` is in range.
fn tracked_index(vk: u32) -> Option<usize> {
    usize::try_from(vk)
        .ok()
        .filter(|index| *index < TRACKED_VK_COUNT)
}

/// Whether a physical key-down for `vk` is armed to be swallowed.
fn swallow_keydown(vk: u32) -> bool {
    tracked_index(vk).is_some_and(|index| SWALLOW_UNTIL_KEYUP[index].load(Ordering::Acquire))
}

/// Record one physical key-up and disarm any swallow armed for that key.
fn record_physical_keyup(vk: u32) {
    if let Some(index) = tracked_index(vk) {
        let _ = KEYUP_COUNTS[index].fetch_add(1, Ordering::AcqRel);
        SWALLOW_UNTIL_KEYUP[index].store(false, Ordering::Release);
    }
}

/// Whether the key-down for `vk` would complete kanata's exit chord.
fn completes_exit_chord(vk: u32) -> bool {
    match vk {
        vk if vk == u32::from(VK_LCONTROL) => key_is_down(VK_SPACE) && key_is_down(VK_ESCAPE),
        vk if vk == u32::from(VK_SPACE) => key_is_down(VK_LCONTROL) && key_is_down(VK_ESCAPE),
        vk if vk == u32::from(VK_ESCAPE) => key_is_down(VK_LCONTROL) && key_is_down(VK_SPACE),
        _ => false,
    }
}

/// Read the high (currently pressed) bit of a virtual key.
#[expect(
    unsafe_code,
    reason = "GetAsyncKeyState is the only authoritative physical key-state query"
)]
fn key_is_down(vk: u16) -> bool {
    // SAFETY: GetAsyncKeyState takes a virtual-key code and has no pointer or
    // ownership contract. The high bit is documented as the current pressed
    // state; the low bit (pressed since the last call) is intentionally ignored.
    let state = unsafe { GetAsyncKeyState(i32::from(vk)) };
    state < 0
}

/// Install the hook and pump this thread's messages.
#[expect(
    unsafe_code,
    reason = "Win32 low-level hook installation and message pump require unsafe calls"
)]
fn run_hook_thread(result_tx: std::sync::mpsc::SyncSender<Result<(), String>>) {
    // SAFETY: WH_KEYBOARD_LL with the static hook procedure below; the module
    // handle is null for a global low-level hook, and thread id 0 installs it
    // on this thread, which then pumps messages.
    let handle =
        unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0) };
    if handle.is_null() {
        let error = std::io::Error::last_os_error();
        let _ = result_tx.send(Err(format!(
            "keyboard exit guard hook failed to install: {error}"
        )));
        return;
    }
    HHOOK.store(handle, Ordering::Relaxed);
    log::info!("keyboard exit guard installed");
    let _ = result_tx.send(Ok(()));

    // SAFETY: MSG is a plain Win32 message structure. MaybeUninit is zeroed and
    // only read after GetMessageW reports that it wrote a message.
    let mut message = std::mem::MaybeUninit::<MSG>::zeroed();
    loop {
        // SAFETY: The pointer refers to a valid, owned MSG variable.
        let result = unsafe { GetMessageW(message.as_mut_ptr(), std::ptr::null_mut(), 0, 0) };
        if result <= 0 {
            return;
        }
        // SAFETY: GetMessageW returned a positive value, so `message` is
        // initialised and remains valid for the duration of this loop.
        unsafe {
            let message = message.assume_init_ref();
            let _ = TranslateMessage(message);
            let _ = DispatchMessageW(message);
        }
    }
}

/// Low-level keyboard hook procedure.
///
/// # Safety
///
/// Standard hook signature; `lparam` points to a `KBDLLHOOKSTRUCT` provided
/// by Windows for the duration of the call when `code` is `HC_ACTION` (0).
#[expect(
    unsafe_code,
    reason = "Win32 low-level hook callback requires its raw signature and pointer read"
)]
unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == 0 {
        // SAFETY: Windows guarantees the struct is valid for an HC_ACTION
        // callback for the duration of this call.
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let injected = info.flags & LLKHF_INJECTED != 0;
        if !injected {
            let message = u32::try_from(wparam).unwrap_or_default();
            if matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN) {
                if swallow_keydown(info.vkCode) {
                    return 1;
                }
                observe_capslock(info.vkCode, true);
                if completes_exit_chord(info.vkCode) {
                    return 1;
                }
            } else if matches!(message, WM_KEYUP | WM_SYSKEYUP) {
                record_physical_keyup(info.vkCode);
                observe_capslock(info.vkCode, false);
            }
        }
    }
    // SAFETY: mandatory continuation for LL hooks that do not block.
    unsafe { CallNextHookEx(HHOOK.load(Ordering::Relaxed), code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::{
        CAPSLOCK_DOWN, CAPSLOCK_KEYUPS, CAPSLOCK_SEEN, CAPSLOCK_TRANSITIONS, VK_CAPITAL, VK_ESCAPE,
        VK_LCONTROL, VK_SPACE, capslock_keyup_count, capslock_observation, completes_exit_chord,
        keyup_count, observe_capslock, record_physical_keyup, set_swallow_keydown, swallow_keydown,
    };
    use std::sync::atomic::Ordering;

    #[test]
    fn unrelated_keys_do_not_complete_the_exit_chord() {
        assert!(!completes_exit_chord(0x41));
        assert!(!completes_exit_chord(u32::from(VK_LCONTROL)));
        assert!(!completes_exit_chord(u32::from(VK_SPACE)));
        assert!(!completes_exit_chord(u32::from(VK_ESCAPE)));
    }

    #[test]
    fn capslock_observation_tracks_transitions_but_not_auto_repeat() {
        CAPSLOCK_SEEN.store(false, Ordering::Relaxed);
        CAPSLOCK_DOWN.store(false, Ordering::Relaxed);
        CAPSLOCK_TRANSITIONS.store(0, Ordering::Relaxed);
        CAPSLOCK_KEYUPS.store(0, Ordering::Relaxed);
        observe_capslock(0x41, true);
        assert!(!capslock_observation().seen);
        observe_capslock(u32::from(VK_CAPITAL), true);
        assert_eq!(
            capslock_observation(),
            super::CapsLockObservation {
                seen: true,
                down: true,
                transitions: 1,
            }
        );
        observe_capslock(u32::from(VK_CAPITAL), true);
        assert_eq!(capslock_observation().transitions, 1);
        observe_capslock(u32::from(VK_CAPITAL), false);
        assert_eq!(capslock_keyup_count(), 1);
        assert_eq!(
            capslock_observation(),
            super::CapsLockObservation {
                seen: true,
                down: false,
                transitions: 2,
            }
        );
    }

    #[test]
    fn per_key_keyup_tracking_disarms_the_swallow() {
        let vk = 0xFE_u16;
        set_swallow_keydown(vk, true);
        assert!(swallow_keydown(u32::from(vk)));
        record_physical_keyup(u32::from(vk));
        assert_eq!(keyup_count(vk), 1);
        assert!(!swallow_keydown(u32::from(vk)));
    }
}
