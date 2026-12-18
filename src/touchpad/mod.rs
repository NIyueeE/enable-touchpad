//! The only platform seam: bringing the system touchpad to a desired state.
//!
//! Everything else in the backend is platform-neutral. Each target compiles
//! exactly one implementation behind `current()`.

use crate::error::BackendError;

#[cfg(not(windows))]
mod unsupported;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
pub use unsupported::UnsupportedTouchpad;
#[cfg(windows)]
pub use windows::WindowsTouchpad;

/// Outcome of a request to make the touchpad match a desired state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncOutcome {
    /// The platform confirmed the touchpad is already in the desired state.
    InSync,
    /// The platform confirmed a mismatch and attempted the state change.
    Corrected,
    /// This platform has no touchpad control backend.
    Unsupported,
}

/// Platform-specific touchpad control.
pub trait Touchpad: Send + Sync {
    /// Make the touchpad match `desired`.
    ///
    /// Implementations must be idempotent and are expected to query the
    /// system state before applying a toggle-only mechanism. They may return
    /// [`SyncOutcome::Unsupported`] when the system cannot provide reliable
    /// state control.
    ///
    /// # Errors
    ///
    /// Returns an error when the platform control operation itself fails.
    fn sync(&self, desired: bool) -> Result<SyncOutcome, BackendError>;
}

/// Construct the implementation compiled for this target.
#[must_use]
pub fn current() -> CurrentTouchpad {
    #[cfg(windows)]
    {
        WindowsTouchpad
    }
    #[cfg(not(windows))]
    {
        UnsupportedTouchpad
    }
}

#[cfg(windows)]
/// Touchpad implementation compiled for this target.
pub type CurrentTouchpad = WindowsTouchpad;
#[cfg(not(windows))]
/// Touchpad implementation compiled for this target.
pub type CurrentTouchpad = UnsupportedTouchpad;

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(not(windows))]
    fn unsupported_target_reports_unsupported() {
        use super::{SyncOutcome, Touchpad, current};

        assert_eq!(current().sync(true), Ok(SyncOutcome::Unsupported));
    }
}
