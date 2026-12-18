//! File logging setup.
//!
//! Logs go to `enable-touchpad.log` in the application data directory, with a
//! fallback to the executable's directory if the data directory is
//! unavailable.

use crate::paths;
use std::path::PathBuf;

/// Absolute path of the log file, or `None` when no directory is available.
#[must_use]
pub fn log_path() -> Option<PathBuf> {
    let directory = paths::data_dir().ok().or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    });
    directory.map(|directory| directory.join("enable-touchpad.log"))
}

/// Configure file logging. Failing to open the log file is not fatal: the
/// backend still runs, just without a log.
pub fn init() {
    let Some(path) = log_path() else {
        return;
    };
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    else {
        return;
    };
    let _ = simplelog::WriteLogger::init(
        simplelog::LevelFilter::Info,
        simplelog::Config::default(),
        file,
    );
}
