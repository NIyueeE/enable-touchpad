//! Runtime composition root.
//!
//! [`Backend`] owns the single-instance lock, the loaded configuration, the
//! embedded input engine and the watchdog thread. The tray and settings app
//! talk to this surface; it never exposes kanata or Win32 details.

use crate::config::{AppConfig, Settings};
use crate::engine::{self, Engine};
use crate::error::BackendError;
use crate::touchpad;
use crate::watchdog::{self, Watchdog};
#[cfg(windows)]
use crate::webview_input;
use crate::{config, instance};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Snapshot of the runtime's user-visible state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendStatus {
    /// The tray's master switch (persisted as `feature_enabled`).
    pub feature_enabled: bool,
    /// Whether the precision-touchpad state query is usable.
    pub touchpad_available: bool,
    /// Whether the mouse layer is currently held.
    pub layer_active: bool,
}

/// Mutable state guarded by the backend's operation lock.
struct State {
    config: AppConfig,
    engine: Engine,
    shutting_down: bool,
}

/// The running backend.
///
/// Acquires the process instance lock on [`Backend::start`] and keeps it for
/// the lifetime of the value. Call [`Backend::shutdown`] before process exit
/// to turn the touchpad off and stop the watchdog thread. The embedded input
/// engine's threads live for the process lifetime; its layer mapping is
/// harmless once the backend is shut down and the process exits.
pub struct Backend {
    _instance: instance::InstanceLock,
    state: Mutex<State>,
    watchdog: Arc<Watchdog<touchpad::CurrentTouchpad>>,
    watchdog_thread: Mutex<Option<JoinHandle<()>>>,
    shutdown: AtomicBool,
    #[cfg(windows)]
    webview: webview_input::FallbackHandle,
}

impl Backend {
    /// Load the persisted configuration, start the engine and watchdog, and
    /// return a runtime handle.
    ///
    /// # Errors
    ///
    /// Returns an error when another instance holds the process lock, the
    /// generated kanata configuration cannot be written, or the engine cannot
    /// start.
    pub fn start() -> Result<Self, BackendError> {
        let instance = instance::acquire()?;
        log::info!("single-instance lock acquired");
        let config = config::load_or_init();
        let watchdog = Arc::new(Watchdog::new(touchpad::current(), config.feature_enabled));
        let (layer_tx, layer_rx) = std::sync::mpsc::channel();
        let engine = engine::start_engine(&config, layer_tx)?;
        watchdog.enforce_now();
        let watchdog_thread = watchdog::spawn(Arc::clone(&watchdog), layer_rx);
        #[cfg(windows)]
        let webview = webview_input::spawn_windows(
            webview_input::FallbackConfig::from_config(&config),
            engine.webview_layer_flag(),
            engine.webview_release_flag(),
            engine.webview_handoff_flag(),
            engine.effective_layer_flag(),
        );
        log::info!(
            "backend started (feature_enabled={})",
            config.feature_enabled
        );
        Ok(Self {
            _instance: instance,
            state: Mutex::new(State {
                config,
                engine,
                shutting_down: false,
            }),
            watchdog,
            watchdog_thread: Mutex::new(Some(watchdog_thread)),
            shutdown: AtomicBool::new(false),
            #[cfg(windows)]
            webview,
        })
    }

    /// Current runtime state.
    #[must_use]
    pub fn status(&self) -> BackendStatus {
        let state = self.state();
        self.status_for(&state.config)
    }

    /// The current behaviour settings, without the tray's enable switch.
    #[must_use]
    pub fn settings(&self) -> Settings {
        self.state().config.settings()
    }

    /// Forward a key event captured by the focused settings `WebView2` while
    /// Chromium is suppressing the global low-level keyboard hooks.
    #[cfg(windows)]
    pub fn webview_key(&self, code: String, down: bool, repeat: bool) {
        self.webview.key(code, down, repeat);
    }

    /// End the focused settings `WebView2` fallback after the window loses
    /// focus so no layer or mouse button can remain held.
    #[cfg(windows)]
    pub fn webview_focus_lost(&self) {
        self.webview.focus_lost();
    }

    /// Set the persisted master switch and apply it without restarting.
    ///
    /// # Errors
    ///
    /// Returns an error when the backend is shutting down, the engine cannot
    /// reload, or the configuration cannot be saved. A failure leaves the
    /// previously applied state in effect.
    pub fn set_feature_enabled(&self, enabled: bool) -> Result<BackendStatus, BackendError> {
        let mut state = self.state();
        if state.shutting_down {
            return Err(BackendError::new("backend is shutting down"));
        }
        if state.config.feature_enabled == enabled {
            return Ok(self.status_for(&state.config));
        }

        let previous = state.config.clone();
        let mut next = previous.clone();
        next.feature_enabled = enabled;

        if enabled {
            // Register the master switch before the layer can come back so
            // no early layer event is dropped. A failed apply reverses it.
            self.watchdog.set_managed(true);
        }
        if let Err(error) = state.engine.apply_config(&next) {
            if enabled {
                self.watchdog.set_managed(false);
            }
            return Err(error);
        }
        if let Err(error) = config::save(&next) {
            Self::rollback_engine(&mut state, &previous);
            if enabled {
                self.watchdog.set_managed(false);
            }
            return Err(error);
        }
        if !enabled {
            self.watchdog.set_managed(false);
        }
        state.config = next;
        #[cfg(windows)]
        self.sync_webview_config(&state.config);
        Ok(self.status_for(&state.config))
    }

    /// Validate, persist and hot-apply the settings edited in the window.
    ///
    /// The persisted enable switch is never modified here. While the feature
    /// is disabled the engine is already on its minimal pass-through config;
    /// the new values take effect when the feature is enabled. A language-only
    /// change saves without reloading the engine.
    ///
    /// # Errors
    ///
    /// Returns an error when the values are invalid, the backend is shutting
    /// down, the engine cannot reload, or the configuration cannot be saved.
    pub fn apply_settings(&self, settings: Settings) -> Result<BackendStatus, BackendError> {
        settings.validate()?;
        let mut state = self.state();
        if state.shutting_down {
            return Err(BackendError::new("backend is shutting down"));
        }
        let previous = state.config.clone();
        let next = previous.clone().with_settings(settings);
        let engine_changed = previous.hold_delay_ms != next.hold_delay_ms
            || previous.left_click_key != next.left_click_key
            || previous.middle_click_key != next.middle_click_key
            || previous.right_click_key != next.right_click_key;

        if next.feature_enabled && engine_changed {
            state.engine.apply_config(&next)?;
        }
        if let Err(error) = config::save(&next) {
            if next.feature_enabled && engine_changed {
                Self::rollback_engine(&mut state, &previous);
            }
            return Err(error);
        }
        state.config = next;
        #[cfg(windows)]
        self.sync_webview_config(&state.config);
        Ok(self.status_for(&state.config))
    }

    /// Release touchpad control and stop the watchdog thread.
    ///
    /// The embedded engine's hook threads remain until the process exits,
    /// but they no longer map keys or control the touchpad once the caller
    /// exits the process. This method is idempotent and is also called by
    /// [`Drop`].
    pub fn shutdown(&self) {
        if self.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        #[cfg(windows)]
        self.shutdown_webview();
        let handle = {
            let mut state = self.state();
            if state.shutting_down {
                self.watchdog_thread
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
            } else {
                state.shutting_down = true;
                self.watchdog.set_managed(false);
                self.watchdog.stop();
                self.watchdog_thread
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
            }
        };
        if let Some(handle) = handle
            && let Err(error) = handle.join()
        {
            log::warn!("watchdog thread panicked while shutting down: {error:?}");
        }
    }

    /// Best-effort engine rollback after a failed config save.
    fn rollback_engine(state: &mut State, previous: &AppConfig) {
        if let Err(error) = state.engine.apply_config(previous) {
            log::error!("could not roll the input engine back after a save failure: {error}");
        }
    }

    fn status_for(&self, config: &AppConfig) -> BackendStatus {
        BackendStatus {
            feature_enabled: config.feature_enabled,
            touchpad_available: self.watchdog.touchpad_available(),
            layer_active: self.watchdog.layer_active(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        // Backend methods do not panic while holding this lock; a poisoned
        // guard still describes consistent config and engine state.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Keep the `WebView2` fallback snapshot aligned with the saved config.
    #[cfg(windows)]
    fn sync_webview_config(&self, config: &AppConfig) {
        self.webview
            .set_config(webview_input::FallbackConfig::from_config(config));
    }

    /// Stop the `WebView2` fallback worker during shutdown.
    #[cfg(windows)]
    fn shutdown_webview(&self) {
        self.webview.shutdown();
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        self.shutdown();
    }
}
