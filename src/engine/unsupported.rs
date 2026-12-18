//! Placeholder for platforms without an input-engine implementation.

use crate::config::AppConfig;
use crate::engine::LayerEvent;
use crate::error::BackendError;
use std::sync::mpsc::SyncSender;

/// Fail because this target has no input engine backend.
///
/// # Errors
///
/// Always returns an error on this platform.
pub fn start_engine(
    _config: &AppConfig,
    _layer_events: SyncSender<LayerEvent>,
) -> Result<(), BackendError> {
    Err(BackendError::new(
        "enable-touchpad has no input engine backend for this platform",
    ))
}
