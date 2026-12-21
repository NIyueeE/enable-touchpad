//! Core backend for enable-touchpad.
//!
//! The product has two behaviours: holding `CapsLock` enters a touchpad layer
//! whose three configured keys act as the main mouse buttons, and releasing
//! it (or tapping it briefly) returns to normal behaviour. Everything except
//! the touchpad's own state control is platform-neutral.

mod backend;
pub mod config;
pub mod engine;
pub mod generator;
pub mod instance;
pub mod keys;
pub mod logging;
pub mod paths;
pub mod touchpad;
pub mod watchdog;
#[cfg(any(windows, test))]
mod webview_input;
#[cfg(any(windows, test))]
mod webview_trace;

mod error;

pub use backend::{Backend, BackendStatus};
pub use error::BackendError;
