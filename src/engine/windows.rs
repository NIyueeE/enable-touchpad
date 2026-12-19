//! Windows input engine: embedded kanata plus layer-change monitoring.
//!
//! The engine writes the generated kanata config to the data directory,
//! starts the kanata stack on a dedicated thread and supervises the layer
//! through the loopback control channel. The supervisor polls the current
//! layer in addition to consuming change notifications, so a lost notification
//! cannot leave the touchpad on. It also consumes event-driven `CapsLock`
//! observations from the exit-guard hook: an observed release reports off
//! immediately, and a mouse layer that outlives the key gets a virtual-key
//! repair. Hardware state is logged only as a diagnostic comparison.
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
use etp_ffi::exit_guard::CapsLockObservation;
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
/// polling layer and `CapsLock` state even while no notifications arrive.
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
/// Switch kanata's default layer to mouse while the held fallback layer is
/// handed off to the global hook path.
const CHANGE_LAYER_MOUSE: &[u8] = b"{\"ChangeLayer\":{\"new\":\"mouse\"}}\n";
/// Restore kanata's base default layer when a fallback handoff ends.
const CHANGE_LAYER_BASE: &[u8] = b"{\"ChangeLayer\":{\"new\":\"base\"}}\n";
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
/// window rather than a synchronization primitive. The layer supervisor starts
/// immediately; only the exit guard waits for this window.
const HOOK_ORDER_DELAY: Duration = Duration::from_millis(500);

/// State needed to turn a reported mouse layer into an effective touchpad
/// state and to repair a layer that outlived `CapsLock`.
#[derive(Debug, Default)]
struct LayerSupervisor {
    /// The last layer name reported by kanata.
    layer_mouse: bool,
    /// The settings `WebView2` is driving the layer while Chromium suppresses
    /// the global hooks.
    webview_layer: bool,
    /// The last effective state sent to the watchdog.
    published: bool,
    /// Start of the current "mouse layer active while `CapsLock` is up" episode.
    stuck_since_ms: Option<u64>,
    /// Time of the most recent forced-release request.
    last_repair_ms: Option<u64>,
    /// Latest event-driven physical `CapsLock` observation.
    capslock: CapsLockObservation,
}

impl LayerSupervisor {
    /// Record the layer name reported by kanata.
    fn set_layer_mouse(&mut self, active: bool) -> bool {
        let changed = self.layer_mouse != active;
        self.layer_mouse = active;
        if !active {
            self.stuck_since_ms = None;
        }
        changed
    }

    /// Record the `WebView2` fallback's layer state. Returns whether it changed.
    fn set_webview_layer(&mut self, active: bool) -> bool {
        let changed = self.webview_layer != active;
        self.webview_layer = active;
        if changed {
            self.stuck_since_ms = None;
        }
        changed
    }

    /// Record the event-driven physical `CapsLock` state from the hook.
    fn observe_capslock(&mut self, observation: CapsLockObservation) -> bool {
        let changed = observation != self.capslock;
        self.capslock = observation;
        if !observation.seen || !observation.down {
            self.stuck_since_ms = None;
        }
        changed
    }

    /// Whether the hook observed `CapsLock` being released.
    fn capslock_released(&self) -> bool {
        self.capslock.seen && !self.capslock.down
    }

    /// Return the new effective state when it changed.
    ///
    /// A mouse layer is effective while the feature is enabled, unless the
    /// exit-guard hook has positively observed `CapsLock` being released. Before
    /// the hook has seen any `CapsLock` event, or if hook ordering prevents it
    /// from seeing mapped keys, the kanata layer still drives the touchpad. The
    /// focused settings page drives the same layer while Chromium suppresses
    /// the global hooks; its state bypasses the hook-release check.
    fn update_published(&mut self, enabled: bool) -> Option<bool> {
        let next =
            enabled && (self.webview_layer || (self.layer_mouse && !self.capslock_released()));
        if next == self.published {
            return None;
        }
        self.published = next;
        Some(next)
    }

    /// Whether to send the virtual release-layer action now.
    fn should_repair(&mut self, enabled: bool, elapsed_ms: u64) -> bool {
        if !enabled || self.webview_layer || !self.layer_mouse || !self.capslock_released() {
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
    /// Whether the focused settings `WebView2` is driving the mouse layer.
    webview_layer: Arc<AtomicBool>,
    /// Set by the focused page when it saw a `CapsLock` release while the
    /// global hook was unavailable.
    webview_release_request: Arc<AtomicBool>,
    /// Set by the fallback worker while a held layer is driven through
    /// kanata's global hooks after the settings window lost focus.
    webview_handoff: Arc<AtomicBool>,
    /// Last effective layer state published to the watchdog.
    effective_layer: Arc<AtomicBool>,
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

    /// Shared flag the focused settings `WebView2` fallback uses to drive the
    /// mouse layer while the global hooks are unavailable.
    #[must_use]
    pub fn webview_layer_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.webview_layer)
    }

    /// Shared flag the focused settings `WebView2` uses to request a
    /// stuck-layer release after observing a `CapsLock` key-up without a
    /// local hold start.
    #[must_use]
    pub fn webview_release_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.webview_release_request)
    }

    /// Shared flag the fallback worker uses to hand a held layer to kanata.
    #[must_use]
    pub fn webview_handoff_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.webview_handoff)
    }

    /// Shared last effective mouse-layer state seen by the watchdog.
    #[must_use]
    pub fn effective_layer_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.effective_layer)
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
    // readiness. Start supervising immediately so touchpad control works
    // during startup; install the exit guard after a delay so it is younger
    // than kanata's hook (LL hooks run newest-first).
    let supervisor_enabled = Arc::clone(&enabled);
    let webview_layer = Arc::new(AtomicBool::new(false));
    let supervisor_webview_layer = Arc::clone(&webview_layer);
    let webview_release_request = Arc::new(AtomicBool::new(false));
    let supervisor_webview_release = Arc::clone(&webview_release_request);
    let webview_handoff = Arc::new(AtomicBool::new(false));
    let supervisor_webview_handoff = Arc::clone(&webview_handoff);
    let effective_layer = Arc::new(AtomicBool::new(false));
    let supervisor_effective_layer = Arc::clone(&effective_layer);
    std::thread::spawn(move || {
        let flags = SupervisorFlags {
            webview_layer: &supervisor_webview_layer,
            webview_release: &supervisor_webview_release,
            webview_handoff: &supervisor_webview_handoff,
            effective_layer: &supervisor_effective_layer,
        };
        layer_supervisor_loop(port, &layer_events, &supervisor_enabled, flags);
    });
    if let Err(error) = std::thread::Builder::new()
        .name("exit-guard-install".to_owned())
        .spawn(|| {
            std::thread::sleep(HOOK_ORDER_DELAY);
            loop {
                match etp_ffi::exit_guard::install() {
                    Ok(()) => return,
                    Err(error) => {
                        log::error!("keyboard exit guard unavailable: {error}; retrying");
                    }
                }
                std::thread::sleep(EXIT_GUARD_RETRY);
            }
        })
    {
        log::error!("could not start the exit guard installer: {error}");
    }
    Ok(Engine {
        port,
        wakeup,
        enabled,
        webview_layer,
        webview_release_request,
        webview_handoff,
        effective_layer,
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
#[derive(Clone, Copy)]
struct SupervisorFlags<'a> {
    /// Focused-WebView2 fallback layer state.
    webview_layer: &'a AtomicBool,
    /// Stray WebView2-observed `CapsLock` release requesting a repair.
    webview_release: &'a AtomicBool,
    /// Active focus handoff to kanata's `mouse` default layer.
    webview_handoff: &'a AtomicBool,
    /// Last effective layer state published to the watchdog.
    effective_layer: &'a AtomicBool,
}

fn layer_supervisor_loop(
    port: u16,
    layer_events: &Sender<LayerEvent>,
    enabled: &AtomicBool,
    flags: SupervisorFlags<'_>,
) {
    let mut supervisor = LayerSupervisor::default();
    loop {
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
        match supervise_layer_connection(stream, layer_events, enabled, &mut supervisor, flags) {
            Ok(ConnectionEnd::SinkClosed) => {
                log::warn!("layer supervisor sink closed; exiting");
                flags.effective_layer.store(false, Ordering::Release);
                return;
            }
            Ok(ConnectionEnd::Reconnect) => {}
            Err(error) => log::warn!("layer supervisor connection failed: {error}"),
        }
        // The layer state is unknown while the loopback connection is down;
        // fail safe by reporting inactive until a fresh query answers.
        if let Some(active) = supervisor.disconnected() {
            flags.effective_layer.store(active, Ordering::Release);
            if layer_events.send(active).is_err() {
                log::warn!("layer supervisor sink closed; exiting");
                return;
            }
            log::info!("effective mouse layer active={active}");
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
    flags: SupervisorFlags<'_>,
) -> std::io::Result<ConnectionEnd> {
    let started = Instant::now();
    let mut writer = stream.try_clone()?;
    writer.set_write_timeout(Some(LAYER_WRITE_TIMEOUT))?;
    let mut reader = stream;
    reader.set_read_timeout(Some(LAYER_READ_TIMEOUT))?;
    let mut buffer = Vec::with_capacity(4096);
    let mut chunk = [0_u8; 4096];
    let mut last_query: Option<Instant> = None;
    let mut handoff_applied: Option<bool> = None;

    loop {
        let now = Instant::now();
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let enabled_now = enabled.load(Ordering::Acquire);
        if supervisor.set_webview_layer(flags.webview_layer.load(Ordering::Acquire)) {
            log::info!(
                "webview fallback mouse layer active={}",
                supervisor.webview_layer
            );
        }
        if flags.webview_release.swap(false, Ordering::AcqRel) {
            log::info!("webview reported CapsLock release; forcing layer release");
            writer.write_all(REPAIR_MOUSE_LAYER)?;
        }
        let handoff = flags.webview_handoff.load(Ordering::Acquire);
        if handoff_applied != Some(handoff) {
            writer.write_all(if handoff {
                CHANGE_LAYER_MOUSE
            } else {
                CHANGE_LAYER_BASE
            })?;
            handoff_applied = Some(handoff);
            log::info!("webview fallback handoff layer mouse={handoff}");
        }
        let observation = etp_ffi::exit_guard::capslock_observation();
        if supervisor.observe_capslock(observation) {
            let hardware_down = etp_ffi::exit_guard::capslock_hardware_is_down();
            log::info!(
                "physical CapsLock down={} seen={} transitions={} (hardware_down={hardware_down})",
                observation.down,
                observation.seen,
                observation.transitions
            );
            if observation.seen && observation.down != hardware_down {
                log::warn!(
                    "CapsLock hook and hardware states disagree: hook_down={} hardware_down={hardware_down}",
                    observation.down
                );
            }
        }
        if let Some(active) = supervisor.update_published(enabled_now) {
            flags.effective_layer.store(active, Ordering::Release);
            if layer_events.send(active).is_err() {
                return Ok(ConnectionEnd::SinkClosed);
            }
            log::info!("effective mouse layer active={active}");
        }
        if supervisor.should_repair(enabled_now, elapsed_ms) {
            let hardware_down = etp_ffi::exit_guard::capslock_hardware_is_down();
            log::warn!(
                "mouse layer is still active after CapsLock release; forcing layer release (hardware_down={hardware_down})"
            );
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
                let previous_layer = supervisor.layer_mouse;
                if !drain_layer_lines(&mut buffer, supervisor) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "kanata layer message exceeded the line limit",
                    ));
                }
                if supervisor.layer_mouse != previous_layer {
                    let observation = etp_ffi::exit_guard::capslock_observation();
                    log::info!(
                        "kanata layer mouse={} (enabled={}, hook_capslock_seen={}, hook_capslock_down={}, hardware_capslock_down={})",
                        supervisor.layer_mouse,
                        enabled.load(Ordering::Acquire),
                        observation.seen,
                        observation.down,
                        etp_ffi::exit_guard::capslock_hardware_is_down()
                    );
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
    use etp_ffi::exit_guard::CapsLockObservation;

    fn capslock(down: bool, transitions: u64) -> CapsLockObservation {
        CapsLockObservation {
            seen: true,
            down,
            transitions,
        }
    }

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
    fn supervisor_reports_the_layer_before_any_capslock_observation() {
        let mut supervisor = LayerSupervisor::default();
        assert!(supervisor.set_layer_mouse(true));
        assert_eq!(supervisor.update_published(true), Some(true));
        assert_eq!(supervisor.update_published(true), None);
        assert_eq!(supervisor.update_published(false), Some(false));
        assert!(!supervisor.should_repair(true, 1_000));
    }

    #[test]
    fn supervisor_turns_touchpad_off_when_the_hook_sees_capslock_release() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.set_layer_mouse(true);
        assert!(supervisor.observe_capslock(capslock(true, 1)));
        assert!(!supervisor.observe_capslock(capslock(true, 1)));
        assert_eq!(supervisor.update_published(true), Some(true));
        assert!(supervisor.observe_capslock(capslock(false, 2)));
        assert_eq!(supervisor.update_published(true), Some(false));
        assert_eq!(supervisor.update_published(true), None);
        assert_eq!(supervisor.update_published(false), None);
    }

    #[test]
    fn supervisor_repairs_a_stuck_mouse_layer_with_a_rate_limit() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.set_layer_mouse(true);
        supervisor.observe_capslock(capslock(true, 1));
        assert_eq!(supervisor.update_published(true), Some(true));
        supervisor.observe_capslock(capslock(false, 2));
        assert_eq!(supervisor.update_published(true), Some(false));
        assert!(!supervisor.should_repair(true, 100));
        assert!(!supervisor.should_repair(true, 249));
        assert!(supervisor.should_repair(true, 250));
        assert!(!supervisor.should_repair(true, 500));
        assert!(supervisor.should_repair(true, 750));
    }

    #[test]
    fn supervisor_rearms_repair_after_capslock_is_used_again() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.set_layer_mouse(true);
        supervisor.observe_capslock(capslock(false, 1));
        assert!(!supervisor.should_repair(true, 100));
        supervisor.observe_capslock(capslock(true, 2));
        assert!(!supervisor.should_repair(true, 200));
        supervisor.observe_capslock(capslock(false, 3));
        assert!(!supervisor.should_repair(true, 300));
        assert!(!supervisor.should_repair(true, 449));
        assert!(supervisor.should_repair(true, 450));
        assert!(!supervisor.should_repair(false, 1_000));
    }

    #[test]
    fn supervisor_webview_layer_bypasses_the_hook_release_gate() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.observe_capslock(capslock(false, 1));
        assert!(supervisor.set_webview_layer(true));
        assert_eq!(supervisor.update_published(true), Some(true));
        assert!(!supervisor.should_repair(true, 1_000));
        assert!(supervisor.set_webview_layer(false));
        assert_eq!(supervisor.update_published(true), Some(false));
    }

    #[test]
    fn supervisor_disconnect_fails_safe() {
        let mut supervisor = LayerSupervisor::default();
        supervisor.set_layer_mouse(true);
        supervisor.observe_capslock(capslock(true, 1));
        assert_eq!(supervisor.update_published(true), Some(true));
        assert_eq!(supervisor.disconnected(), Some(false));
        assert_eq!(supervisor.disconnected(), None);
    }
}
