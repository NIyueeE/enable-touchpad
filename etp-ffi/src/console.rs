//! Hidden-console guard for the embedded kanata engine.
//!
//! kanata's non-GUI Windows hook startup calls
//! `AttachConsole(ATTACH_PARENT_PROCESS)` and panics when that call succeeds.
//! A GUI-subsystem process launched from PowerShell or cmd therefore kills its
//! engine thread, while the same process launched from Explorer is fine.
//!
//! Giving the process its own hidden console makes the later `AttachConsole`
//! fail (a process can only be attached to one console), which is the branch
//! kanata handles correctly. A process that already has a console — a debug
//! build launched from a terminal — is left untouched.

use windows_sys::Win32::System::Console::{AllocConsole, GetConsoleWindow};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

/// Ensure the process owns a hidden console when it does not already have one.
///
/// This is safe to call more than once and from any thread. It must run before
/// kanata's event loop starts. Returns `false` only when the process has no
/// console and Windows refuses to allocate one, the condition that would make
/// kanata panic when it tries to attach to the parent console.
#[expect(
    unsafe_code,
    reason = "AllocConsole/GetConsoleWindow/ShowWindow are Win32 console APIs"
)]
pub fn claim_hidden_console() -> bool {
    // SAFETY: AllocConsole/GetConsoleWindow/ShowWindow take no pointers and
    // are valid for any process. We only hide the console we just allocated;
    // an existing console (terminal-hosted debug build) is left visible.
    unsafe {
        if !GetConsoleWindow().is_null() {
            return true;
        }
        if AllocConsole() == 0 {
            return false;
        }
        let window = GetConsoleWindow();
        if !window.is_null() {
            let _ = ShowWindow(window, SW_HIDE);
        }
        !GetConsoleWindow().is_null()
    }
}
