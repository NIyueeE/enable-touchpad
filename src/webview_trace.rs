//! Bounded, structured NDJSON tracing for the `WebView2` input fallback.
//!
//! One record is appended for each worker wake and contains the triggering
//! event, every output read and action in order, and the state before and
//! after. The trace stays off the low-level hook thread and is written only
//! by the fallback worker, so file I/O cannot delay keyboard input.

use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Schema version of the trace records.
pub(crate) const TRACE_SCHEMA_VERSION: u8 = 1;
/// Rotate the active trace once it would grow beyond this size.
const MAX_TRACE_BYTES: u64 = 4 * 1024 * 1024;
/// Suffix of the single rotated trace generation.
const ROTATED_SUFFIX: &str = "old";

/// Mouse button name in a trace action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TraceMouseButton {
    /// Primary mouse button.
    Left,
    /// Middle mouse button.
    Middle,
    /// Secondary mouse button.
    Right,
}

/// One observable read or side effect performed by the fallback state machine.
///
/// Reads are recorded with the value actually observed, so a trace proves
/// whether the worker saw a hook observation before deciding anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "effect", rename_all = "snake_case")]
pub(crate) enum TraceEffect {
    /// Read the hook's physical `CapsLock` key-up count.
    CapslockKeyup {
        /// Monotonic count returned by the hook.
        count: u64,
    },
    /// Read the hook's physical key-up count for one DOM key.
    Keyup {
        /// DOM key code queried.
        code: String,
        /// Monotonic count returned by the hook.
        count: u64,
    },
    /// Read the last effective layer state mirrored from the supervisor.
    LayerActive {
        /// Whether the layer was active at the read.
        active: bool,
    },
    /// Publish the fallback layer state.
    SetLayer {
        /// Requested layer state.
        active: bool,
    },
    /// Press one synthesized mouse button.
    PressMouse {
        /// Button pressed.
        button: TraceMouseButton,
    },
    /// Release one synthesized mouse button.
    ReleaseMouse {
        /// Button released.
        button: TraceMouseButton,
    },
    /// Tap `CapsLock` once to undo the native hold toggle.
    TapCapslock,
    /// Publish the kanata handoff state.
    SetHandoff {
        /// Whether the layer is now handed off.
        active: bool,
    },
    /// Arm or disarm swallowing physical key-down events for one key.
    SetSwallow {
        /// DOM key code affected.
        code: String,
        /// Whether key-down events are swallowed.
        swallow: bool,
    },
    /// Ask the layer supervisor to release a stray mouse layer.
    RequestRelease,
}

/// Append-only JSON-lines sink with one rotated generation.
#[derive(Debug)]
pub(crate) struct TraceSink {
    path: PathBuf,
    rotated_path: PathBuf,
    file: Option<File>,
    bytes: u64,
    limit: u64,
}

impl TraceSink {
    /// Open `path` for appending, retaining earlier records until rotation.
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        Self::open_with_limit(path, MAX_TRACE_BYTES)
    }

    /// Open with an explicit rotation limit.
    fn open_with_limit(path: PathBuf, limit: u64) -> io::Result<Self> {
        let file = open_append(&path)?;
        let bytes = file.metadata()?.len();
        let rotated_path = rotated_path(&path);
        Ok(Self {
            path,
            rotated_path,
            file: Some(file),
            bytes,
            limit,
        })
    }

    /// Serialize one record and append it as a single line.
    pub(crate) fn append<T: Serialize>(&mut self, record: &T) -> io::Result<()> {
        let mut line = serde_json::to_vec(record).map_err(io::Error::other)?;
        line.push(b'\n');
        let line_len = u64::try_from(line.len()).unwrap_or(u64::MAX);
        if self.bytes > 0 && self.bytes.saturating_add(line_len) > self.limit {
            self.rotate()?;
        }
        let Some(file) = self.file.as_mut() else {
            return Err(io::Error::other("trace file is closed"));
        };
        file.write_all(&line)?;
        self.bytes = self.bytes.saturating_add(line_len);
        Ok(())
    }

    /// Move the active trace aside and start a fresh file.
    fn rotate(&mut self) -> io::Result<()> {
        self.file = None;
        match fs::remove_file(&self.rotated_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        fs::rename(&self.path, &self.rotated_path)?;
        let file = open_truncate(&self.path)?;
        self.file = Some(file);
        self.bytes = 0;
        Ok(())
    }
}

/// Open an existing trace for appending without losing earlier records.
fn open_append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// Open a fresh trace generation.
fn open_truncate(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
}

/// Derive the single rotated-generation path.
fn rotated_path(path: &Path) -> PathBuf {
    let Some(name) = path.file_name() else {
        return path.with_extension(ROTATED_SUFFIX);
    };
    let mut rotated = name.to_os_string();
    rotated.push(format!(".{ROTATED_SUFFIX}"));
    path.with_file_name(rotated)
}

#[cfg(test)]
mod tests {
    use super::{TraceEffect, TraceMouseButton, TraceSink, rotated_path};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

    fn temporary_path(name: &str) -> PathBuf {
        let serial = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "enable-touchpad-trace-{}-{}-{name}",
            std::process::id(),
            serial
        ))
    }

    #[test]
    fn trace_records_are_ndjson_and_rotate_once() {
        let path = temporary_path("rotate.ndjson");
        let rotated = rotated_path(&path);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(&rotated);
        let Ok(mut sink) = TraceSink::open_with_limit(path.clone(), 100) else {
            panic!("could not open trace test sink");
        };
        let record = TraceEffect::Keyup {
            code: "KeyQ".to_owned(),
            count: 7,
        };
        for _ in 0..4 {
            if let Err(error) = sink.append(&record) {
                panic!("could not append trace record: {error}");
            }
        }
        drop(sink);
        let Ok(active) = fs::read_to_string(&path) else {
            panic!("could not read active trace");
        };
        let Ok(previous) = fs::read_to_string(&rotated) else {
            panic!("could not read rotated trace");
        };
        for line in active.lines().chain(previous.lines()) {
            let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
                panic!("trace line is not JSON: {line}");
            };
            assert_eq!(value["effect"], "keyup");
            assert_eq!(value["code"], "KeyQ");
        }
        assert!(previous.lines().next().is_some());
        assert!(active.lines().next().is_some());
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(&rotated);
    }

    #[test]
    fn default_trace_sink_accepts_records() {
        let path = temporary_path("default.ndjson");
        let _ = fs::remove_file(&path);
        let Ok(mut sink) = TraceSink::open(path.clone()) else {
            panic!("could not open default trace sink");
        };
        if let Err(error) = sink.append(&TraceEffect::TapCapslock) {
            panic!("could not append trace record: {error}");
        }
        drop(sink);
        let Ok(text) = fs::read_to_string(&path) else {
            panic!("could not read default trace");
        };
        assert_eq!(text, "{\"effect\":\"tap_capslock\"}\n");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn mouse_button_names_are_stable() {
        let Ok(value) = serde_json::to_value(TraceMouseButton::Middle) else {
            panic!("could not serialize mouse button");
        };
        assert_eq!(value, "middle");
    }
}
