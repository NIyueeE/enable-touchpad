//! Windows 11 precision-touchpad implementation.
//!
//! The state query is `SPI_GETTOUCHPADPARAMETERS`; the soft toggle is the
//! documented Precision Touchpad driver hotkey `Ctrl+Win+F24`, injected with
//! `SendInput`. The state is checked before every toggle, so the toggle-only
//! hotkey behaves like a set operation.

use super::{SyncOutcome, Touchpad};
use crate::error::BackendError;

/// Touchpad controller for Windows 11 precision touchpads.
#[derive(Debug, Clone, Copy, Default)]
pub struct WindowsTouchpad;

impl Touchpad for WindowsTouchpad {
    fn sync(&self, desired: bool) -> Result<SyncOutcome, BackendError> {
        match etp_ffi::touchpad_enabled() {
            Ok(actual) if actual == desired => Ok(SyncOutcome::InSync),
            Ok(_) => {
                etp_ffi::chord::tap().map_err(BackendError::new)?;
                Ok(SyncOutcome::Corrected)
            }
            Err(_) => Ok(SyncOutcome::Unsupported),
        }
    }
}
