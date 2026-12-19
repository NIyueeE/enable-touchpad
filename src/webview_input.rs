//! In-page keyboard fallback for the settings `WebView2`.
//!
//! Windows can stop delivering `WH_KEYBOARD_LL` events to a global hook while
//! a Chromium/WebView2 window is in the foreground. The settings page still
//! receives those keys, so while that window is focused it forwards
//! `CapsLock` and the three configured mouse-button keys to this fallback.
//! The fallback drives the same layer/touchpad state as kanata and
//! synthesizes mouse buttons directly. Because the native hook cannot suppress
//! `CapsLock`, a completed hold also toggles it back once to restore the OS
//! state; that synthetic tap is ignored if the page echoes it back.

use crate::config::AppConfig;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
#[cfg(windows)]
use std::sync::{Arc, Mutex};
#[cfg(windows)]
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// DOM key code for the fixed hold key.
const CAPSLOCK_CODE: &str = "CapsLock";

/// How long page events from an injected `CapsLock` restore toggle are ignored.
const SYNTHETIC_CAPS_IGNORE: Duration = Duration::from_millis(150);

/// Mouse buttons in the order of the state machine's pressed flags.
const BUTTONS: [MouseButton; 3] = [MouseButton::Left, MouseButton::Middle, MouseButton::Right];

/// A mouse button the fallback can press and release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MouseButton {
    /// Primary mouse button.
    Left,
    /// Middle mouse button.
    Middle,
    /// Secondary mouse button.
    Right,
}

/// Snapshot of the settings the fallback needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FallbackConfig {
    /// Whether the tray's master switch is on.
    feature_enabled: bool,
    /// How long `CapsLock` must be held before the layer opens.
    hold_delay: Duration,
    /// DOM code mapped to the left mouse button.
    left_click_key: String,
    /// DOM code mapped to the middle mouse button.
    middle_click_key: String,
    /// DOM code mapped to the right mouse button.
    right_click_key: String,
}

impl FallbackConfig {
    /// Build a fallback snapshot from the persisted backend configuration.
    pub(crate) fn from_config(config: &AppConfig) -> Self {
        Self {
            feature_enabled: config.feature_enabled,
            hold_delay: Duration::from_millis(u64::from(config.hold_delay_ms)),
            left_click_key: config.left_click_key.clone(),
            middle_click_key: config.middle_click_key.clone(),
            right_click_key: config.right_click_key.clone(),
        }
    }

    /// Return the button mapped to a DOM key code, if any.
    fn click_button(&self, code: &str) -> Option<MouseButton> {
        if code == self.left_click_key {
            Some(MouseButton::Left)
        } else if code == self.middle_click_key {
            Some(MouseButton::Middle)
        } else if code == self.right_click_key {
            Some(MouseButton::Right)
        } else {
            None
        }
    }

    /// Whether the click-key mapping changed between two snapshots.
    fn click_bindings_changed(&self, other: &Self) -> bool {
        self.left_click_key != other.left_click_key
            || self.middle_click_key != other.middle_click_key
            || self.right_click_key != other.right_click_key
    }
}

/// Side effects performed by the fallback state machine.
pub(crate) trait Output {
    /// Publish the fallback mouse-layer state to the layer supervisor.
    fn set_layer(&mut self, active: bool);
    /// Press one mouse button.
    fn press_mouse(&mut self, button: MouseButton);
    /// Release one mouse button.
    fn release_mouse(&mut self, button: MouseButton);
    /// Toggle `CapsLock` once to undo the native toggle of a completed hold.
    fn tap_capslock(&mut self);
    /// Ask the layer supervisor to release a mouse layer when the page saw a
    /// `CapsLock` release without a local hold start.
    fn request_release(&mut self);
}

/// One key event forwarded from the focused settings page.
#[cfg(windows)]
#[derive(Debug)]
enum Command {
    /// A physical key event from the page.
    Key {
        code: String,
        down: bool,
        repeat: bool,
    },
    /// The settings window lost focus; end any fallback hold.
    FocusLost,
    /// The persisted settings or master switch changed.
    SetConfig(FallbackConfig),
    /// Shut the worker down.
    Shutdown,
}

/// Synchronous fallback state machine, testable without Win32.
#[derive(Debug)]
pub(crate) struct FallbackState {
    config: FallbackConfig,
    caps_down: bool,
    hold_deadline: Option<Instant>,
    layer_active: bool,
    pressed: [bool; 3],
    ignore_caps_until: Option<Instant>,
}

impl FallbackState {
    /// Create an idle state machine for `config`.
    pub(crate) fn new(config: FallbackConfig) -> Self {
        Self {
            config,
            caps_down: false,
            hold_deadline: None,
            layer_active: false,
            pressed: [false; 3],
            ignore_caps_until: None,
        }
    }

    /// The current hold deadline, when a hold is pending.
    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        if self.caps_down && !self.layer_active {
            self.hold_deadline
        } else {
            None
        }
    }

    /// Apply new persisted settings.
    pub(crate) fn set_config(
        &mut self,
        config: FallbackConfig,
        now: Instant,
        output: &mut impl Output,
    ) {
        let bindings_changed = self.config.click_bindings_changed(&config);
        self.config = config;
        if bindings_changed {
            self.release_all(output);
        }
        if !self.config.feature_enabled {
            self.cancel(now, output);
        }
    }

    /// Handle one key event from the focused settings page.
    pub(crate) fn key(
        &mut self,
        code: &str,
        down: bool,
        repeat: bool,
        now: Instant,
        output: &mut impl Output,
    ) {
        if !self.config.feature_enabled {
            return;
        }
        if code == CAPSLOCK_CODE {
            if self.ignore_caps_until.is_some_and(|until| now < until) {
                return;
            }
            self.ignore_caps_until = None;
            if down {
                if repeat || self.caps_down {
                    return;
                }
                self.caps_down = true;
                self.hold_deadline = Some(now + self.config.hold_delay);
                log::info!(
                    "webview fallback CapsLock down; hold delay {} ms",
                    self.config.hold_delay.as_millis()
                );
            } else {
                if !self.caps_down {
                    if !self.layer_active {
                        log::info!(
                            "webview fallback CapsLock up without a local hold; requesting layer release"
                        );
                        output.request_release();
                    }
                    return;
                }
                self.finish_capslock(now, output);
            }
            return;
        }

        let Some(button) = self.config.click_button(code) else {
            return;
        };
        let index = mouse_index(button);
        if down {
            if repeat || !self.caps_down || self.pressed[index] {
                return;
            }
            if !self.layer_active {
                self.enter_layer(output, "click key while CapsLock is held");
            }
            self.pressed[index] = true;
            output.press_mouse(button);
            log::info!("webview fallback mouse button {button:?} down (key {code})");
        } else if self.pressed[index] {
            self.pressed[index] = false;
            output.release_mouse(button);
            log::info!("webview fallback mouse button {button:?} up (key {code})");
        }
    }

    /// Advance deadlines; called when no command arrived before the timer.
    pub(crate) fn tick(&mut self, now: Instant, output: &mut impl Output) {
        if self.ignore_caps_until.is_some_and(|until| now >= until) {
            self.ignore_caps_until = None;
        }
        if self.caps_down
            && !self.layer_active
            && self.hold_deadline.is_some_and(|deadline| now >= deadline)
        {
            self.enter_layer(output, "hold delay elapsed");
        }
    }

    /// End a fallback hold because focus left the settings window or the
    /// feature was disabled.
    pub(crate) fn cancel(&mut self, now: Instant, output: &mut impl Output) {
        let had_layer = self.layer_active;
        self.release_all(output);
        if had_layer {
            self.layer_active = false;
            output.set_layer(false);
            if self.caps_down {
                self.restore_capslock(now, output);
            }
            log::info!("webview fallback mouse layer active=false (cancelled)");
        }
        if self.caps_down {
            log::info!("webview fallback CapsLock hold cancelled");
        }
        self.caps_down = false;
        self.hold_deadline = None;
    }

    /// Finish a `CapsLock` press: a tap is left alone, a hold is undone.
    fn finish_capslock(&mut self, now: Instant, output: &mut impl Output) {
        if !self.caps_down {
            return;
        }
        self.caps_down = false;
        self.hold_deadline = None;
        if self.layer_active {
            self.release_all(output);
            self.layer_active = false;
            output.set_layer(false);
            self.restore_capslock(now, output);
            log::info!("webview fallback CapsLock up; mouse layer inactive");
        } else {
            log::info!("webview fallback CapsLock tap completed");
        }
    }

    /// Undo the native `CapsLock` toggle made by a held key.
    fn restore_capslock(&mut self, now: Instant, output: &mut impl Output) {
        output.tap_capslock();
        self.ignore_caps_until = Some(now + SYNTHETIC_CAPS_IGNORE);
        log::info!("webview fallback restored the CapsLock toggle");
    }

    /// Enter the fallback mouse layer and report it.
    fn enter_layer(&mut self, output: &mut impl Output, reason: &str) {
        self.hold_deadline = None;
        if self.layer_active {
            return;
        }
        self.layer_active = true;
        output.set_layer(true);
        log::info!("webview fallback mouse layer active=true ({reason})");
    }

    /// Release all pressed mouse buttons.
    fn release_all(&mut self, output: &mut impl Output) {
        for (index, button) in BUTTONS.into_iter().enumerate() {
            if self.pressed[index] {
                self.pressed[index] = false;
                output.release_mouse(button);
                log::info!("webview fallback released held mouse button {button:?}");
            }
        }
    }
}

/// Map a button to its pressed-flag index.
fn mouse_index(button: MouseButton) -> usize {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    }
}

/// Handle to the fallback worker thread.
#[cfg(windows)]
pub(crate) struct FallbackHandle {
    commands: Mutex<Option<Sender<Command>>>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

#[cfg(windows)]
impl FallbackHandle {
    /// Spawn the worker. If the thread cannot start, the handle is inert and
    /// the normal hook path still works outside Chromium windows.
    pub(crate) fn spawn<O: Output + Send + 'static>(config: FallbackConfig, output: O) -> Self {
        let (commands, receiver) = mpsc::channel();
        match thread::Builder::new()
            .name("etp-webview-input".to_owned())
            .spawn(move || run_worker(&receiver, config, output))
        {
            Ok(worker) => Self {
                commands: Mutex::new(Some(commands)),
                worker: Mutex::new(Some(worker)),
            },
            Err(error) => {
                log::error!("could not start the WebView2 input fallback worker: {error}");
                Self {
                    commands: Mutex::new(None),
                    worker: Mutex::new(None),
                }
            }
        }
    }

    /// Forward one page key event.
    pub(crate) fn key(&self, code: String, down: bool, repeat: bool) {
        self.send(Command::Key { code, down, repeat });
    }

    /// End any fallback hold because the settings window lost focus.
    pub(crate) fn focus_lost(&self) {
        self.send(Command::FocusLost);
    }

    /// Replace the worker's persisted settings snapshot.
    pub(crate) fn set_config(&self, config: FallbackConfig) {
        self.send(Command::SetConfig(config));
    }

    /// Stop the worker, releasing any buttons, layer state and `CapsLock` undo.
    pub(crate) fn shutdown(&self) {
        self.send(Command::Shutdown);
        let worker = self.worker.lock().ok().and_then(|mut guard| guard.take());
        if let Some(worker) = worker
            && worker.join().is_err()
        {
            log::warn!("WebView2 input fallback worker panicked");
        }
        if let Ok(mut commands) = self.commands.lock() {
            *commands = None;
        }
    }

    /// Send a command, dropping it if the worker is gone.
    fn send(&self, command: Command) {
        let Ok(commands) = self.commands.lock() else {
            return;
        };
        let Some(commands) = commands.as_ref() else {
            return;
        };
        if let Err(error) = commands.send(command) {
            log::debug!("WebView2 input fallback command was not delivered: {error}");
        }
    }
}

/// Run the fallback event loop on its own thread.
#[cfg(windows)]
fn run_worker<O: Output>(receiver: &Receiver<Command>, config: FallbackConfig, mut output: O) {
    let mut state = FallbackState::new(config);
    loop {
        let now = Instant::now();
        let timeout = state
            .next_deadline()
            .map(|deadline| deadline.saturating_duration_since(now));
        let command = if let Some(timeout) = timeout {
            match receiver.recv_timeout(timeout) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    state.cancel(Instant::now(), &mut output);
                    return;
                }
            }
        } else {
            let Ok(command) = receiver.recv() else {
                state.cancel(Instant::now(), &mut output);
                return;
            };
            Some(command)
        };
        let now = Instant::now();
        match command {
            Some(Command::Key { code, down, repeat }) => {
                state.key(&code, down, repeat, now, &mut output);
            }
            Some(Command::FocusLost) => {
                log::info!("webview fallback cancelled by settings focus loss");
                state.cancel(now, &mut output);
            }
            Some(Command::SetConfig(config)) => {
                state.set_config(config, now, &mut output);
            }
            Some(Command::Shutdown) => {
                state.cancel(now, &mut output);
                return;
            }
            None => {
                state.tick(now, &mut output);
            }
        }
    }
}

/// Windows output adapter for the fallback worker.
#[cfg(windows)]
struct WindowsOutput {
    layer: Arc<AtomicBool>,
    release_requested: Arc<AtomicBool>,
}

#[cfg(windows)]
impl Output for WindowsOutput {
    fn set_layer(&mut self, active: bool) {
        self.layer.store(active, Ordering::Release);
    }

    fn press_mouse(&mut self, button: MouseButton) {
        let button = match button {
            MouseButton::Left => etp_ffi::webview::MouseButton::Left,
            MouseButton::Middle => etp_ffi::webview::MouseButton::Middle,
            MouseButton::Right => etp_ffi::webview::MouseButton::Right,
        };
        if let Err(error) = etp_ffi::webview::press_mouse(button) {
            log::error!("webview fallback could not press {button:?}: {error}");
        }
    }

    fn release_mouse(&mut self, button: MouseButton) {
        let button = match button {
            MouseButton::Left => etp_ffi::webview::MouseButton::Left,
            MouseButton::Middle => etp_ffi::webview::MouseButton::Middle,
            MouseButton::Right => etp_ffi::webview::MouseButton::Right,
        };
        if let Err(error) = etp_ffi::webview::release_mouse(button) {
            log::error!("webview fallback could not release {button:?}: {error}");
        }
    }

    fn tap_capslock(&mut self) {
        if let Err(error) = etp_ffi::webview::tap_capslock() {
            log::error!("webview fallback could not restore the CapsLock toggle: {error}");
        }
    }

    fn request_release(&mut self) {
        self.release_requested.store(true, Ordering::Release);
    }
}

/// Spawn the Windows fallback worker with the real output adapter.
#[cfg(windows)]
pub(crate) fn spawn_windows(
    config: FallbackConfig,
    layer: Arc<AtomicBool>,
    release_requested: Arc<AtomicBool>,
) -> FallbackHandle {
    FallbackHandle::spawn(
        config,
        WindowsOutput {
            layer,
            release_requested,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{FallbackConfig, FallbackState, MouseButton, Output};
    use crate::config::AppConfig;
    use std::time::{Duration, Instant};

    #[derive(Debug, PartialEq, Eq)]
    enum Action {
        Layer(bool),
        Press(MouseButton),
        Release(MouseButton),
        CapsTap,
        ReleaseRequest,
    }

    #[derive(Default)]
    struct RecordingOutput {
        actions: Vec<Action>,
    }

    impl Output for RecordingOutput {
        fn set_layer(&mut self, active: bool) {
            self.actions.push(Action::Layer(active));
        }

        fn press_mouse(&mut self, button: MouseButton) {
            self.actions.push(Action::Press(button));
        }

        fn release_mouse(&mut self, button: MouseButton) {
            self.actions.push(Action::Release(button));
        }

        fn tap_capslock(&mut self) {
            self.actions.push(Action::CapsTap);
        }

        fn request_release(&mut self) {
            self.actions.push(Action::ReleaseRequest);
        }
    }

    fn config(enabled: bool) -> FallbackConfig {
        FallbackConfig {
            feature_enabled: enabled,
            hold_delay: Duration::from_millis(200),
            left_click_key: "KeyQ".to_owned(),
            middle_click_key: "KeyW".to_owned(),
            right_click_key: "KeyE".to_owned(),
        }
    }

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn config_snapshot_matches_the_backend_settings() {
        let config = AppConfig {
            hold_delay_ms: 350,
            left_click_key: "KeyA".to_owned(),
            middle_click_key: "KeyS".to_owned(),
            right_click_key: "KeyD".to_owned(),
            ..AppConfig::default()
        };
        let snapshot = FallbackConfig::from_config(&config);
        assert_eq!(snapshot.hold_delay, Duration::from_millis(350));
        assert_eq!(snapshot.left_click_key, "KeyA");
        assert_eq!(snapshot.middle_click_key, "KeyS");
        assert_eq!(snapshot.right_click_key, "KeyD");
        assert!(snapshot.feature_enabled);
    }

    #[test]
    fn tap_toggles_nothing_in_the_fallback() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.tick(at(base, 199), &mut output);
        state.key("CapsLock", false, false, at(base, 100), &mut output);
        state.tick(at(base, 300), &mut output);
        assert_eq!(output.actions, []);
    }

    #[test]
    fn hold_enters_the_layer_and_restores_capslock_on_release() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        assert!(state.next_deadline().is_some());
        state.tick(at(base, 199), &mut output);
        assert_eq!(output.actions, []);
        state.tick(at(base, 200), &mut output);
        assert!(state.next_deadline().is_none());
        assert_eq!(output.actions, [Action::Layer(true)]);
        state.key("CapsLock", false, false, at(base, 400), &mut output);
        assert_eq!(
            output.actions,
            [Action::Layer(true), Action::Layer(false), Action::CapsTap]
        );

        output.actions.clear();
        state.key("CapsLock", true, false, at(base, 420), &mut output);
        state.key("CapsLock", false, false, at(base, 430), &mut output);
        assert!(output.actions.is_empty(), "synthetic undo tap is ignored");
    }

    #[test]
    fn click_key_enters_the_layer_before_the_hold_delay() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.key("KeyQ", true, false, at(base, 50), &mut output);
        state.key("KeyQ", true, true, at(base, 60), &mut output);
        state.key("KeyQ", false, false, at(base, 70), &mut output);
        state.key("CapsLock", false, false, at(base, 90), &mut output);
        assert_eq!(
            output.actions,
            [
                Action::Layer(true),
                Action::Press(MouseButton::Left),
                Action::Release(MouseButton::Left),
                Action::Layer(false),
                Action::CapsTap,
            ]
        );
    }

    #[test]
    fn focus_loss_releases_buttons_and_restores_capslock() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.tick(at(base, 200), &mut output);
        state.key("KeyW", true, false, at(base, 210), &mut output);
        state.cancel(at(base, 300), &mut output);
        assert_eq!(
            output.actions,
            [
                Action::Layer(true),
                Action::Press(MouseButton::Middle),
                Action::Release(MouseButton::Middle),
                Action::Layer(false),
                Action::CapsTap,
            ]
        );
        state.tick(at(base, 500), &mut output);
        assert_eq!(output.actions.len(), 5);
    }

    #[test]
    fn focus_loss_before_the_hold_delay_leaves_a_tap_alone() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.cancel(at(base, 100), &mut output);
        state.tick(at(base, 300), &mut output);
        assert_eq!(output.actions, []);
    }

    #[test]
    fn disabled_feature_cancels_an_active_hold() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.tick(at(base, 200), &mut output);
        state.set_config(config(false), at(base, 250), &mut output);
        assert_eq!(
            output.actions,
            [Action::Layer(true), Action::Layer(false), Action::CapsTap]
        );
        state.key("CapsLock", false, false, at(base, 260), &mut output);
        assert_eq!(output.actions.len(), 3);
    }

    #[test]
    fn disabled_feature_ignores_all_keys() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(false));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.tick(at(base, 300), &mut output);
        state.key("KeyQ", true, false, at(base, 310), &mut output);
        state.key("CapsLock", false, false, at(base, 320), &mut output);
        assert_eq!(output.actions, []);
    }

    #[test]
    fn changing_bindings_releases_a_held_mouse_button() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.tick(at(base, 200), &mut output);
        state.key("KeyQ", true, false, at(base, 210), &mut output);
        let mut next = config(true);
        next.left_click_key = "KeyA".to_owned();
        state.set_config(next, at(base, 250), &mut output);
        assert_eq!(
            output.actions,
            [
                Action::Layer(true),
                Action::Press(MouseButton::Left),
                Action::Release(MouseButton::Left),
            ]
        );
    }

    #[test]
    fn caps_release_without_a_local_press_requests_a_layer_release() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", false, false, at(base, 0), &mut output);
        assert_eq!(output.actions, [Action::ReleaseRequest]);
    }
}
