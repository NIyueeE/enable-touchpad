//! Windows input engine: embedded kanata plus layer-change monitoring.
//!
//! The engine writes the generated kanata config to the data directory,
//! starts the kanata stack on a dedicated thread and supervises the layer
//! through the loopback control channel. The supervisor polls the current
//! layer in addition to consuming change notifications, so a lost notification
//! cannot leave the touchpad on. It also checks the physical `CapsLock` state:
//! a mouse layer that outlives the key is reported off immediately and a
//! virtual-key repair releases the stuck layer.
//!
//! A secondary low-level hook blocks kanata's hard-coded emergency-exit chord.
//! It is installed after kanata's hook; the startup ordering delay is the only
//! ordering guarantee, because kanata does not expose hook-readiness feedback.
//!
//! A fresh loopback port is reserved for each engine instance, so the app
//! can never talk to a separately running kanata process. Configuration
//! changes are applied with the `Reload` control command and confirmed with
//! the protocol's `ReloadResult` response.

use crate::config::AppConfig;
use crate::engine::LayerEvent;
use crate::error::BackendError;
use crate::{generator, paths};
use kanata_state_machine::kanata::OsCode;
use kanata_state_machine::oskbd::{KeyEvent, KeyValue};
use kanata_state_machine::{Kanata, SocketAddrWrapper, TcpServer, ValidatedArgs};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// Delay before the layer supervisor retries a failed connection.
const LAYER_MONITOR_RETRY: Duration = Duration::from_millis(200);
/// How often the supervisor asks kanata for the current layer.
const LAYER_QUERY_INTERVAL: Duration = Duration::from_millis(50);
/// Bound on one read from the layer connection, so the supervisor keeps
/// checking physical state even while no notifications arrive.
const LAYER_READ_TIMEOUT: Duration = Duration::from_millis(20);
/// Bound on one write to the layer connection.
const LAYER_WRITE_TIMEOUT: Duration = Duration::from_millis(500);
/// Bound on one reconnect attempt.
const LAYER_CONNECT_TIMEOUT: Duration = Duration::from_millis(250);
/// The longer a mouse layer can survive a physical `CapsLock` release before
/// the supervisor treats it as stuck.
const STUCK_REPAIR_GRACE_MS: u64 = 150;
/// Minimum delay between forced-release attempts.
const STUCK_REPAIR_RETRY_MS: u64 = 500;
/// Retry interval for the exit-guard hook if the first install failed.
const EXIT_GUARD_RETRY: Duration = Duration::from_secs(2);
/// Upper bound for one unterminated line from the local control channel.
const MAX_LAYER_LINE_BYTES: usize = 64 * 1024;
/// Request the current layer from kanata.
const REQUEST_CURRENT_LAYER: &[u8] = b"{\"RequestCurrentLayerName\":{}}\n";
/// Ask the generated virtual key to release the mouse layer and mouse buttons.
const REPAIR_MOUSE_LAYER: &[u8] =
    b"{\"ActOnFakeKey\":{\"name\":\"etp-release-layer\",\"action\":\"Tap\"}}\n";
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
/// Let kanata install its low-level hook before the exit guard is installed,
/// so the guard is called first and can block the emergency-exit chord.
/// kanata does not expose hook readiness, so this is a startup ordering
/// window rather than a synchronization primitive.
const HOOK_ORDER_DELAY: Duration = Duration::from_millis(200);

/// State needed to turn a reported mouse layer into an effective touchpad
/// state and to repair a layer that outlived `CapsLock`.
#[derive(Debug, Default)]
struct LayerSupervisor {
    /// The last layer name reported by kanata.
    layer_mouse: bool,
    /// The last effective state sent to the watchdog.
    published: bool,
    /// Start of the current "mouse layer active while `CapsLock` is up" episode.
    stuck_since_ms: Option<u64>,
    /// Time of the most recent forced-release request.
    last_repair_ms: Option<u64>,
}

impl LayerSupervisor {
    /// Record the layer name reported by kanata.
    fn set_layer_mouse(&mut self, active: bool) {
        self.layer_mouse = active;
        if !active {
            self.stuck_since_ms = None;
        }
    }

    /// Return the new effective state when it changed.
    ///
    /// A mouse layer is only effective while the feature is enabled and the
    /// physical `CapsLock` key is still down. This is the invariant the product
    /// promises: a release must always turn the touchpad off, even if kanata
    /// missed the release or its notification.
    fn update_published(&mut self, enabled: bool, capslock_down: bool) -> Option<bool> {
        let next = enabled && self.layer_mouse && capslock_down;
        if next == self.published {
            return None;
        }
        self.published = next;
        Some(next)
    }

    /// Whether to send the virtual release-layer action now.
    fn should_repair(&mut self, enabled: bool, capslock_down: bool, elapsed_ms: u64) -> bool {
        if !enabled || !self.layer_mouse || capslock_down {
            self.stuck_since_ms = None;
            return false;
        }
        let since = *self.stuck_since_ms.get_or_insert(elapsed_ms);
        if elapsed_ms.saturating_sub(since) < STUCK_REPAIR_GRACE_MS {
            return false;
        }
        if self
            .last_repair_ms
            .is_some_and(|last| elapsed_ms.saturating_sub(last) < STUCK_REPAIR_RETRY_MS)
        {
            return false;
        }
        self.last_repair_ms = Some(elapsed_ms);
        true
    }

    /// Report off when the control connection dies; the layer is unknown.
    fn disconnected(&mut self) -> Option<bool> {
        self.layer_mouse = false;
        self.stuck_since_ms = None;
        if self.published {
            self.published = false;
            Some(false)
        } else {
            None
        }
    }
}

/// Why one control connection ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConnectionEnd {
    /// Try to reconnect.
    Reconnect,
    /// The watchdog receiver is gone; the supervisor should stop.
    SinkClosed,
}

/// A running embedded kanata engine.
#[derive(Debug)]
pub struct Engine {
    /// Private loopback port of this instance's kanata server.
    port: u16,
    /// Wakes kanata's processing loop when a control command needs it.
    wakeup: SyncSender<KeyEvent>,
    /// Whether the feature is currently enabled in the generated config.
    enabled: Arc<AtomicBool>,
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
        self.enabled
            .store(config.feature_enabled, Ordering::Release);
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
    layer_events: Sender<LayerEvent>,
) -> Result<Engine, BackendError> {
    config.validate()?;
    // kanata's non-GUI llhook startup attaches to the parent console and
    // panics when that succeeds; give a GUI process its own hidden console so
    // launching from PowerShell/cmd does not kill the engine thread.
    if !etp_ffi::console::claim_hidden_console() {
        return Err(BackendError::new(
            "could not create the hidden console kanata requires",
        ));
    }
    let port = reserve_port()?;
    let config_path = write_config_file(config)?;
    let enabled = Arc::new(AtomicBool::new(config.feature_enabled));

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

    // Kanata's event loop installs its keyboard hook just after reporting
    // readiness. Give it a moment so our later hook is installed after
    // kanata's (LL hooks run newest-first) and sees the exit chord first.
    std::thread::sleep(HOOK_ORDER_DELAY);
    let exit_guard_ready = match etp_ffi::exit_guard::install() {
        Ok(()) => true,
        Err(error) => {
            log::error!("keyboard exit guard unavailable: {error}");
            false
        }
    };
    let supervisor_enabled = Arc::clone(&enabled);
    std::thread::spawn(move || {
        layer_supervisor_loop(port, &layer_events, &supervisor_enabled, exit_guard_ready);
    });
    Ok(Engine {
        port,
        wakeup,
        enabled,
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

/// Keep the layer state current and repair a layer that outlives `CapsLock`.
///
/// The same persistent loopback connection receives layer-change
/// notifications, answers periodic current-layer queries and carries the
/// forced-release command. The query is the authoritative fallback when a
/// notification is lost; physical `CapsLock` state gates what the watchdog sees.
fn layer_supervisor_loop(
    port: u16,
    layer_events: &Sender<LayerEvent>,
    enabled: &AtomicBool,
    mut exit_guard_ready: bool,
) {
    let mut supervisor = LayerSupervisor::default();
    let mut next_guard_attempt = Instant::now() + EXIT_GUARD_RETRY;
    loop {
        if !exit_guard_ready && Instant::now() >= next_guard_attempt {
            if etp_ffi::exit_guard::install().is_ok() {
                exit_guard_ready = true;
                log::info!("keyboard exit guard installed after retry");
            }
            next_guard_attempt = Instant::now() + EXIT_GUARD_RETRY;
        }
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        let Ok(stream) = TcpStream::connect_timeout(&address, LAYER_CONNECT_TIMEOUT) else {
            // Kanata is not up (yet); quiet retry while keeping the last
            // published state unchanged.
            std::thread::sleep(LAYER_MONITOR_RETRY);
            continue;
        };
        if let Err(error) = stream.set_nodelay(true) {
            log::debug!("could not disable Nagle on the layer control socket: {error}");
        }
        log::info!("layer supervisor connected");
        match supervise_layer_connection(stream, layer_events, enabled, &mut supervisor) {
            Ok(ConnectionEnd::SinkClosed) => {
                log::warn!("layer supervisor sink closed; exiting");
                return;
            }
            Ok(ConnectionEnd::Reconnect) => {}
            Err(error) => log::warn!("layer supervisor connection failed: {error}"),
        }
        // The layer state is unknown while the loopback connection is down;
        // fail safe by reporting inactive until a fresh query answers.
        if let Some(active) = supervisor.disconnected() {
            if layer_events.send(active).is_err() {
                log::warn!("layer supervisor sink closed; exiting");
                return;
            }
            log::info!("mouse layer active={active}");
        }
        std::thread::sleep(LAYER_MONITOR_RETRY);
    }
}

/// Drive one control connection until it disconnects.
fn supervise_layer_connection(
    stream: TcpStream,
    layer_events: &Sender<LayerEvent>,
    enabled: &AtomicBool,
    supervisor: &mut LayerSupervisor,
) -> std::io::Result<ConnectionEnd> {
    let started = Instant::now();
    let mut writer = stream.try_clone()?;
    writer.set_write_timeout(Some(LAYER_WRITE_TIMEOUT))?;
    let mut reader = stream;
    reader.set_read_timeout(Some(LAYER_READ_TIMEOUT))?;
    let mut buffer = Vec::with_capacity(4096);
    let mut chunk = [0_u8; 4096];
    let mut last_query: Option<Instant> = None;

    loop {
        let now = Instant::now();
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let enabled_now = enabled.load(Ordering::Acquire);
        let capslock_down = etp_ffi::exit_guard::capslock_is_down();
        if let Some(active) = supervisor.update_published(enabled_now, capslock_down) {
            if layer_events.send(active).is_err() {
                return Ok(ConnectionEnd::SinkClosed);
            }
            log::info!("mouse layer active={active}");
        }
        if supervisor.should_repair(enabled_now, capslock_down, elapsed_ms) {
            log::warn!("mouse layer is still active after CapsLock release; forcing layer release");
            writer.write_all(REPAIR_MOUSE_LAYER)?;
        }
        if last_query.is_none_or(|at| now.duration_since(at) >= LAYER_QUERY_INTERVAL) {
            writer.write_all(REQUEST_CURRENT_LAYER)?;
            last_query = Some(now);
        }

        match reader.read(&mut chunk) {
            Ok(0) => return Ok(ConnectionEnd::Reconnect),
            Ok(read) => {
                buffer.extend_from_slice(&chunk[..read]);
                if !drain_layer_lines(&mut buffer, supervisor) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "kanata layer message exceeded the line limit",
                    ));
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(error),
        }
    }
}

/// Apply every complete line currently buffered. Returns false if an
/// unterminated line grew past the accepted bound.
fn drain_layer_lines(buffer: &mut Vec<u8>, supervisor: &mut LayerSupervisor) -> bool {
    while let Some(position) = buffer.iter().position(|byte| *byte == b'\n') {
        let line: Vec<u8> = buffer.drain(..=position).collect();
        let line = &line[..line.len().saturating_sub(1)];
        if let Ok(line) = std::str::from_utf8(line)
            && let Some(active) = parse_layer_reply(line)
        {
            supervisor.set_layer_mouse(active);
        }
    }
    buffer.len() <= MAX_LAYER_LINE_BYTES
}

/// Extract the layer name from a `LayerChange` notification or a
/// `CurrentLayerName` response. `Some(true)` means the mouse layer.
fn parse_layer_reply(line: &str) -> Option<bool> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let layer = value
        .get("LayerChange")
        .and_then(|event| event.get("new"))
        .or_else(|| {
            value
                .get("CurrentLayerName")
                .and_then(|reply| reply.get("name"))
        })?
        .as_str()?;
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
    use super::{LayerSupervisor, ReloadReply, parse_layer_reply, parse_reload_reply};

    #[test]
    fn layer_notifications_and_queries_are_parsed() {
        assert_eq!(
            parse_layer_reply(r#"{"LayerChange":{"new":"mouse"}}"#),
            Some(true)
        );
        assert_eq!(
            parse_layer_reply(r#"{"LayerChange":{"new":"base"}}"#),
            Some(false)
        );
        assert_eq!(
            parse_layer_reply(r#"{"CurrentLayerName":{"name":"mouse"}}"#),
            Some(true)
        );
        assert_eq!(
            parse_layer_reply(r#"{"CurrentLayerName":{"name":"base"}}"#),
            Some(false)
        );
        assert_eq!(parse_layer_reply("not json"), None);
        assert_eq!(parse_layer_reply(r#"{"Other":{}}"#), None);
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
    fn supervisor_turns_touchpad_off_as_soon_as_capslock_is_up() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.set_layer_mouse(true);
        assert_eq!(supervisor.update_published(true, true), Some(true));
        assert_eq!(supervisor.update_published(true, false), Some(false));
        assert_eq!(supervisor.update_published(true, false), None);
        assert_eq!(supervisor.update_published(false, true), None);
        supervisor.set_layer_mouse(true);
        assert_eq!(supervisor.update_published(false, true), None);
    }

    #[test]
    fn supervisor_repairs_a_stuck_mouse_layer_with_a_rate_limit() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.set_layer_mouse(true);
        assert_eq!(supervisor.update_published(true, false), None);
        assert!(!supervisor.should_repair(true, false, 100));
        assert!(!supervisor.should_repair(true, false, 249));
        assert!(supervisor.should_repair(true, false, 250));
        assert!(!supervisor.should_repair(true, false, 500));
        assert!(supervisor.should_repair(true, false, 750));
    }

    #[test]
    fn supervisor_rearms_repair_after_capslock_is_used_again() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.set_layer_mouse(true);
        assert!(!supervisor.should_repair(true, false, 100));
        assert!(!supervisor.should_repair(true, true, 200));
        assert!(!supervisor.should_repair(true, false, 300));
        assert!(!supervisor.should_repair(true, false, 449));
        assert!(supervisor.should_repair(true, false, 450));
        assert!(!supervisor.should_repair(false, false, 1_000));
    }

    #[test]
    fn supervisor_disconnect_fails_safe() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.set_layer_mouse(true);
        assert_eq!(supervisor.update_published(true, true), Some(true));
        assert_eq!(supervisor.disconnected(), Some(false));
        assert_eq!(supervisor.disconnected(), None);
    }
}
