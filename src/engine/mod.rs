//! Input engine boundary.
//!
//! The engine owns keyboard capture, the `CapsLock` tap/hold gesture and the
//! mouse layer. It reports layer transitions as [`LayerEvent`] values. The
//! kanata configuration is shared; only the platform-specific embedding lives
//! in the child module, so exactly one implementation is compiled per target.

#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub use unsupported::{Engine, start_engine};
#[cfg(windows)]
pub use windows::{Engine, start_engine};

/// `true` when the mouse layer became active, `false` when it was left.
pub type LayerEvent = bool;
