//! User configuration model and persistence.
//!
//! The tray and settings UI write through the runtime API in
//! [`crate::Backend`]; this module owns the persisted shape, defaults and
//! validation. Missing fields take their defaults, so older config files stay
//! loadable. The old `capslock_key` field remains ignored.

use crate::error::BackendError;
use crate::keys;
use crate::paths;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Default delay before holding `CapsLock` activates the touchpad layer.
pub const DEFAULT_HOLD_DELAY_MS: u16 = 200;
/// Smallest accepted hold delay.
pub const MIN_HOLD_DELAY_MS: u16 = 50;
/// Largest accepted hold delay.
pub const MAX_HOLD_DELAY_MS: u16 = 1000;
/// Default key for the left mouse button.
pub const DEFAULT_LEFT_CLICK_KEY: &str = "KeyQ";
/// Default key for the middle mouse button.
pub const DEFAULT_MIDDLE_CLICK_KEY: &str = "KeyW";
/// Default key for the right mouse button.
pub const DEFAULT_RIGHT_CLICK_KEY: &str = "KeyE";

/// UI language preference. The default follows the Windows display language.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LanguagePreference {
    /// Use the operating system's display language.
    #[default]
    Auto,
    /// Use Simplified Chinese.
    Zh,
    /// Use English.
    En,
}

/// Contents of `%APPDATA%\enable-touchpad\config.json` on Windows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AppConfig {
    /// Whether the tap/hold layer and touchpad control are active.
    ///
    /// The tray menu owns this switch. When disabled, `CapsLock` behaves
    /// normally and the watchdog leaves the touchpad to Windows.
    pub feature_enabled: bool,
    /// Time in milliseconds `CapsLock` must be held to enter the layer.
    ///
    /// Releasing before this delay performs a normal `CapsLock` tap.
    pub hold_delay_ms: u16,
    /// Layer key that performs the left mouse click.
    pub left_click_key: String,
    /// Layer key that performs the middle mouse click.
    pub middle_click_key: String,
    /// Layer key that performs the right mouse click.
    pub right_click_key: String,
    /// UI language preference for the tray and settings window.
    pub language: LanguagePreference,
}

/// The behaviour and UI preference settings edited by the settings window.
///
/// Deliberately excludes [`AppConfig::feature_enabled`]: that switch belongs
/// to the tray, and merging a settings save must never overwrite it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Settings {
    /// Time in milliseconds `CapsLock` must be held to enter the layer.
    pub hold_delay_ms: u16,
    /// Layer key that performs the left mouse click.
    pub left_click_key: String,
    /// Layer key that performs the middle mouse click.
    pub middle_click_key: String,
    /// Layer key that performs the right mouse click.
    pub right_click_key: String,
    /// UI language preference for the tray and settings window.
    pub language: LanguagePreference,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            feature_enabled: true,
            hold_delay_ms: DEFAULT_HOLD_DELAY_MS,
            left_click_key: DEFAULT_LEFT_CLICK_KEY.to_string(),
            middle_click_key: DEFAULT_MIDDLE_CLICK_KEY.to_string(),
            right_click_key: DEFAULT_RIGHT_CLICK_KEY.to_string(),
            language: LanguagePreference::Auto,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hold_delay_ms: DEFAULT_HOLD_DELAY_MS,
            left_click_key: DEFAULT_LEFT_CLICK_KEY.to_string(),
            middle_click_key: DEFAULT_MIDDLE_CLICK_KEY.to_string(),
            right_click_key: DEFAULT_RIGHT_CLICK_KEY.to_string(),
            language: LanguagePreference::Auto,
        }
    }
}

impl AppConfig {
    /// Return the behaviour settings without the tray's enable switch.
    #[must_use]
    pub fn settings(&self) -> Settings {
        Settings {
            hold_delay_ms: self.hold_delay_ms,
            left_click_key: self.left_click_key.clone(),
            middle_click_key: self.middle_click_key.clone(),
            right_click_key: self.right_click_key.clone(),
            language: self.language,
        }
    }

    /// Replace the behaviour settings while keeping the current enable switch.
    #[must_use]
    pub fn with_settings(mut self, settings: Settings) -> Self {
        self.hold_delay_ms = settings.hold_delay_ms;
        self.left_click_key = settings.left_click_key;
        self.middle_click_key = settings.middle_click_key;
        self.right_click_key = settings.right_click_key;
        self.language = settings.language;
        self
    }

    /// Parse a config file that was previously written by
    /// [`AppConfig::to_json_pretty`].
    ///
    /// Legacy short key names are normalised to their canonical W3C codes so
    /// the settings window and later saves use one spelling everywhere.
    ///
    /// # Errors
    ///
    /// Returns an error when `text` is not valid JSON or does not match the
    /// [`AppConfig`] shape.
    pub fn from_json(text: &str) -> Result<Self, BackendError> {
        let mut config: Self =
            serde_json::from_str(text).map_err(|error| BackendError::new(error.to_string()))?;
        config.canonicalize_keys();
        Ok(config)
    }

    /// Serialize the config to pretty-printed JSON for storage.
    ///
    /// # Errors
    ///
    /// Returns an error if serialisation fails.
    pub fn to_json_pretty(&self) -> Result<String, BackendError> {
        serde_json::to_string_pretty(self).map_err(|error| BackendError::new(error.to_string()))
    }

    /// Validate the values that shape the kanata config.
    ///
    /// # Errors
    ///
    /// Returns an error when the hold delay is out of range, a key is not
    /// bindable, or two mouse actions resolve to the same virtual key.
    pub fn validate(&self) -> Result<(), BackendError> {
        self.settings().validate()
    }

    /// Replace accepted legacy key aliases with their canonical W3C codes.
    fn canonicalize_keys(&mut self) {
        for key in [
            &mut self.left_click_key,
            &mut self.middle_click_key,
            &mut self.right_click_key,
        ] {
            if let Some(code) = keys::canonical_code(key) {
                *key = code.to_owned();
            }
        }
    }
}

impl Settings {
    /// Validate the values that shape the kanata config.
    ///
    /// # Errors
    ///
    /// Returns an error when the hold delay is out of range, a key is not
    /// bindable, or two mouse actions resolve to the same virtual key.
    pub fn validate(&self) -> Result<(), BackendError> {
        if !(MIN_HOLD_DELAY_MS..=MAX_HOLD_DELAY_MS).contains(&self.hold_delay_ms) {
            return Err(BackendError::new(format!(
                "hold_delay_ms must be between {MIN_HOLD_DELAY_MS} and {MAX_HOLD_DELAY_MS}, got {}",
                self.hold_delay_ms
            )));
        }
        let left = key_vk("left_click_key", &self.left_click_key)?;
        let middle = key_vk("middle_click_key", &self.middle_click_key)?;
        let right = key_vk("right_click_key", &self.right_click_key)?;
        if left == middle || left == right || middle == right {
            return Err(BackendError::new(
                "left_click_key, middle_click_key and right_click_key must be distinct keys",
            ));
        }
        Ok(())
    }
}

/// Window virtual-key code for a configured field.
fn key_vk(field: &str, value: &str) -> Result<u16, BackendError> {
    keys::code_to_vk(value).ok_or_else(|| {
        BackendError::new(format!(
            "{field} is not a bindable key: {value:?} (expected a W3C code such as KeyQ)"
        ))
    })
}

/// Absolute path of `config.json`.
///
/// # Errors
///
/// Returns an error when the user data directory cannot be determined or
/// created.
pub fn config_path() -> Result<PathBuf, BackendError> {
    Ok(paths::data_dir()?.join("config.json"))
}

/// Load the config file, creating a default file on first run.
///
/// Invalid files are logged and replaced in memory by the defaults; the file
/// itself is left alone so the user can fix it.
#[must_use]
pub fn load_or_init() -> AppConfig {
    let path = match config_path() {
        Ok(path) => path,
        Err(error) => {
            log::warn!("config path unavailable: {error}; using defaults");
            return AppConfig::default();
        }
    };
    load_or_init_at(&path)
}

/// Load `path`, creating a default file there when it does not exist.
fn load_or_init_at(path: &Path) -> AppConfig {
    match std::fs::read_to_string(path) {
        Ok(text) => match AppConfig::from_json(&text) {
            Ok(config) => match config.validate() {
                Ok(()) => {
                    log::info!("loaded config {}", path.display());
                    config
                }
                Err(error) => {
                    log::warn!(
                        "config {} is invalid: {error}; using defaults",
                        path.display()
                    );
                    AppConfig::default()
                }
            },
            Err(error) => {
                log::warn!(
                    "config {} could not be parsed: {error}; using defaults",
                    path.display()
                );
                AppConfig::default()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let config = AppConfig::default();
            match save_to_path(&config, path) {
                Ok(()) => log::info!("wrote default config to {}", path.display()),
                Err(error) => {
                    log::warn!("could not write default config {}: {error}", path.display());
                }
            }
            config
        }
        Err(error) => {
            log::warn!(
                "config {} could not be read: {error}; using defaults",
                path.display()
            );
            AppConfig::default()
        }
    }
}

/// Persist the config to disk atomically: write a sibling temp file first and
/// rename it over `config.json`.
///
/// # Errors
///
/// Returns an error when the config is invalid, the data directory cannot be
/// resolved, or the file cannot be written.
pub fn save(config: &AppConfig) -> Result<(), BackendError> {
    let path = config_path()?;
    save_to_path(config, &path)
}

/// Persist `config` atomically at an explicit path.
fn save_to_path(config: &AppConfig, path: &Path) -> Result<(), BackendError> {
    config.validate()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = config.to_json_pretty()?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, json)?;
    // `fs::rename` replaces the destination on both Unix and Windows.
    std::fs::rename(&temp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        AppConfig, DEFAULT_HOLD_DELAY_MS, LanguagePreference, MAX_HOLD_DELAY_MS, MIN_HOLD_DELAY_MS,
        Settings, load_or_init_at,
    };

    #[test]
    fn default_values_round_trip_through_json() {
        let config = AppConfig::default();
        let Ok(json) = config.to_json_pretty() else {
            panic!("failed to serialize default config");
        };
        let Ok(parsed) = AppConfig::from_json(&json) else {
            panic!("failed to parse serialized default config");
        };
        assert_eq!(parsed, config);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn legacy_fields_load_and_feature_state_is_honoured() {
        let json = r#"{
            "feature_enabled": false,
            "left_click_key": "q",
            "middle_click_key": "w",
            "right_click_key": "e",
            "capslock_key": "lalt"
        }"#;
        let Ok(config) = AppConfig::from_json(json) else {
            panic!("failed to parse legacy config");
        };
        assert!(!config.feature_enabled);
        assert_eq!(config.hold_delay_ms, DEFAULT_HOLD_DELAY_MS);
        assert_eq!(config.left_click_key, "KeyQ");
        assert_eq!(config.middle_click_key, "KeyW");
        assert_eq!(config.right_click_key, "KeyE");
        assert_eq!(config.language, LanguagePreference::Auto);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn language_preference_round_trips_and_defaults_to_auto() {
        let Ok(auto) = AppConfig::from_json("{}") else {
            panic!("failed to parse empty config");
        };
        assert_eq!(auto.language, LanguagePreference::Auto);

        let config = AppConfig {
            language: LanguagePreference::En,
            ..AppConfig::default()
        };
        let Ok(json) = config.to_json_pretty() else {
            panic!("failed to serialize config");
        };
        assert!(json.contains("\"language\": \"en\""), "{json}");
        let Ok(parsed) = AppConfig::from_json(&json) else {
            panic!("failed to parse serialized config");
        };
        assert_eq!(parsed.language, LanguagePreference::En);

        let Ok(zh) = AppConfig::from_json(r#"{"language":"zh"}"#) else {
            panic!("failed to parse explicit Chinese preference");
        };
        assert_eq!(zh.language, LanguagePreference::Zh);
        assert!(AppConfig::from_json(r#"{"language":"fr"}"#).is_err());
    }

    #[test]
    fn missing_config_file_is_created_with_defaults() {
        let dir = std::env::temp_dir().join(format!(
            "enable-touchpad-config-test-{}",
            std::process::id()
        ));
        let path = dir.join("config.json");
        let _ = std::fs::remove_dir_all(&dir);

        let config = load_or_init_at(&path);
        assert_eq!(config, AppConfig::default());

        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => panic!("default config was not created: {error}"),
        };
        let parsed = match AppConfig::from_json(&text) {
            Ok(config) => config,
            Err(error) => panic!("created config could not be parsed: {error}"),
        };
        assert_eq!(parsed, config);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_enable_switch_defaults_to_enabled() {
        let Ok(config) = AppConfig::from_json("{}") else {
            panic!("failed to parse empty config");
        };
        assert!(config.feature_enabled);
    }

    #[test]
    fn settings_round_trip_preserves_the_enable_switch() {
        let config = AppConfig {
            feature_enabled: false,
            hold_delay_ms: 320,
            left_click_key: "KeyA".to_string(),
            middle_click_key: "KeyS".to_string(),
            right_click_key: "KeyD".to_string(),
            language: LanguagePreference::Zh,
        };
        let settings = config.settings();
        assert_eq!(config.clone().with_settings(settings), config);
        assert_eq!(AppConfig::default().settings(), Settings::default());
    }

    #[test]
    fn hold_delay_must_be_in_range() {
        let config = AppConfig {
            hold_delay_ms: MIN_HOLD_DELAY_MS - 1,
            ..AppConfig::default()
        };
        assert!(config.validate().is_err());
        let config = AppConfig {
            hold_delay_ms: MAX_HOLD_DELAY_MS + 1,
            ..AppConfig::default()
        };
        assert!(config.validate().is_err());
        let config = AppConfig {
            hold_delay_ms: DEFAULT_HOLD_DELAY_MS,
            ..AppConfig::default()
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn duplicate_keys_are_rejected() {
        let config = AppConfig {
            middle_click_key: "KeyQ".to_string(),
            ..AppConfig::default()
        };
        assert!(config.validate().is_err());
        let config = AppConfig {
            left_click_key: "q".to_string(),
            middle_click_key: "KeyQ".to_string(),
            ..AppConfig::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn unsupported_keys_are_rejected() {
        let config = AppConfig {
            right_click_key: "CapsLock".to_string(),
            ..AppConfig::default()
        };
        assert!(config.validate().is_err());
        let config = AppConfig {
            right_click_key: "Escape".to_string(),
            ..AppConfig::default()
        };
        assert!(config.validate().is_err());
    }

    #[test]
    fn settings_validation_uses_the_same_rules() {
        let settings = Settings {
            hold_delay_ms: MIN_HOLD_DELAY_MS - 1,
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
        let settings = Settings {
            middle_click_key: "KeyQ".to_string(),
            ..Settings::default()
        };
        assert!(settings.validate().is_err());
    }
}
