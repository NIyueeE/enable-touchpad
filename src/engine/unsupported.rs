//! Placeholder for platforms without an input-engine implementation.

use crate::config::AppConfig;
use crate::error::BackendError;
use std::sync::mpsc::SyncSender;

use super::LayerEvent;

/// A running input engine. This target never has one.
#[derive(Debug, Default, Clone, Copy)]
pub struct Engine;

impl Engine {
    /// Fail because this target has no input engine to reload.
    ///
    /// # Errors
    ///
    /// Always returns an error on this platform.
    pub fn apply_config(&self, _config: &AppConfig) -> Result<(), BackendError> {
        Err(BackendError::new(
            "enable-touchpad has no input engine backend for this platform",
        ))
    }
}

/// Fail because this target has no input engine backend.
///
/// # Errors
///
/// Always returns an error on this platform.
pub fn start_engine(
    _config: &AppConfig,
    _layer_events: SyncSender<LayerEvent>,
) -> Result<Engine, BackendError> {
    Err(BackendError::new(
        "enable-touchpad has no input engine backend for this platform",
    ))
}
