//! File logging setup.
//!
//! Logs go to `enable-touchpad.log` in the application data directory, with a
//! fallback to the executable's directory if the data directory is
//! unavailable.

use crate::paths;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Absolute path of the log file, or `None` when no directory is available.
#[must_use]
pub fn log_path() -> Option<PathBuf> {
    data_path("enable-touchpad.log")
}

/// Absolute path of the structured `WebView2` input trace.
#[must_use]
pub fn webview_trace_path() -> Option<PathBuf> {
    data_path("enable-touchpad-webview.ndjson")
}

/// Resolve a file next to the application log, with the executable directory
/// as the fallback.
fn data_path(file_name: &str) -> Option<PathBuf> {
    let directory = paths::data_dir().ok().or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    });
    directory.map(|directory| directory.join(file_name))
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
    let mut config = simplelog::ConfigBuilder::new();
    let _ = config.set_time_offset_to_local();
    config.set_time_format_rfc3339();
    let _ = simplelog::WriteLogger::init(simplelog::LevelFilter::Info, config.build(), file);
}

/// Return the last `limit_bytes` of the application log as UTF-8 text.
///
/// The first partial line after a mid-file seek is dropped so diagnostics do
/// not start in the middle of a record. Returns `None` when no log file can be
/// read.
#[must_use]
pub fn recent_log_text(limit_bytes: u64) -> Option<String> {
    read_log_tail(&log_path()?, limit_bytes).ok()
}

/// Read the tail of an existing log file.
fn read_log_tail(path: &Path, limit_bytes: u64) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let start = length.saturating_sub(limit_bytes);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    if start > 0
        && let Some(line_end) = bytes.iter().position(|byte| *byte == b'\n')
    {
        bytes.drain(..=line_end);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::read_log_tail;
    use std::fs;
    use std::path::PathBuf;

    fn temp_log_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "enable-touchpad-log-tail-{}.log",
            std::process::id()
        ))
    }

    #[test]
    fn log_tail_starts_at_a_record_boundary() {
        let path = temp_log_path();
        let Ok(()) = fs::write(&path, "first\nsecond\nthird\n") else {
            panic!("could not write log fixture");
        };
        let Ok(full) = read_log_tail(&path, 1_024) else {
            panic!("could not read full log fixture");
        };
        assert_eq!(full, "first\nsecond\nthird\n");
        let Ok(tail) = read_log_tail(&path, 10) else {
            panic!("could not read log tail fixture");
        };
        assert_eq!(tail, "third\n");
        let _ = fs::remove_file(&path);
    }
}
