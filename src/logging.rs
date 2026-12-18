//! File logging setup.
//!
//! Logs go to `enable-touchpad.log` in the application data directory, with a
//! fallback to the executable's directory if the data directory is
//! unavailable.

use crate::paths;

/// Configure file logging. Failing to open the log file is not fatal: the
/// backend still runs, just without a log.
pub fn init() {
    let directory = paths::data_dir().ok().or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    });
    let Some(directory) = directory else {
        return;
    };
    let path = directory.join("enable-touchpad.log");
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
