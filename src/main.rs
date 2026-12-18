//! Headless backend for enable-touchpad.
//!
//! Composition root for the Windows backend: it loads the configuration,
//! starts the embedded kanata input engine, installs the auto-repeat filter
//! and runs the touchpad state watchdog. The tray icon, settings window and
//! cursor badge are intentionally not part of this build; a future frontend
//! will be designed separately.
//!
//! The architecture stays layered:
//!
//! 1. `etp-core` — pure domain logic (config model, key allowlist, kanata
//!    config generator), unit-tested on every host;
//! 2. `etp-platform` — the single platform-adaptation layer (OS paths,
//!    embedded input engine, touchpad state query);
//! 3. this binary — backend composition and lifecycle.
//!
//! Non-Windows targets build a stub that reports the missing backend so the
//! repository's host-side gates and release pipeline keep working.

#[cfg(windows)]
mod config_store;
#[cfg(windows)]
mod logging;
#[cfg(windows)]
mod watchdog;

#[cfg(windows)]
use etp_core::{AppConfig, HOLD_KEY, KEY_NONE};

/// Long form of the version flag.
const VERSION_FLAG: &str = "--version";
/// Short form of the version flag.
const VERSION_FLAG_SHORT: &str = "-V";

fn main() {
    let version_requested = std::env::args_os().skip(1).any(|arg| {
        arg.to_str()
            .is_some_and(|arg| arg == VERSION_FLAG || arg == VERSION_FLAG_SHORT)
    });
    if version_requested {
        println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
        return;
    }

    #[cfg(windows)]
    run();
    #[cfg(not(windows))]
    println!(
        "{}: no touchpad backend on this platform (Windows 11 only)",
        env!("CARGO_PKG_NAME")
    );
}

/// Start the headless Windows backend and keep it running.
#[cfg(windows)]
fn run() {
    let platform = etp_platform::current();
    logging::init(platform);

    if let Err(e) = etp_ffi::instance_lock::acquire("Local\\enable-touchpad-instance") {
        log::error!("{e}; exiting");
        std::process::exit(1);
    }
    log::info!("single-instance lock acquired");

    let cfg = config_store::load_or_init(platform);
    let state = std::sync::Arc::new(watchdog::WatchdogState::new(platform));
    state.set_managed(cfg.feature_enabled);

    let (layer_tx, layer_rx) = std::sync::mpsc::sync_channel(8);
    if let Err(e) = platform.start_engine(&cfg, layer_tx) {
        log::error!("input engine failed to start: {e}");
        std::process::exit(1);
    }
    watchdog::spawn(std::sync::Arc::clone(&state), layer_rx);

    // Install AFTER kanata: LL hooks run last-installed-first, and the repeat
    // filter must see auto-repeats before kanata does.
    if let Err(e) = etp_ffi::repeat_filter::install() {
        log::warn!("repeat filter unavailable: {e}; held-key drags may stutter");
    } else {
        set_repeat_filter_keys(&cfg);
    }

    log::info!("backend running without a UI or tray; stop the process to exit");
    loop {
        std::thread::park();
    }
}

/// Push the configured layer-key virtual keys into the auto-repeat filter.
#[cfg(windows)]
fn set_repeat_filter_keys(cfg: &AppConfig) {
    let vks: Vec<u16> = [
        cfg.left_click_key.as_str(),
        cfg.middle_click_key.as_str(),
        cfg.right_click_key.as_str(),
        cfg.capslock_key.as_str(),
    ]
    .into_iter()
    .filter(|code| *code != KEY_NONE && *code != HOLD_KEY)
    .filter_map(etp_core::code_to_vk)
    .collect();
    etp_ffi::repeat_filter::set_keys(&vks);
}
