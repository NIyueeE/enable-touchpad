//! Windows input engine: embedded kanata plus layer-change monitoring.
//!
//! The engine writes the generated kanata config to the data directory,
//! starts the kanata stack on a dedicated thread and relays layer changes
//! from the loopback control channel. The Windows auto-repeat filter is
//! installed lazily on the first layer event, which guarantees it is a
//! junior hook to kanata's hook and therefore sees repeats first.

use crate::config::AppConfig;
use crate::engine::LayerEvent;
use crate::error::BackendError;
use crate::{generator, keys, paths};
use kanata_state_machine::{Kanata, TcpServer, ValidatedArgs};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::mpsc::SyncSender;
use std::time::Duration;

/// Fixed loopback port of the embedded kanata TCP server. Internal control
/// channel only — never exposed to a frontend.
const INTERNAL_PORT: u16 = 5829;

/// Delay before the layer monitor retries a failed connection.
const LAYER_MONITOR_RETRY: Duration = Duration::from_secs(2);

/// Spawn the embedded kanata stack and the layer monitor.
///
/// # Errors
///
/// Returns an error when the generated configuration cannot be written or
/// the kanata stack cannot be initialised.
pub fn start_engine(
    config: &AppConfig,
    layer_events: SyncSender<LayerEvent>,
) -> Result<(), BackendError> {
    config.validate()?;
    let config_path = write_config_file(config)?;
    let virtual_keys: Vec<u16> = [
        config.left_click_key.as_str(),
        config.middle_click_key.as_str(),
        config.right_click_key.as_str(),
    ]
    .into_iter()
    .filter_map(keys::code_to_vk)
    .collect();
    etp_ffi::repeat_filter::set_keys(&virtual_keys);

    std::thread::spawn(move || {
        if let Err(error) = run(config_path) {
            log::error!("embedded kanata failed to start: {error}");
        }
    });
    std::thread::spawn(move || layer_monitor_loop(&layer_events));
    Ok(())
}

fn run(config_path: PathBuf) -> Result<(), BackendError> {
    let address = format!("127.0.0.1:{INTERNAL_PORT}");
    let tcp_address: std::net::SocketAddr = address
        .parse()
        .map_err(|error| BackendError::new(format!("{error}")))?;
    let args = ValidatedArgs {
        paths: vec![config_path],
        tcp_server_address: Some(
            address
                .parse()
                .map_err(|error| BackendError::new(format!("{error}")))?,
        ),
        nodelay: true,
    };
    let kanata = Kanata::new_arc(&args).map_err(|error| BackendError::new(format!("{error:?}")))?;

    let (tx, rx) = std::sync::mpsc::sync_channel(100);
    let mut server = TcpServer::new(tcp_address, tx.clone());
    server.start(kanata.clone());
    let (notification_tx, notification_rx) = std::sync::mpsc::sync_channel(100);
    Kanata::start_processing_loop(kanata.clone(), rx, Some(notification_tx), true);
    Kanata::start_notification_loop(notification_rx, server.connections);

    log::info!("embedded kanata started on {address}");
    // Blocks this thread: installs the low-level keyboard hook and pumps
    // messages for it.
    Kanata::event_loop(kanata, tx).map_err(|error| BackendError::new(format!("{error:?}")))
}

/// Connect to the embedded server and relay layer-change notifications.
///
/// Kanata broadcasts `LayerChange` to every connected client, so a plain
/// persistent connection is all it takes; reconnect until the process exits.
fn layer_monitor_loop(layer_events: &SyncSender<LayerEvent>) {
    let mut filter_attempted = false;
    loop {
        let Ok(stream) = std::net::TcpStream::connect(("127.0.0.1", INTERNAL_PORT)) else {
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
            if !filter_attempted {
                filter_attempted = true;
                if let Err(error) = etp_ffi::repeat_filter::install() {
                    log::warn!("repeat filter unavailable: {error}; held-key drags may stutter");
                }
            }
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
    std::fs::write(&path, generator::generate_config_text(config))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::parse_layer_change;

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
}
