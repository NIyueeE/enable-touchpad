//! Portable application data-directory resolution.

use crate::error::BackendError;
use std::path::PathBuf;

/// Name of the directory below the OS user-data directory.
const APP_DIR_NAME: &str = "enable-touchpad";

/// Return the application data directory, creating it on first use.
///
/// This is `%APPDATA%\enable-touchpad` on Windows, `$XDG_DATA_HOME` or
/// `~/.local/share/enable-touchpad` on Linux, and
/// `~/Library/Application Support/enable-touchpad` on macOS.
///
/// # Errors
///
/// Returns an error when the OS user-data directory cannot be determined or
/// the directory cannot be created.
pub fn data_dir() -> Result<PathBuf, BackendError> {
    let base = dirs::data_dir()
        .ok_or_else(|| BackendError::new("cannot determine the user data directory"))?;
    let directory = base.join(APP_DIR_NAME);
    std::fs::create_dir_all(&directory)?;
    Ok(directory)
}
