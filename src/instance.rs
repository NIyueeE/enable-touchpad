//! Single-instance guard backed by an OS file lock.

use crate::error::BackendError;
use crate::paths;
use std::fs::{File, OpenOptions};

/// Handle that keeps the single-instance lock for the process lifetime.
///
/// Dropping it releases the lock. The lock file itself is intentionally left
/// behind; it carries no state.
#[derive(Debug)]
pub struct InstanceLock {
    _file: File,
}

/// Try to acquire the single-instance lock.
///
/// # Errors
///
/// Returns an error when another instance already holds the lock, or when the
/// lock file cannot be opened.
pub fn acquire() -> Result<InstanceLock, BackendError> {
    let path = paths::data_dir()?.join("enable-touchpad.lock");
    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&path)?;
    if let Err(error) = file.try_lock() {
        return Err(BackendError::new(format!(
            "instance already running: {error}"
        )));
    }
    Ok(InstanceLock { _file: file })
}
