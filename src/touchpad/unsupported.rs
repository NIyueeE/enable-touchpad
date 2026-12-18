//! Placeholder for platforms without a touchpad backend.

use super::{SyncOutcome, Touchpad};
use crate::error::BackendError;

/// Touchpad controller used when the target has no implementation.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnsupportedTouchpad;

impl Touchpad for UnsupportedTouchpad {
    fn sync(&self, _desired: bool) -> Result<SyncOutcome, BackendError> {
        Ok(SyncOutcome::Unsupported)
    }
}
