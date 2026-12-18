//! Windows input engine: embedded kanata plus layer-change monitoring.
//!
//! The engine writes the generated kanata config to the data directory,
//! starts the kanata stack on a dedicated thread and relays layer changes
//! from the loopback control channel. The Windows auto-repeat filter is
//! installed lazily on the first layer event, which guarantees it is a
//! junior hook to kanata's hook and therefore sees repeats first. That hook
//! also blocks kanata's hard-coded emergency-exit chord and relays physical
//! releases for `CapsLock` and the configured layer keys.
//!
//! A fresh loopback port is reserved for each engine instance, so the app
//! can never talk to a separately running kanata process. Configuration
//! changes are applied with the `Reload` control command and confirmed with
//! the protocol's `ReloadResult` response.

use crate::config::AppConfig;
use crate::engine::LayerEvent;
use crate::error::BackendError;
use crate::{generator, keys, paths};
use kanata_state_machine::kanata::{OsCode, str_to_oscode};
use kanata_state_machine::oskbd::{KeyEvent, KeyValue};
use kanata_state_machine::{Kanata, SocketAddrWrapper, TcpServer, ValidatedArgs};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Delay before the layer monitor retries a failed connection.
const LAYER_MONITOR_RETRY: Duration = Duration::from_secs(2);
/// How long the engine may take to initialise before startup fails.
const START_TIMEOUT: Duration = Duration::from_secs(5);
/// How long to keep retrying the control connection after startup.
const CONTROL_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// Pause between control-connection attempts.
const CONTROL_RETRY_INTERVAL: Duration = Duration::from_millis(50);
/// Bound on each control-channel read or write.
const CONTROL_IO_TIMEOUT: Duration = Duration::from_secs(5);
/// Bound on the reload work inside kanata.
const RELOAD_WAIT_MS: u64 = 3_000;
/// Let kanata install its low-level hook before our hook is installed, so our
/// hook is called first and can block its emergency-exit chord.
const HOOK_ORDER_DELAY: Duration = Duration::from_millis(50);

/// One configured layer key in both Windows VK and kanata input form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GuardKey {
    vk: u16,
    os_code: OsCode,
}

/// Shared state for relaying key releases back to kanata.
#[derive(Debug)]
struct LayerGuardState {
    enabled: bool,
    keys: Vec<GuardKey>,
}

impl LayerGuardState {
    fn from_config(config: &AppConfig) -> Self {
        Self {
            enabled: config.feature_enabled,
            keys: guard_keys(config),
        }
    }

    fn update(&mut self, config: &AppConfig) {
        self.enabled = config.feature_enabled;
        self.keys = guard_keys(config);
    }
}

/// A running embedded kanata engine.
#[derive(Debug)]
pub struct Engine {
    /// Private loopback port of this instance's kanata server.
    port: u16,
    /// Wakes kanata's processing loop when a control command needs it.
    wakeup: SyncSender<KeyEvent>,
    /// Current layer keys for the release relay.
    layer_guard: Arc<Mutex<LayerGuardState>>,
}

impl Engine {
    /// Regenerate the kanata config file and hot-reload the running instance.
    ///
    /// # Errors
    ///
    /// Returns an error when the config is invalid, the generated file cannot
    /// be written, or the engine does not confirm the reload.
    pub fn apply_config(&self, config: &AppConfig) -> Result<(), BackendError> {
        config.validate()?;
        write_config_file(config)?;
        send_reload(self.port, &self.wakeup)?;
        // Update the filter only after kanata confirms the reload, so a failed
        // reload leaves it matching the engine's previous configuration.
        set_repeat_filter_keys(config);
        if !config.feature_enabled {
            etp_ffi::repeat_filter::set_active(false);
        }
        self.layer_guard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .update(config);
        log::info!(
            "embedded kanata reloaded (feature_enabled={})",
            config.feature_enabled
        );
        Ok(())
    }
}

/// Spawn the embedded kanata stack and the layer monitor.
///
/// # Errors
///
/// Returns an error when the generated configuration cannot be written, the
/// kanata stack cannot be initialised, or the control channel does not come up.
pub fn start_engine(
    config: &AppConfig,
    layer_events: SyncSender<LayerEvent>,
) -> Result<Engine, BackendError> {
    config.validate()?;
    // kanata's non-GUI llhook startup attaches to the parent console and
    // panics when that succeeds; give a GUI process its own hidden console so
    // launching from PowerShell/cmd does not kill the engine thread.
    etp_ffi::console::claim_hidden_console();
    let port = reserve_port()?;
    let config_path = write_config_file(config)?;
    set_repeat_filter_keys(config);

    let (ready_tx, ready_rx) = sync_channel::<Result<SyncSender<KeyEvent>, String>>(1);
    std::thread::spawn(move || {
        if let Err(error) = run(config_path, port, &ready_tx) {
            log::error!("embedded kanata failed to start: {error}");
        }
    });

    let wakeup = match ready_rx.recv_timeout(START_TIMEOUT) {
        Ok(Ok(wakeup)) => wakeup,
        Ok(Err(message)) => return Err(BackendError::new(message)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            return Err(BackendError::new(
                "embedded kanata did not become ready in time",
            ));
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            return Err(BackendError::new(
                "embedded kanata stopped before it became ready",
            ));
        }
    };

    let layer_guard = Arc::new(Mutex::new(LayerGuardState::from_config(config)));
    install_release_handler(Arc::clone(&layer_guard), wakeup.clone());

    // Kanata's event loop installs its keyboard hook just after reporting
    // readiness. Give it a moment so our later hook is installed after
    // kanata's (LL hooks run newest-first) and sees releases/chords first.
    std::thread::sleep(HOOK_ORDER_DELAY);
    std::thread::spawn(move || layer_monitor_loop(port, &layer_events));
    Ok(Engine {
        port,
        wakeup,
        layer_guard,
    })
}

/// Reserve a loopback port for this engine instance.
fn reserve_port() -> Result<u16, BackendError> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    Ok(listener.local_addr()?.port())
}

/// Initialise the kanata stack and then block in its event loop.
fn run(
    config_path: PathBuf,
    port: u16,
    ready: &SyncSender<Result<SyncSender<KeyEvent>, String>>,
) -> Result<(), BackendError> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let tcp_server_address = address
        .to_string()
        .parse::<SocketAddrWrapper>()
        .map_err(|error| BackendError::new(format!("invalid loopback address: {error}")))?;
    let args = ValidatedArgs {
        paths: vec![config_path],
        tcp_server_address: Some(tcp_server_address),
        nodelay: true,
    };
    let kanata = match Kanata::new_arc(&args) {
        Ok(kanata) => kanata,
        Err(error) => {
            let message = format!("embedded kanata rejected its configuration: {error:?}");
            let _ = ready.send(Err(message.clone()));
            return Err(BackendError::new(message));
        }
    };

    let (tx, rx) = sync_channel(100);
    let mut server = TcpServer::new(address, tx.clone());
    // `TcpServer::start` panics if the loopback port cannot be bound. Catch
    // it here so a failed bind becomes a backend error instead of killing
    // the engine thread after the app has already reported success.
    if catch_unwind(AssertUnwindSafe(|| server.start(kanata.clone()))).is_err() {
        let message = format!("embedded kanata could not bind loopback port {port}");
        let _ = ready.send(Err(message.clone()));
        return Err(BackendError::new(message));
    }
    let wakeup = server.wakeup_channel.clone();

    let (notification_tx, notification_rx) = sync_channel(100);
    Kanata::start_processing_loop(kanata.clone(), rx, Some(notification_tx), true);
    Kanata::start_notification_loop(notification_rx, server.connections);

    log::info!("embedded kanata started on {address}");
    if ready.send(Ok(wakeup)).is_err() {
        return Ok(());
    }

    // Blocks this thread: installs the low-level keyboard hook and pumps
    // messages for it.
    Kanata::event_loop(kanata, tx).map_err(|error| BackendError::new(format!("{error:?}")))
}

/// Connect to the engine and relay layer-change notifications.
///
/// Kanata broadcasts `LayerChange` to every connected client, so a plain
/// persistent connection is all it takes; reconnect until the process exits.
fn layer_monitor_loop(port: u16, layer_events: &SyncSender<LayerEvent>) {
    let mut filter_ready = false;
    loop {
        let Ok(stream) = TcpStream::connect(("127.0.0.1", port)) else {
            // Kanata is not up (yet); quiet retry.
            std::thread::sleep(LAYER_MONITOR_RETRY);
            continue;
        };
        log::info!("layer monitor connected");
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        loop {
            line.clear();
            let Ok(count) = reader.read_line(&mut line) else {
                log::warn!("layer monitor disconnected; retrying");
                break;
            };
            if count == 0 {
                log::warn!("layer monitor disconnected; retrying");
                break;
            }
            let Some(active) = parse_layer_change(&line) else {
                continue;
            };
            if !filter_ready {
                match etp_ffi::repeat_filter::install() {
                    Ok(()) => filter_ready = true,
                    Err(error) => {
                        log::warn!(
                            "keyboard hook unavailable: {error}; held-key drags may stutter"
                        );
                    }
                }
            }
            log::info!("mouse layer active={active}");
            etp_ffi::repeat_filter::set_active(active);
            if layer_events.send(active).is_err() {
                log::warn!("layer monitor sink closed; exiting");
                return;
            }
        }
        // The layer state is unknown while the loopback connection is down;
        // fail safe by reporting the layer inactive and dropping the filter.
        etp_ffi::repeat_filter::set_active(false);
        if layer_events.send(false).is_err() {
            log::warn!("layer monitor sink closed; exiting");
            return;
        }
        std::thread::sleep(LAYER_MONITOR_RETRY);
    }
}

/// Extract `{"LayerChange":{"new":"<layer>"}}` — `Some(true)` when the mouse
/// layer became active, `Some(false)` when it left, `None` otherwise.
fn parse_layer_change(line: &str) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let layer = value.get("LayerChange")?.get("new")?.as_str()?;
    Some(layer == "mouse")
}

/// Materialise the generated config for `config` at the canonical path.
fn write_config_file(config: &AppConfig) -> Result<PathBuf, BackendError> {
    let path = paths::data_dir()?.join("kanata.kbd");
    let temp = path.with_extension("kbd.tmp");
    std::fs::write(&temp, generator::generate_config_text(config))?;
    std::fs::rename(&temp, &path)?;
    Ok(path)
}

/// Configure the auto-repeat filter with the current layer keys.
fn set_repeat_filter_keys(config: &AppConfig) {
    let virtual_keys: Vec<u16> = [
        config.left_click_key.as_str(),
        config.middle_click_key.as_str(),
        config.right_click_key.as_str(),
    ]
    .into_iter()
    .filter_map(keys::code_to_vk)
    .collect();
    etp_ffi::repeat_filter::set_keys(&virtual_keys);
}

/// Build the release-relay map for the current layer keys.
fn guard_keys(config: &AppConfig) -> Vec<GuardKey> {
    [
        config.left_click_key.as_str(),
        config.middle_click_key.as_str(),
        config.right_click_key.as_str(),
    ]
    .into_iter()
    .filter_map(|code| {
        Some(GuardKey {
            vk: keys::code_to_vk(code)?,
            os_code: str_to_oscode(code)?,
        })
    })
    .collect()
}

/// Relay physical releases of CapsLock/layer keys to kanata.
///
/// The keyboard hook calls this in input-event order, before kanata's own hook
/// sees the same release. Injecting a duplicate key-up into kanata's input
/// channel is a no-op when kanata already processed the real release, and
/// recovers when it missed one.
fn install_release_handler(guard: Arc<Mutex<LayerGuardState>>, wakeup: SyncSender<KeyEvent>) {
    etp_ffi::repeat_filter::set_release_handler(Arc::new(move |vk| {
        let os_code = {
            let state = guard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !state.enabled {
                return;
            }
            if vk == etp_ffi::repeat_filter::CAPSLOCK_VK {
                OsCode::KEY_CAPSLOCK
            } else if let Some(key) = state.keys.iter().find(|key| key.vk == vk) {
                key.os_code
            } else {
                return;
            }
        };
        if let Err(error) = wakeup.try_send(KeyEvent::new(os_code, KeyValue::Release)) {
            log::warn!("could not relay key release {vk:#04x} to kanata: {error}");
        }
    }));
}

/// Connect to the control channel, retrying while the engine finishes
/// starting.
fn connect_control(port: u16) -> Result<TcpStream, BackendError> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let deadline = Instant::now() + CONTROL_CONNECT_TIMEOUT;
    loop {
        match TcpStream::connect_timeout(&address, Duration::from_millis(250)) {
            Ok(stream) => return Ok(stream),
            Err(error) if Instant::now() >= deadline => {
                return Err(BackendError::new(format!(
                    "kanata control channel is unavailable: {error}"
                )));
            }
            Err(_) => std::thread::sleep(CONTROL_RETRY_INTERVAL),
        }
    }
}

/// Ask the engine to reload its configuration and wait for confirmation.
///
/// Kanata's processing loop blocks on its input channel while idle, and the
/// TCP server only records the reload request. After the server acknowledges
/// it, a `WakeUp` event must be pushed so the loop actually performs the
/// reload; otherwise `ReloadResult` times out with nothing processing it.
fn send_reload(port: u16, wakeup: &SyncSender<KeyEvent>) -> Result<(), BackendError> {
    let mut stream = connect_control(port)?;
    stream.set_write_timeout(Some(CONTROL_IO_TIMEOUT))?;
    stream.set_read_timeout(Some(CONTROL_IO_TIMEOUT))?;

    let command = serde_json::json!({
        "Reload": {
            "wait": true,
            "timeout_ms": RELOAD_WAIT_MS,
        }
    });
    let mut encoded = command.to_string();
    encoded.push('\n');
    stream.write_all(encoded.as_bytes())?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let mut wakeup_sent = false;
    loop {
        line.clear();
        let count = reader.read_line(&mut line)?;
        if count == 0 {
            return Err(BackendError::new(
                "kanata closed the control channel before confirming the reload",
            ));
        }
        match parse_reload_reply(line.trim())? {
            ReloadReply::Pending => {}
            ReloadReply::Acknowledged => {
                if !wakeup_sent {
                    wakeup
                        .send(KeyEvent::new(OsCode::KEY_RESERVED, KeyValue::WakeUp))
                        .map_err(|error| {
                            BackendError::new(format!(
                                "kanata processing loop is not accepting wakeups: {error}"
                            ))
                        })?;
                    wakeup_sent = true;
                }
            }
            ReloadReply::Done => return Ok(()),
        }
    }
}

/// One parsed control-channel line.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ReloadReply {
    /// Kanata accepted the command but recorded the request only; wake the
    /// processing loop and keep reading.
    Acknowledged,
    /// A notification; keep reading.
    Pending,
    /// A successful reload result.
    Done,
}

/// Interpret one control-channel line.
///
/// Kanata sends its `Ok` acknowledgement first and then a `ReloadResult`.
/// Layer-change notifications may arrive in between, so unknown messages are
/// ignored rather than treated as failures.
fn parse_reload_reply(line: &str) -> Result<ReloadReply, BackendError> {
    let value: serde_json::Value = serde_json::from_str(line)
        .map_err(|error| BackendError::new(format!("invalid kanata reply: {error}")))?;

    if let Some(status) = value.get("status").and_then(serde_json::Value::as_str) {
        if status == "Ok" {
            return Ok(ReloadReply::Acknowledged);
        }
        let message = value
            .get("msg")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown control-channel error");
        return Err(BackendError::new(format!(
            "kanata rejected the reload: {message}"
        )));
    }

    if let Some(result) = value.get("ReloadResult") {
        let ok = result
            .get("ok")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let timeout = result.get("timeout_ms").and_then(serde_json::Value::as_u64);
        if !ok || timeout.is_some() {
            return Err(BackendError::new(
                "kanata did not finish reloading its configuration",
            ));
        }
        return Ok(ReloadReply::Done);
    }

    Ok(ReloadReply::Pending)
}

#[cfg(test)]
mod tests {
    use super::{ReloadReply, guard_keys, parse_layer_change, parse_reload_reply};
    use crate::config::AppConfig;
    use kanata_state_machine::kanata::OsCode;

    #[test]
    fn layer_change_is_parsed() {
        assert_eq!(
            parse_layer_change(r#"{"LayerChange":{"new":"mouse"}}"#),
            Some(true)
        );
        assert_eq!(
            parse_layer_change(r#"{"LayerChange":{"new":"base"}}"#),
            Some(false)
        );
        assert_eq!(parse_layer_change("not json"), None);
        assert_eq!(parse_layer_change(r#"{"Other":{}}"#), None);
    }

    #[test]
    fn reload_reply_is_acknowledged_before_completion() {
        assert_eq!(
            parse_reload_reply(r#"{"status":"Ok"}"#).ok(),
            Some(ReloadReply::Acknowledged)
        );
        assert_eq!(
            parse_reload_reply(r#"{"ReloadResult":{"ok":true}}"#).ok(),
            Some(ReloadReply::Done)
        );
    }

    #[test]
    fn reload_notifications_and_failures_are_handled() {
        assert_eq!(
            parse_reload_reply(r#"{"LayerChange":{"new":"mouse"}}"#).ok(),
            Some(ReloadReply::Pending)
        );
        assert!(parse_reload_reply(r#"{"ReloadResult":{"ok":false}}"#).is_err());
        assert!(parse_reload_reply(r#"{"ReloadResult":{"ok":true,"timeout_ms":3000}}"#).is_err());
        assert!(parse_reload_reply(r#"{"status":"Error","msg":"bad"}"#).is_err());
    }

    #[test]
    fn guard_keys_follow_the_configured_layer_keys() {
        let config = AppConfig {
            left_click_key: "KeyA".to_string(),
            middle_click_key: "KeyS".to_string(),
            right_click_key: "KeyD".to_string(),
            ..AppConfig::default()
        };
        let keys = guard_keys(&config);
        assert_eq!(keys.len(), 3);
        assert_eq!(
            keys.iter().map(|key| key.vk).collect::<Vec<_>>(),
            vec![0x41, 0x53, 0x44]
        );
        assert_eq!(
            keys.iter().map(|key| key.os_code).collect::<Vec<_>>(),
            vec![OsCode::KEY_A, OsCode::KEY_S, OsCode::KEY_D]
        );
    }
}
