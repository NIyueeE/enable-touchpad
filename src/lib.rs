//! Core backend for enable-touchpad.
//!
//! The product has two behaviours: holding `CapsLock` enters a touchpad layer
//! whose three configured keys act as the main mouse buttons, and releasing
//! it (or tapping it briefly) returns to normal behaviour. Everything except
//! the touchpad's own state control is platform-neutral.

pub mod config;
pub mod engine;
pub mod generator;
pub mod instance;
pub mod keys;
pub mod logging;
pub mod paths;
pub mod touchpad;
pub mod watchdog;

mod error;

pub use error::BackendError;

/// Run the headless Windows backend.
///
/// Initialises logging, takes the single-instance lock, loads the config,
/// starts the watchdog and the input engine, and keeps the process alive.
///
/// # Errors
///
/// Returns an error when the single-instance lock cannot be acquired, the
/// generated config cannot be written, or the input engine cannot start.
#[cfg(windows)]
pub fn run() -> Result<(), BackendError> {
    logging::init();
    let _instance = instance::acquire()?;
    log::info!("single-instance lock acquired");

    let config = config::load_or_init();
    let state = std::sync::Arc::new(watchdog::Watchdog::new(touchpad::current()));
    let (layer_tx, layer_rx) = std::sync::mpsc::sync_channel(8);
    let _watchdog = watchdog::spawn(std::sync::Arc::clone(&state), layer_rx);

    engine::start_engine(&config, layer_tx)?;
    log::info!("backend running without a UI or tray; stop the process to exit");
    loop {
        std::thread::park();
    }
}
