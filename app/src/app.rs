//! Tauri shell: tray menu, settings window and the bridge to the backend.
//!
//! The backend owns all policy. This module only renders its state, forwards
//! user actions, and turns failures into a visible error instead of leaving
//! a tray icon that looks healthy while everything is broken.

use enable_touchpad_backend::config::{
    LanguagePreference, MAX_HOLD_DELAY_MS, MIN_HOLD_DELAY_MS, Settings,
};
use enable_touchpad_backend::keys::SUPPORTED_CODES;
use enable_touchpad_backend::{Backend, BackendStatus};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{App, AppHandle, Emitter, Manager, State, Window, WindowEvent};

/// Tray icon id.
const TRAY_ID: &str = "enable-touchpad";
/// Settings window label from `tauri.conf.json`.
const SETTINGS_WINDOW: &str = "settings";
/// Event used to push feature state into an open settings window.
const EVENT_BACKEND_STATUS: &str = "backend-status";
/// Tray menu ids.
const MENU_ENABLE: &str = "enable";
const MENU_SETTINGS: &str = "settings";
const MENU_QUIT: &str = "quit";
/// Enabled and idle tray bitmap.
const TRAY_ICON_ON_PNG: &[u8] = include_bytes!("../../assets/icon_32.png");
/// Disabled (paused) tray bitmap.
const TRAY_ICON_OFF_PNG: &[u8] = include_bytes!("../../assets/icon_off_32.png");
/// Held mouse-layer tray bitmap.
const TRAY_ICON_LAYER_PNG: &[u8] = include_bytes!("../../assets/icon_layer_32.png");
/// How often the tray polls for layer or watchdog changes.
const STATUS_POLL_INTERVAL: Duration = Duration::from_millis(100);
/// Maximum log tail included in a copied diagnostics report.
const DIAGNOSTIC_LOG_TAIL_BYTES: u64 = 64 * 1024;
/// Resolved interface language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum UiLanguage {
    /// Simplified Chinese interface text.
    Zh,
    /// English interface text.
    En,
}

impl UiLanguage {
    /// Resolve a preference against the Windows display language.
    fn resolve(preference: LanguagePreference, system: Self) -> Self {
        match preference {
            LanguagePreference::Auto => system,
            LanguagePreference::Zh => Self::Zh,
            LanguagePreference::En => Self::En,
        }
    }

    /// Map the preferred system locale to Chinese or the English fallback.
    fn from_locale(locale: Option<&str>) -> Self {
        let primary = locale
            .and_then(|locale| locale.split(['-', '_']).next())
            .unwrap_or_default();
        if primary.eq_ignore_ascii_case("zh") {
            Self::Zh
        } else {
            Self::En
        }
    }
}

/// Native tray labels and tooltip fragments.
struct NativeText {
    enable: &'static str,
    settings: &'static str,
    quit: &'static str,
    backend_unavailable: &'static str,
    paused: &'static str,
    touchpad_unavailable: &'static str,
    layer_active: &'static str,
    active: &'static str,
    enable_switch_error: &'static str,
}

/// English tray text.
const NATIVE_EN: NativeText = NativeText {
    enable: "Enable",
    settings: "Settings…",
    quit: "Quit",
    backend_unavailable: "backend unavailable",
    paused: "paused",
    touchpad_unavailable: "touchpad unavailable",
    layer_active: "mouse layer active",
    active: "active",
    enable_switch_error: "Could not change the enable switch",
};

/// Simplified Chinese tray text.
const NATIVE_ZH: NativeText = NativeText {
    enable: "启用",
    settings: "设置…",
    quit: "退出",
    backend_unavailable: "后端不可用",
    paused: "已暂停",
    touchpad_unavailable: "触摸板不可用",
    layer_active: "鼠标层已激活",
    active: "已启用",
    enable_switch_error: "无法切换启用开关",
};

fn native_text(language: UiLanguage) -> &'static NativeText {
    match language {
        UiLanguage::Zh => &NATIVE_ZH,
        UiLanguage::En => &NATIVE_EN,
    }
}

/// Running Tauri application.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    tauri::Builder::default()
        // The plugin must be registered before app setup: a second launch is
        // detected before it can create a duplicate tray or backend.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_settings(app);
        }))
        .invoke_handler(tauri::generate_handler![
            editor_state,
            save_settings,
            clear_backend_error,
            copy_diagnostics,
            webview_key,
            quit_app
        ])
        .on_window_event(on_window_event)
        .setup(setup)
        .run(tauri::generate_context!())
        .map_err(|error| Box::new(error) as Box<dyn std::error::Error>)
}

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let system_language = UiLanguage::from_locale(sys_locale::get_locale().as_deref());
    log::info!("app setup: system_language={system_language:?}");
    let log_path =
        enable_touchpad_backend::logging::log_path().map(|path| path.display().to_string());
    let (backend, startup_error) = match Backend::start() {
        Ok(backend) => (Some(Arc::new(backend)), None),
        Err(error) => {
            log::error!("backend failed to start: {error}");
            (None, Some(error.to_string()))
        }
    };

    app.manage(AppState {
        backend,
        startup_error,
        last_error: Mutex::new(None),
        tray: Mutex::new(None),
        log_path,
        system_language,
        exiting: AtomicBool::new(false),
        toggling: AtomicBool::new(false),
        published: Mutex::new(None),
    });

    setup_tray(app)?;
    show_settings(app.handle());
    spawn_status_monitor(app.handle().clone());
    Ok(())
}

fn setup_tray(app: &App) -> tauri::Result<()> {
    let icons = load_icons()?;
    let state = app.state::<AppState>();
    let signal = state.current_signal();
    let backend_available = state.backend.is_some();
    let language = state.current_language();
    let text = native_text(language);

    let enable = CheckMenuItem::with_id(
        app,
        MENU_ENABLE,
        text.enable,
        backend_available,
        signal.feature_enabled,
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, MENU_SETTINGS, text.settings, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, MENU_QUIT, text.quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&enable, &settings, &separator, &quit])?;

    let initial_icon = icons.for_signal(&signal);
    let tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(initial_icon)
        .menu(&menu)
        .tooltip(tooltip(&signal, backend_available, language))
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| handle_menu_event(app, &event))
        .on_tray_icon_event(|tray, event| handle_tray_icon_event(tray, &event))
        .build(app)?;

    let handles = TrayHandles {
        tray,
        enable,
        settings,
        quit,
        icons,
    };
    *lock(&state.tray) = Some(handles.clone());

    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW) {
        let _ = window.set_icon(handles.icons.on.clone());
    }
    Ok(())
}

fn handle_menu_event(app: &AppHandle, event: &MenuEvent) {
    match event.id().as_ref() {
        MENU_ENABLE => toggle_feature(app),
        MENU_SETTINGS => show_settings(app),
        MENU_QUIT => begin_quit(app),
        _ => {}
    }
}

fn handle_tray_icon_event(tray: &TrayIcon, event: &TrayIconEvent) {
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    {
        show_settings(tray.app_handle());
    }
}

fn toggle_feature(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(backend) = state.backend.clone() else {
        return;
    };
    if state.toggling.swap(true, Ordering::AcqRel) {
        return;
    }
    let target = !backend.status().feature_enabled;
    let handles = state.tray_handles();

    if let Some(handles) = &handles
        && let Err(error) = handles.enable.set_enabled(false)
    {
        log::warn!("could not disable the tray Enable item while applying: {error}");
    }

    let app_handle = app.clone();
    let spawn = std::thread::Builder::new()
        .name("etp-toggle".to_string())
        .spawn(move || {
            let state = app_handle.state::<AppState>();
            let result = backend.set_feature_enabled(target);
            let failed = result.is_err();
            match result {
                Ok(_) => {
                    state.set_last_error(None);
                    log::info!("feature_enabled set to {target}");
                }
                Err(error) => {
                    let message = format!(
                        "{}: {error}",
                        native_text(state.current_language()).enable_switch_error
                    );
                    log::error!("{message}");
                    state.set_last_error(Some(message));
                }
            }
            state.toggling.store(false, Ordering::Release);
            publish_state(&app_handle, &state, true);
            if failed {
                show_settings(&app_handle);
            }
        });

    if let Err(error) = spawn {
        log::error!("could not start the tray toggle worker: {error}");
        state.toggling.store(false, Ordering::Release);
        publish_state(app, &state, true);
    }
}

fn begin_quit(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.exiting.swap(true, Ordering::AcqRel) {
        return;
    }

    let app_handle = app.clone();
    let spawn = std::thread::Builder::new()
        .name("etp-quit".to_string())
        .spawn(move || {
            let state = app_handle.state::<AppState>();
            if let Some(backend) = &state.backend {
                backend.shutdown();
            }
            log::info!("exit requested from the tray");
            app_handle.exit(0);
        });

    if let Err(error) = spawn {
        log::error!("could not start the shutdown worker: {error}");
        state.exiting.store(false, Ordering::Release);
        if let Some(backend) = &state.backend {
            backend.shutdown();
        }
        app.exit(0);
    }
}

fn on_window_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            let state = window.app_handle().state::<AppState>();
            if state.exiting.load(Ordering::Acquire) {
                return;
            }
            api.prevent_close();
            if let Err(error) = window.hide() {
                log::warn!("could not hide the settings window: {error}");
            }
        }
        WindowEvent::Focused(focused) => {
            log::info!("settings window focused={focused}");
            if !*focused {
                let state = window.app_handle().state::<AppState>();
                if let Some(backend) = &state.backend {
                    backend.webview_focus_lost();
                }
            }
        }
        _ => {}
    }
}

fn show_settings(app: &AppHandle) {
    let Some(window) = app.get_webview_window(SETTINGS_WINDOW) else {
        log::warn!("settings window is missing");
        return;
    };
    if let Err(error) = window.unminimize() {
        log::warn!("could not restore the settings window: {error}");
    }
    if let Err(error) = window.show() {
        log::warn!("could not show the settings window: {error}");
    }
    if let Err(error) = window.set_focus() {
        log::warn!("could not focus the settings window: {error}");
    }
}

fn update_tray(state: &AppState, signal: &BackendSignal, backend_available: bool) {
    let Some(handles) = state.tray_handles() else {
        return;
    };
    let language = state.current_language();
    let text = native_text(language);

    if let Err(error) = handles.enable.set_checked(signal.feature_enabled) {
        log::warn!("could not update the Enable menu item: {error}");
    }
    if let Err(error) = handles.enable.set_text(text.enable) {
        log::warn!("could not update the Enable label: {error}");
    }
    if let Err(error) = handles.settings.set_text(text.settings) {
        log::warn!("could not update the Settings label: {error}");
    }
    if let Err(error) = handles.quit.set_text(text.quit) {
        log::warn!("could not update the Quit label: {error}");
    }
    let enable_available = backend_available && !state.toggling.load(Ordering::Acquire);
    if let Err(error) = handles.enable.set_enabled(enable_available) {
        log::warn!("could not update the Enable menu item availability: {error}");
    }
    let icon = handles.icons.for_signal(signal);
    if let Err(error) = handles.tray.set_icon(Some(icon)) {
        log::warn!("could not update the tray icon: {error}");
    }
    if let Err(error) = handles
        .tray
        .set_tooltip(Some(tooltip(signal, backend_available, language)))
    {
        log::warn!("could not update the tray tooltip: {error}");
    }
}

fn tooltip(signal: &BackendSignal, backend_available: bool, language: UiLanguage) -> String {
    let text = native_text(language);
    let detail = if !backend_available {
        text.backend_unavailable
    } else if !signal.feature_enabled {
        text.paused
    } else if !signal.touchpad_available {
        text.touchpad_unavailable
    } else if signal.layer_active {
        text.layer_active
    } else {
        text.active
    };
    format!("enable-touchpad — {detail}")
}

fn load_icons() -> tauri::Result<TrayIcons> {
    Ok(TrayIcons {
        on: Image::from_bytes(TRAY_ICON_ON_PNG)?,
        off: Image::from_bytes(TRAY_ICON_OFF_PNG)?,
        layer: Image::from_bytes(TRAY_ICON_LAYER_PNG)?,
    })
}

fn publish_state(app: &AppHandle, state: &AppState, force: bool) {
    // Serialise the status snapshot, tray update and emit so a poller cannot
    // overwrite a newer worker update with a stale one. The published guard is
    // intentionally held across `update_tray` for that reason.
    let mut published = lock(&state.published);
    let signal = state.current_signal();
    if !force && published.as_ref() == Some(&signal) {
        return;
    }
    *published = Some(signal.clone());

    update_tray(state, &signal, state.backend.is_some());
    if let Err(error) = app.emit(EVENT_BACKEND_STATUS, signal) {
        log::warn!("could not emit backend status: {error}");
    }
}

fn spawn_status_monitor(app: AppHandle) {
    let spawn = std::thread::Builder::new()
        .name("etp-status".to_string())
        .spawn(move || {
            loop {
                {
                    let state = app.state::<AppState>();
                    if state.exiting.load(Ordering::Acquire) {
                        break;
                    }
                    publish_state(&app, &state, false);
                }
                std::thread::sleep(STATUS_POLL_INTERVAL);
            }
        });
    if let Err(error) = spawn {
        log::error!("could not start the backend status monitor: {error}");
    }
}

#[tauri::command]
async fn editor_state(app: AppHandle) -> Result<EditorStateDto, String> {
    app.state::<AppState>().editor_state()
}

#[tauri::command]
async fn save_settings(app: AppHandle, settings: SettingsDto) -> Result<EditorStateDto, String> {
    let state = app.state::<AppState>();
    let backend = state
        .backend
        .as_deref()
        .ok_or_else(|| state.backend_error())?;
    backend
        .apply_settings(settings.into_settings())
        .map_err(|error| error.to_string())?;
    state.set_last_error(None);
    publish_state(&app, &state, true);
    state.editor_state()
}

#[tauri::command]
async fn clear_backend_error(app: AppHandle) {
    let state = app.state::<AppState>();
    state.set_last_error(None);
    publish_state(&app, &state, true);
}

#[tauri::command]
async fn copy_diagnostics(app: AppHandle) -> Result<(), String> {
    let report = app.state::<AppState>().diagnostics_report();
    let mut clipboard =
        arboard::Clipboard::new().map_err(|error| format!("clipboard unavailable: {error}"))?;
    clipboard
        .set_text(report)
        .map_err(|error| format!("could not copy diagnostics: {error}"))
}

#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects command State parameters by value"
)]
fn webview_key(state: State<'_, AppState>, key: WebviewKeyDto) {
    if let Some(backend) = &state.backend {
        backend.webview_key(key.code, key.down, key.repeat);
    }
}

#[tauri::command]
async fn quit_app(app: AppHandle) {
    begin_quit(&app);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[derive(Clone)]
struct TrayIcons {
    on: Image<'static>,
    off: Image<'static>,
    layer: Image<'static>,
}

impl TrayIcons {
    fn for_signal(&self, signal: &BackendSignal) -> Image<'static> {
        if !signal.feature_enabled {
            self.off.clone()
        } else if signal.layer_active {
            self.layer.clone()
        } else {
            self.on.clone()
        }
    }
}

#[derive(Clone)]
struct TrayHandles {
    tray: TrayIcon,
    enable: CheckMenuItem<tauri::Wry>,
    settings: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
    icons: TrayIcons,
}

struct AppState {
    backend: Option<Arc<Backend>>,
    startup_error: Option<String>,
    last_error: Mutex<Option<String>>,
    tray: Mutex<Option<TrayHandles>>,
    log_path: Option<String>,
    system_language: UiLanguage,
    exiting: AtomicBool,
    toggling: AtomicBool,
    published: Mutex<Option<BackendSignal>>,
}

impl AppState {
    fn current_language(&self) -> UiLanguage {
        let preference = self
            .backend
            .as_ref()
            .map_or(LanguagePreference::Auto, |backend| {
                backend.settings().language
            });
        UiLanguage::resolve(preference, self.system_language)
    }

    fn tray_handles(&self) -> Option<TrayHandles> {
        lock(&self.tray).clone()
    }

    fn set_last_error(&self, error: Option<String>) {
        *lock(&self.last_error) = error;
    }

    fn last_error(&self) -> Option<String> {
        lock(&self.last_error).clone()
    }

    fn current_signal(&self) -> BackendSignal {
        let Some(backend) = &self.backend else {
            return BackendSignal {
                feature_enabled: false,
                touchpad_available: false,
                layer_active: false,
                error: self.startup_error.clone(),
            };
        };
        BackendSignal::from_status(backend.status(), self.last_error())
    }

    fn editor_state(&self) -> Result<EditorStateDto, String> {
        let Some(backend) = &self.backend else {
            return Err(self.backend_error());
        };
        Ok(EditorStateDto {
            settings: SettingsDto::from_settings(backend.settings()),
            limits: LimitsDto {
                min_hold_delay_ms: MIN_HOLD_DELAY_MS,
                max_hold_delay_ms: MAX_HOLD_DELAY_MS,
            },
            supported_keys: SUPPORTED_CODES
                .iter()
                .map(|code| (*code).to_owned())
                .collect(),
            status: StatusDto::from_status(backend.status()),
            error: self.last_error(),
            log_path: self.log_path.clone(),
            system_language: self.system_language,
        })
    }

    fn diagnostics_report(&self) -> String {
        let signal = self.current_signal();
        let mut report = String::new();
        report.push_str("enable-touchpad diagnostics\n");
        let _ = writeln!(report, "version: {}", env!("CARGO_PKG_VERSION"));
        let _ = writeln!(
            report,
            "profile: {}",
            if cfg!(debug_assertions) {
                "debug"
            } else {
                "release"
            }
        );
        let _ = writeln!(
            report,
            "system_language: {}",
            language_tag(self.system_language)
        );
        let _ = writeln!(report, "feature_enabled: {}", signal.feature_enabled);
        let _ = writeln!(report, "touchpad_available: {}", signal.touchpad_available);
        let _ = writeln!(report, "layer_active: {}", signal.layer_active);
        let _ = writeln!(
            report,
            "startup_error: {}",
            self.startup_error.as_deref().unwrap_or("none")
        );
        let _ = writeln!(
            report,
            "last_error: {}",
            self.last_error().unwrap_or_else(|| "none".to_owned())
        );
        let _ = writeln!(
            report,
            "log_path: {}",
            self.log_path.as_deref().unwrap_or("unavailable")
        );
        if let Some(backend) = &self.backend {
            let settings = backend.settings();
            let _ = writeln!(
                report,
                "settings: hold_delay_ms={} left_click_key={} middle_click_key={} right_click_key={} language={}",
                settings.hold_delay_ms,
                settings.left_click_key,
                settings.middle_click_key,
                settings.right_click_key,
                preference_tag(settings.language)
            );
        } else {
            report.push_str("settings: unavailable\n");
        }
        report.push_str("\n--- recent log ---\n");
        match enable_touchpad_backend::logging::recent_log_text(DIAGNOSTIC_LOG_TAIL_BYTES) {
            Some(log) if !log.is_empty() => report.push_str(&log),
            _ => report.push_str("(no log entries available)\n"),
        }
        report
    }

    fn backend_error(&self) -> String {
        let log_line = self.log_path.as_deref().map_or_else(
            || "The log file path is unavailable.".to_owned(),
            |path| format!("Log file: {path}"),
        );
        match &self.startup_error {
            Some(error) => format!("The backend could not start: {error}\n\n{log_line}"),
            None => format!("The backend is not running.\n\n{log_line}"),
        }
    }
}

fn language_tag(language: UiLanguage) -> &'static str {
    match language {
        UiLanguage::Zh => "zh",
        UiLanguage::En => "en",
    }
}

fn preference_tag(preference: LanguagePreference) -> &'static str {
    match preference {
        LanguagePreference::Auto => "auto",
        LanguagePreference::Zh => "zh",
        LanguagePreference::En => "en",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct BackendSignal {
    feature_enabled: bool,
    touchpad_available: bool,
    layer_active: bool,
    error: Option<String>,
}

impl BackendSignal {
    fn from_status(status: BackendStatus, error: Option<String>) -> Self {
        Self {
            feature_enabled: status.feature_enabled,
            touchpad_available: status.touchpad_available,
            layer_active: status.layer_active,
            error,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LimitsDto {
    min_hold_delay_ms: u16,
    max_hold_delay_ms: u16,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusDto {
    feature_enabled: bool,
    touchpad_available: bool,
    layer_active: bool,
}

impl StatusDto {
    fn from_status(status: BackendStatus) -> Self {
        Self {
            feature_enabled: status.feature_enabled,
            touchpad_available: status.touchpad_available,
            layer_active: status.layer_active,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsDto {
    hold_delay_ms: u16,
    left_click_key: String,
    middle_click_key: String,
    right_click_key: String,
    language: LanguagePreference,
}

/// One key event from the focused settings `WebView2`.
#[derive(Debug, Clone, Deserialize)]
struct WebviewKeyDto {
    /// DOM `KeyboardEvent.code`.
    code: String,
    /// Whether this is a key-down event.
    down: bool,
    /// Whether this is an auto-repeat key-down event.
    repeat: bool,
}

impl SettingsDto {
    fn from_settings(settings: Settings) -> Self {
        Self {
            hold_delay_ms: settings.hold_delay_ms,
            left_click_key: settings.left_click_key,
            middle_click_key: settings.middle_click_key,
            right_click_key: settings.right_click_key,
            language: settings.language,
        }
    }

    fn into_settings(self) -> Settings {
        Settings {
            hold_delay_ms: self.hold_delay_ms,
            left_click_key: self.left_click_key,
            middle_click_key: self.middle_click_key,
            right_click_key: self.right_click_key,
            language: self.language,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct EditorStateDto {
    settings: SettingsDto,
    limits: LimitsDto,
    supported_keys: Vec<String>,
    status: StatusDto,
    error: Option<String>,
    log_path: Option<String>,
    system_language: UiLanguage,
}

#[cfg(test)]
mod tests {
    use super::{
        AppState, BackendSignal, BackendStatus, LanguagePreference, StatusDto, UiLanguage,
        native_text, tooltip,
    };
    use std::sync::Mutex;

    fn signal(
        feature_enabled: bool,
        touchpad_available: bool,
        layer_active: bool,
    ) -> BackendSignal {
        BackendSignal::from_status(
            BackendStatus {
                feature_enabled,
                touchpad_available,
                layer_active,
            },
            None,
        )
    }

    #[test]
    fn status_dto_and_signal_carry_the_layer_state() {
        let status = BackendStatus {
            feature_enabled: true,
            touchpad_available: true,
            layer_active: true,
        };
        assert!(BackendSignal::from_status(status, None).layer_active);
        assert!(StatusDto::from_status(status).layer_active);
    }

    #[test]
    fn tooltip_reports_layer_activity_and_warnings() {
        assert_eq!(
            tooltip(&signal(true, true, true), true, UiLanguage::En),
            "enable-touchpad — mouse layer active"
        );
        assert_eq!(
            tooltip(&signal(true, false, true), true, UiLanguage::En),
            "enable-touchpad — touchpad unavailable"
        );
        assert_eq!(
            tooltip(&signal(false, true, false), true, UiLanguage::En),
            "enable-touchpad — paused"
        );
        assert_eq!(
            tooltip(&signal(true, true, false), false, UiLanguage::En),
            "enable-touchpad — backend unavailable"
        );
        assert_eq!(
            tooltip(&signal(true, true, true), true, UiLanguage::Zh),
            "enable-touchpad — 鼠标层已激活"
        );
        assert_eq!(
            tooltip(&signal(false, true, false), true, UiLanguage::Zh),
            "enable-touchpad — 已暂停"
        );
    }

    #[test]
    fn ui_language_preference_resolves_against_the_system_language() {
        assert_eq!(
            UiLanguage::resolve(LanguagePreference::Auto, UiLanguage::Zh),
            UiLanguage::Zh
        );
        assert_eq!(
            UiLanguage::resolve(LanguagePreference::Auto, UiLanguage::En),
            UiLanguage::En
        );
        assert_eq!(
            UiLanguage::resolve(LanguagePreference::En, UiLanguage::Zh),
            UiLanguage::En
        );
        assert_eq!(
            UiLanguage::resolve(LanguagePreference::Zh, UiLanguage::En),
            UiLanguage::Zh
        );
    }

    #[test]
    fn locales_use_the_primary_language() {
        assert_eq!(UiLanguage::from_locale(Some("zh-CN")), UiLanguage::Zh);
        assert_eq!(UiLanguage::from_locale(Some("zh-Hant-TW")), UiLanguage::Zh);
        assert_eq!(UiLanguage::from_locale(Some("ZH_hans")), UiLanguage::Zh);
        assert_eq!(UiLanguage::from_locale(Some("en-US")), UiLanguage::En);
        assert_eq!(UiLanguage::from_locale(Some("ja-JP")), UiLanguage::En);
        assert_eq!(UiLanguage::from_locale(None), UiLanguage::En);
        assert_eq!(native_text(UiLanguage::Zh).enable, "启用");
        assert_eq!(native_text(UiLanguage::Zh).settings, "设置…");
    }

    #[test]
    fn diagnostics_report_includes_state_and_a_log_section() {
        let state = AppState {
            backend: None,
            startup_error: Some("boom".to_owned()),
            last_error: Mutex::new(Some("last failure".to_owned())),
            tray: Mutex::new(None),
            log_path: Some(r"C:\logs\enable-touchpad.log".to_owned()),
            system_language: UiLanguage::En,
            exiting: std::sync::atomic::AtomicBool::new(false),
            toggling: std::sync::atomic::AtomicBool::new(false),
            published: Mutex::new(None),
        };
        let report = state.diagnostics_report();
        assert!(report.contains("startup_error: boom"), "{report}");
        assert!(report.contains("last_error: last failure"), "{report}");
        assert!(
            report.contains(r"log_path: C:\logs\enable-touchpad.log"),
            "{report}"
        );
        assert!(report.contains("settings: unavailable"), "{report}");
        assert!(report.contains("--- recent log ---"), "{report}");
    }
}
