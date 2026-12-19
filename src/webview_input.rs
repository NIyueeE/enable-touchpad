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
/// How often the worker checks for a physical `CapsLock` release while the
/// layer has been handed off to the global hook.
#[cfg(windows)]
const HANDOFF_POLL_INTERVAL: Duration = Duration::from_millis(20);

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
    /// Switch kanata's default layer for a held fallback layer that outlived
    /// the settings focus.
    fn set_handoff(&mut self, active: bool);
    /// Number of physical `CapsLock` key-up events observed by the hook.
    fn capslock_keyup_count(&self) -> u64;
    /// Number of physical key-up events observed for the DOM key `code`.
    fn keyup_count(&self, code: &str) -> u64;
    /// Swallow physical key-down/auto-repeat events for `code` until its next
    /// physical key-up during a handoff.
    fn set_key_swallow(&mut self, code: &str, swallow: bool);
    /// Last effective mouse-layer state seen by the watchdog.
    fn layer_active(&self) -> bool;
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
    pressed_codes: [Option<String>; 3],
    pressed_keyups: [u64; 3],
    ignore_caps_events: u8,
    ignore_caps_deadline: Option<Instant>,
    handoff: bool,
    handoff_keyups: u64,
    capslock_ups_at_press: u64,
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
            pressed_codes: [None, None, None],
            pressed_keyups: [0; 3],
            ignore_caps_events: 0,
            ignore_caps_deadline: None,
            handoff: false,
            handoff_keyups: 0,
            capslock_ups_at_press: 0,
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
    pub(crate) fn set_config(&mut self, config: FallbackConfig, output: &mut impl Output) {
        let bindings_changed = self.config.click_bindings_changed(&config);
        self.config = config;
        if bindings_changed {
            self.release_all(output);
        }
        if !self.config.feature_enabled {
            self.cancel(output);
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
            if self.ignore_caps_events > 0 {
                if self
                    .ignore_caps_deadline
                    .is_some_and(|deadline| now < deadline)
                {
                    self.ignore_caps_events -= 1;
                    if self.ignore_caps_events == 0 {
                        self.ignore_caps_deadline = None;
                    }
                    return;
                }
                self.ignore_caps_events = 0;
                self.ignore_caps_deadline = None;
            }
            if down {
                if repeat || self.caps_down {
                    return;
                }
                self.caps_down = true;
                self.capslock_ups_at_press = output.capslock_keyup_count();
                self.hold_deadline = Some(now + self.config.hold_delay);
                log::info!(
                    "webview fallback CapsLock down; hold delay {} ms",
                    self.config.hold_delay.as_millis()
                );
            } else {
                if !self.caps_down {
                    if !self.layer_active {
                        self.release_all(output);
                        log::info!(
                            "webview fallback CapsLock up without a local hold; requesting layer release"
                        );
                        output.request_release();
                    }
                    return;
                }
                self.finish_capslock(output);
            }
            return;
        }

        let Some(button) = self.config.click_button(code) else {
            return;
        };
        let index = mouse_index(button);
        if down {
            if repeat || self.pressed[index] {
                return;
            }
            if !self.caps_down && !self.layer_active && !output.layer_active() {
                return;
            }
            if self.caps_down && !self.layer_active {
                self.enter_layer(now, output, "click key while CapsLock is held");
            }
            self.pressed[index] = true;
            self.pressed_codes[index] = Some(code.to_owned());
            self.pressed_keyups[index] = output.keyup_count(code);
            if self.handoff {
                output.set_key_swallow(code, true);
            }
            output.press_mouse(button);
            log::info!("webview fallback mouse button {button:?} down (key {code})");
        } else if self.pressed[index] {
            self.pressed[index] = false;
            self.pressed_codes[index] = None;
            self.pressed_keyups[index] = 0;
            if self.handoff {
                output.set_key_swallow(code, false);
            }
            output.release_mouse(button);
            log::info!("webview fallback mouse button {button:?} up (key {code})");
        }
    }

    /// Advance deadlines; called when no command arrived before the timer.
    pub(crate) fn tick(&mut self, now: Instant, output: &mut impl Output) {
        if self
            .ignore_caps_deadline
            .is_some_and(|deadline| now >= deadline)
        {
            self.ignore_caps_events = 0;
            self.ignore_caps_deadline = None;
        }
        if self.caps_down
            && !self.layer_active
            && self.hold_deadline.is_some_and(|deadline| now >= deadline)
        {
            self.enter_layer(now, output, "hold delay elapsed");
        }
    }

    /// End a fallback hold because the feature was disabled or the app is
    /// shutting down.
    pub(crate) fn cancel(&mut self, output: &mut impl Output) {
        let had_layer = self.layer_active;
        self.release_all(output);
        if had_layer {
            self.layer_active = false;
            if self.handoff {
                self.handoff = false;
                self.handoff_keyups = 0;
                output.set_handoff(false);
            }
            output.set_layer(false);
            log::info!("webview fallback mouse layer active=false (cancelled)");
        }
        if self.caps_down {
            log::info!("webview fallback CapsLock hold cancelled");
        }
        self.caps_down = false;
        self.hold_deadline = None;
        self.ignore_caps_events = 0;
        self.ignore_caps_deadline = None;
        self.capslock_ups_at_press = 0;
    }

    /// Finish a `CapsLock` press: a tap is left alone, a hold ends the layer.
    fn finish_capslock(&mut self, output: &mut impl Output) {
        if !self.caps_down {
            return;
        }
        if self.handoff {
            self.finish_handoff(output);
            log::info!("webview fallback CapsLock up; mouse layer inactive");
            return;
        }
        self.caps_down = false;
        self.capslock_ups_at_press = 0;
        self.hold_deadline = None;
        if self.layer_active {
            self.release_all(output);
            self.layer_active = false;
            output.set_layer(false);
            log::info!("webview fallback CapsLock up; mouse layer inactive");
        } else {
            log::info!("webview fallback CapsLock tap completed");
        }
    }

    /// Undo the native `CapsLock` toggle made by a held key as soon as the
    /// layer opens, and ignore the page echo of the injected toggle.
    fn restore_capslock(&mut self, now: Instant, output: &mut impl Output) {
        self.ignore_caps_events = 2;
        self.ignore_caps_deadline = Some(now + SYNTHETIC_CAPS_IGNORE);
        output.tap_capslock();
        log::info!("webview fallback restored the CapsLock toggle");
    }

    /// Whether a held fallback layer can hand off to the global hook path.
    pub(crate) fn can_handoff(&self) -> bool {
        self.caps_down && self.layer_active && !self.handoff
    }

    /// Whether the fallback is managing any key or layer state.
    pub(crate) fn is_active(&self) -> bool {
        self.caps_down
            || self.layer_active
            || self.handoff
            || self.pressed.iter().any(|pressed| *pressed)
    }

    /// Hand the still-held layer to kanata's global hook path after the
    /// settings window loses focus.
    pub(crate) fn start_handoff(&mut self, output: &mut impl Output) {
        if !self.can_handoff() {
            return;
        }
        if output.capslock_keyup_count() != self.capslock_ups_at_press {
            self.release_all(output);
            self.caps_down = false;
            self.layer_active = false;
            self.hold_deadline = None;
            self.ignore_caps_events = 0;
            self.ignore_caps_deadline = None;
            self.capslock_ups_at_press = 0;
            output.set_layer(false);
            log::info!("webview fallback CapsLock release already observed; ending layer");
            return;
        }
        for code in self.pressed_codes.iter().flatten() {
            output.set_key_swallow(code, true);
        }
        self.handoff_keyups = self.capslock_ups_at_press;
        self.handoff = true;
        self.ignore_caps_events = 0;
        self.ignore_caps_deadline = None;
        output.set_handoff(true);
        log::info!("webview fallback handed off the held layer to the global hook");
    }

    /// Poll physical key-up observations during a handoff: release each
    /// fallback-held mouse button when its key is let go, and end the handoff
    /// when `CapsLock` is released.
    pub(crate) fn poll_handoff(&mut self, output: &mut impl Output) {
        if !self.handoff {
            return;
        }
        if output.capslock_keyup_count() != self.handoff_keyups {
            self.finish_handoff(output);
            return;
        }
        for (index, button) in BUTTONS.into_iter().enumerate() {
            if !self.pressed[index] {
                continue;
            }
            let Some(code) = self.pressed_codes[index].clone() else {
                continue;
            };
            if output.keyup_count(&code) != self.pressed_keyups[index] {
                self.pressed[index] = false;
                self.pressed_codes[index] = None;
                self.pressed_keyups[index] = 0;
                output.set_key_swallow(&code, false);
                output.release_mouse(button);
                log::info!(
                    "webview fallback released handed-off mouse button {button:?} (key {code})"
                );
            }
        }
    }

    /// Whether the worker should poll for a physical `CapsLock` release.
    pub(crate) fn handoff_active(&self) -> bool {
        self.handoff
    }

    /// Finish a handoff after the hook observed the physical `CapsLock`
    /// release.
    pub(crate) fn finish_handoff(&mut self, output: &mut impl Output) {
        if !self.handoff {
            return;
        }
        self.release_all(output);
        self.handoff = false;
        self.handoff_keyups = 0;
        self.caps_down = false;
        self.layer_active = false;
        self.capslock_ups_at_press = 0;
        self.hold_deadline = None;
        self.ignore_caps_events = 0;
        self.ignore_caps_deadline = None;
        output.set_handoff(false);
        output.set_layer(false);
        log::info!("webview fallback handoff ended; mouse layer inactive");
    }

    /// Enter the fallback mouse layer and report it.
    fn enter_layer(&mut self, now: Instant, output: &mut impl Output, reason: &str) {
        self.hold_deadline = None;
        if self.layer_active {
            return;
        }
        self.layer_active = true;
        output.set_layer(true);
        self.restore_capslock(now, output);
        log::info!("webview fallback mouse layer active=true ({reason})");
    }

    /// Release all pressed mouse buttons.
    fn release_all(&mut self, output: &mut impl Output) {
        for (index, button) in BUTTONS.into_iter().enumerate() {
            if self.pressed[index] {
                self.pressed[index] = false;
                if let Some(code) = self.pressed_codes[index].take()
                    && self.handoff
                {
                    output.set_key_swallow(&code, false);
                }
                self.pressed_keyups[index] = 0;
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
        let timeout = if state.handoff_active() {
            Some(timeout.map_or(HANDOFF_POLL_INTERVAL, |timeout| {
                timeout.min(HANDOFF_POLL_INTERVAL)
            }))
        } else {
            timeout
        };
        let command = if let Some(timeout) = timeout {
            match receiver.recv_timeout(timeout) {
                Ok(command) => Some(command),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => {
                    state.cancel(&mut output);
                    return;
                }
            }
        } else {
            let Ok(command) = receiver.recv() else {
                state.cancel(&mut output);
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
                if !state.handoff_active() {
                    if state.can_handoff() {
                        state.start_handoff(&mut output);
                    } else if state.is_active() {
                        log::info!("webview fallback cancelled by settings focus loss");
                        state.cancel(&mut output);
                    }
                }
            }
            Some(Command::SetConfig(config)) => {
                state.set_config(config, &mut output);
            }
            Some(Command::Shutdown) => {
                state.cancel(&mut output);
                return;
            }
            None => {
                state.tick(now, &mut output);
            }
        }
        state.poll_handoff(&mut output);
    }
}

/// Windows output adapter for the fallback worker.
#[cfg(windows)]
struct WindowsOutput {
    layer: Arc<AtomicBool>,
    release_requested: Arc<AtomicBool>,
    handoff: Arc<AtomicBool>,
    effective_layer: Arc<AtomicBool>,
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

    fn set_handoff(&mut self, active: bool) {
        self.handoff.store(active, Ordering::Release);
    }

    fn capslock_keyup_count(&self) -> u64 {
        etp_ffi::exit_guard::capslock_keyup_count()
    }

    fn keyup_count(&self, code: &str) -> u64 {
        crate::keys::code_to_vk(code).map_or(0, etp_ffi::exit_guard::keyup_count)
    }

    fn set_key_swallow(&mut self, code: &str, swallow: bool) {
        if let Some(vk) = crate::keys::code_to_vk(code) {
            etp_ffi::exit_guard::set_swallow_keydown(vk, swallow);
        }
    }

    fn layer_active(&self) -> bool {
        self.effective_layer.load(Ordering::Acquire)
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
    handoff: Arc<AtomicBool>,
    effective_layer: Arc<AtomicBool>,
) -> FallbackHandle {
    FallbackHandle::spawn(
        config,
        WindowsOutput {
            layer,
            release_requested,
            handoff,
            effective_layer,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{FallbackConfig, FallbackState, MouseButton, Output};
    use crate::config::AppConfig;
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    #[derive(Debug, PartialEq, Eq)]
    enum Action {
        Layer(bool),
        Press(MouseButton),
        Release(MouseButton),
        CapsTap,
        Handoff(bool),
        Swallow(String, bool),
        ReleaseRequest,
    }

    #[derive(Default)]
    struct RecordingOutput {
        actions: Vec<Action>,
        capslock_keyups: u64,
        keyups: HashMap<String, u64>,
        effective_layer_active: bool,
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

        fn set_handoff(&mut self, active: bool) {
            self.actions.push(Action::Handoff(active));
        }

        fn capslock_keyup_count(&self) -> u64 {
            self.capslock_keyups
        }

        fn keyup_count(&self, code: &str) -> u64 {
            self.keyups.get(code).copied().unwrap_or(0)
        }

        fn set_key_swallow(&mut self, code: &str, swallow: bool) {
            self.actions.push(Action::Swallow(code.to_owned(), swallow));
        }

        fn layer_active(&self) -> bool {
            self.effective_layer_active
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
    fn hold_enters_the_layer_and_restores_capslock_on_entry() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        assert!(state.next_deadline().is_some());
        state.tick(at(base, 199), &mut output);
        assert_eq!(output.actions, []);
        state.tick(at(base, 200), &mut output);
        assert!(state.next_deadline().is_none());
        assert_eq!(output.actions, [Action::Layer(true), Action::CapsTap]);

        state.key("CapsLock", true, false, at(base, 210), &mut output);
        state.key("CapsLock", false, false, at(base, 220), &mut output);
        assert_eq!(output.actions, [Action::Layer(true), Action::CapsTap]);

        state.key("CapsLock", false, false, at(base, 400), &mut output);
        assert_eq!(
            output.actions,
            [Action::Layer(true), Action::CapsTap, Action::Layer(false),]
        );
    }

    #[test]
    fn click_key_enters_the_layer_before_the_hold_delay() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.key("KeyQ", true, false, at(base, 50), &mut output);
        state.key("CapsLock", true, false, at(base, 51), &mut output);
        state.key("CapsLock", false, false, at(base, 52), &mut output);
        state.key("KeyQ", true, true, at(base, 60), &mut output);
        state.key("KeyQ", false, false, at(base, 70), &mut output);
        state.key("CapsLock", false, false, at(base, 90), &mut output);
        assert_eq!(
            output.actions,
            [
                Action::Layer(true),
                Action::CapsTap,
                Action::Press(MouseButton::Left),
                Action::Release(MouseButton::Left),
                Action::Layer(false),
            ]
        );
    }

    #[test]
    fn focus_loss_hands_off_an_active_hold() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.tick(at(base, 200), &mut output);
        state.key("CapsLock", true, false, at(base, 201), &mut output);
        state.key("CapsLock", false, false, at(base, 202), &mut output);
        state.key("KeyW", true, false, at(base, 210), &mut output);
        assert!(state.can_handoff());
        state.start_handoff(&mut output);
        assert!(state.handoff_active());
        assert_eq!(
            output.actions,
            [
                Action::Layer(true),
                Action::CapsTap,
                Action::Press(MouseButton::Middle),
                Action::Swallow("KeyW".to_owned(), true),
                Action::Handoff(true),
            ]
        );
        state.finish_handoff(&mut output);
        assert_eq!(
            output.actions,
            [
                Action::Layer(true),
                Action::CapsTap,
                Action::Press(MouseButton::Middle),
                Action::Swallow("KeyW".to_owned(), true),
                Action::Handoff(true),
                Action::Swallow("KeyW".to_owned(), false),
                Action::Release(MouseButton::Middle),
                Action::Handoff(false),
                Action::Layer(false),
            ]
        );
        state.tick(at(base, 500), &mut output);
        assert!(!state.handoff_active());
    }

    #[test]
    fn handoff_ends_when_the_hook_already_saw_the_release() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.tick(at(base, 200), &mut output);
        output.capslock_keyups = 1;
        state.start_handoff(&mut output);
        assert!(!state.handoff_active());
        assert!(!state.is_active());
        assert_eq!(
            output.actions,
            [Action::Layer(true), Action::CapsTap, Action::Layer(false)]
        );
    }

    #[test]
    fn focus_loss_before_the_hold_delay_leaves_a_tap_alone() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        assert!(state.is_active());
        state.cancel(&mut output);
        assert!(!state.is_active());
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
        state.set_config(config(false), &mut output);
        assert_eq!(
            output.actions,
            [Action::Layer(true), Action::CapsTap, Action::Layer(false)]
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
        state.set_config(next, &mut output);
        assert_eq!(
            output.actions,
            [
                Action::Layer(true),
                Action::CapsTap,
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

    #[test]
    fn handoff_keeps_a_held_button_until_its_key_is_released() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, at(base, 0), &mut output);
        state.tick(at(base, 200), &mut output);
        state.key("KeyQ", true, false, at(base, 210), &mut output);
        output.actions.clear();
        state.start_handoff(&mut output);
        assert_eq!(
            output.actions,
            [
                Action::Swallow("KeyQ".to_owned(), true),
                Action::Handoff(true),
            ]
        );
        output.actions.clear();
        output.keyups.insert("KeyQ".to_owned(), 1);
        state.poll_handoff(&mut output);
        assert_eq!(
            output.actions,
            [
                Action::Swallow("KeyQ".to_owned(), false),
                Action::Release(MouseButton::Left),
            ]
        );
        assert!(state.handoff_active());

        output.actions.clear();
        output.capslock_keyups = 1;
        state.poll_handoff(&mut output);
        assert!(!state.handoff_active());
        assert_eq!(
            output.actions,
            [Action::Handoff(false), Action::Layer(false)]
        );
    }

    #[test]
    fn external_kanata_layer_clicks_use_page_fallback_buttons() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput {
            effective_layer_active: true,
            ..RecordingOutput::default()
        };
        state.key("KeyQ", true, false, at(base, 0), &mut output);
        state.key("KeyQ", false, false, at(base, 30), &mut output);
        assert_eq!(
            output.actions,
            [
                Action::Press(MouseButton::Left),
                Action::Release(MouseButton::Left),
            ]
        );
        assert!(!state.is_active());

        output.actions.clear();
        output.effective_layer_active = false;
        state.key("KeyQ", true, false, at(base, 40), &mut output);
        assert_eq!(output.actions, []);
    }

    #[test]
    fn focus_loss_releases_an_external_layer_button_without_turning_off_the_layer() {
        let base = Instant::now();
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput {
            effective_layer_active: true,
            ..RecordingOutput::default()
        };
        state.key("KeyQ", true, false, at(base, 0), &mut output);
        assert!(state.is_active());
        output.actions.clear();
        state.cancel(&mut output);
        assert_eq!(output.actions, [Action::Release(MouseButton::Left)]);
    }
}
