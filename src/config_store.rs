//! Backend config persistence.
//!
//! The platform layer owns the data directory; this module decides the file
//! name, loads `config.json`, and writes defaults on first run. There is no
//! settings window in this build, so the file is the configuration surface.

use etp_core::AppConfig;
use etp_platform::{Platform, PlatformError};
use std::path::PathBuf;

/// Name of the JSON settings file inside the platform data directory.
const CONFIG_FILE_NAME: &str = "config.json";

/// Load the config file, creating a default file on first run.
///
/// A missing data directory, an unreadable file or invalid JSON falls back to
/// [`AppConfig::default`] and is logged instead of aborting startup.
pub fn load_or_init(platform: &dyn Platform) -> AppConfig {
    let path = match config_path(platform) {
        Ok(path) => path,
        Err(e) => {
            log::warn!("config path unavailable: {e}; using defaults");
            return AppConfig::default();
        }
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => match AppConfig::from_json(&text) {
            Ok(cfg) => cfg,
            Err(e) => {
                log::warn!(
                    "config {} could not be parsed: {e}; using defaults",
                    path.display()
                );
                AppConfig::default()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let cfg = AppConfig::default();
            match save(platform, &cfg) {
                Ok(()) => log::info!("wrote default config to {}", path.display()),
                Err(e) => log::warn!("could not write default config {}: {e}", path.display()),
            }
            cfg
        }
        Err(e) => {
            log::warn!(
                "config {} could not be read: {e}; using defaults",
                path.display()
            );
            AppConfig::default()
        }
    }
}

/// Persist the config to disk atomically: write a sibling temp file first and
/// rename it over `config.json`. A crash mid-write then cannot leave a
/// half-written config behind.
fn save(platform: &dyn Platform, cfg: &AppConfig) -> Result<(), String> {
    let path = config_path(platform).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = cfg.to_json_pretty()?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    // `fs::rename` replaces the destination on both Unix and Windows.
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

fn config_path(platform: &dyn Platform) -> Result<PathBuf, PlatformError> {
    Ok(platform.app_data_dir()?.join(CONFIG_FILE_NAME))
}
