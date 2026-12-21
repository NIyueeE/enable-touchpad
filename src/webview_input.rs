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
use crate::webview_trace::{TRACE_SCHEMA_VERSION, TraceSink};
use crate::webview_trace::{TraceEffect, TraceMouseButton};
use serde::Serialize;
#[cfg(windows)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(windows)]
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
#[cfg(windows)]
use std::sync::{Arc, Mutex};
#[cfg(windows)]
use std::thread::{self, JoinHandle};
#[cfg(windows)]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// DOM key code for the fixed hold key.
const CAPSLOCK_CODE: &str = "CapsLock";

/// How long page events from an injected `CapsLock` restore toggle are ignored.
const SYNTHETIC_CAPS_IGNORE_MS: u64 = 150;
/// How often the worker checks for a physical `CapsLock` release while the
/// layer has been handed off to the global hook.
const HANDOFF_POLL_INTERVAL_MS: u64 = 20;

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
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct FallbackConfig {
    /// Whether the tray's master switch is on.
    feature_enabled: bool,
    /// How long `CapsLock` must be held before the layer opens.
    hold_delay_ms: u64,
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
            hold_delay_ms: u64::from(config.hold_delay_ms),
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
    fn capslock_keyup_count(&mut self) -> u64;
    /// Number of physical key-up events observed for the DOM key `code`.
    fn keyup_count(&mut self, code: &str) -> u64;
    /// Swallow physical key-down/auto-repeat events for `code` until its next
    /// physical key-up during a handoff.
    fn set_key_swallow(&mut self, code: &str, swallow: bool);
    /// Last effective mouse-layer state seen by the watchdog.
    fn layer_active(&mut self) -> bool;
    /// Ask the layer supervisor to release a mouse layer when the page saw a
    /// `CapsLock` release without a local hold start.
    fn request_release(&mut self);
}

/// One logical event delivered to the synchronous fallback state machine.
#[derive(Debug)]
pub(crate) enum FallbackEvent<'a> {
    /// A key event forwarded by the focused settings page.
    Key {
        /// DOM key code.
        code: &'a str,
        /// Whether the event is a key-down (or auto-repeat).
        down: bool,
        /// Whether the event is an OS auto-repeat.
        repeat: bool,
    },
    /// The settings window lost focus.
    FocusLost,
    /// The persisted settings or master switch changed.
    SetConfig(FallbackConfig),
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
    hold_deadline: Option<u64>,
    layer_active: bool,
    pressed: [bool; 3],
    pressed_codes: [Option<String>; 3],
    pressed_keyups: [u64; 3],
    ignore_caps_events: u8,
    ignore_caps_deadline: Option<u64>,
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
    pub(crate) fn next_deadline(&self) -> Option<u64> {
        if self.caps_down && !self.layer_active {
            self.hold_deadline
        } else {
            None
        }
    }

    /// The next time the worker must wake to advance time or poll a handoff.
    pub(crate) fn next_wake_ms(&self, now_ms: u64) -> Option<u64> {
        let deadline = self.next_deadline();
        if !self.handoff {
            return deadline;
        }
        let poll = now_ms.saturating_add(HANDOFF_POLL_INTERVAL_MS);
        Some(deadline.map_or(poll, |deadline| deadline.min(poll)))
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
        now_ms: u64,
        output: &mut impl Output,
    ) {
        if !self.config.feature_enabled {
            return;
        }
        if code == CAPSLOCK_CODE {
            if self.ignore_caps_events > 0 {
                if self
                    .ignore_caps_deadline
                    .is_some_and(|deadline| now_ms < deadline)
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
                self.hold_deadline = Some(now_ms.saturating_add(self.config.hold_delay_ms));
                log::info!(
                    "webview fallback CapsLock down; hold delay {} ms",
                    self.config.hold_delay_ms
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
                self.enter_layer(now_ms, output, "click key while CapsLock is held");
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
    pub(crate) fn tick(&mut self, now_ms: u64, output: &mut impl Output) {
        if self
            .ignore_caps_deadline
            .is_some_and(|deadline| now_ms >= deadline)
        {
            self.ignore_caps_events = 0;
            self.ignore_caps_deadline = None;
        }
        if self.caps_down
            && !self.layer_active
            && self
                .hold_deadline
                .is_some_and(|deadline| now_ms >= deadline)
        {
            self.enter_layer(now_ms, output, "hold delay elapsed");
        }
    }

    /// Apply one page/focus/config event and perform the handoff poll that
    /// follows every worker wake.
    pub(crate) fn handle_event(
        &mut self,
        event: FallbackEvent<'_>,
        now_ms: u64,
        output: &mut impl Output,
    ) {
        match event {
            FallbackEvent::Key { code, down, repeat } => {
                self.key(code, down, repeat, now_ms, output);
            }
            FallbackEvent::FocusLost => {
                if !self.handoff_active() {
                    if self.can_handoff() {
                        self.start_handoff(output);
                    } else if self.is_active() {
                        log::info!("webview fallback cancelled by settings focus loss");
                        self.cancel(output);
                    }
                }
            }
            FallbackEvent::SetConfig(config) => self.set_config(config, output),
        }
        self.poll_handoff(output);
    }

    /// Advance timers and perform the handoff poll that follows a timeout.
    pub(crate) fn advance(&mut self, now_ms: u64, output: &mut impl Output) {
        self.tick(now_ms, output);
        self.poll_handoff(output);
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
    fn restore_capslock(&mut self, now_ms: u64, output: &mut impl Output) {
        self.ignore_caps_events = 2;
        self.ignore_caps_deadline = Some(now_ms.saturating_add(SYNTHETIC_CAPS_IGNORE_MS));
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
    fn enter_layer(&mut self, now_ms: u64, output: &mut impl Output, reason: &str) {
        self.hold_deadline = None;
        if self.layer_active {
            return;
        }
        self.layer_active = true;
        output.set_layer(true);
        self.restore_capslock(now_ms, output);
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

/// Serialize a mouse button for the structured trace.
fn trace_button(button: MouseButton) -> TraceMouseButton {
    match button {
        MouseButton::Left => TraceMouseButton::Left,
        MouseButton::Middle => TraceMouseButton::Middle,
        MouseButton::Right => TraceMouseButton::Right,
    }
}

/// Complete fallback state captured on both sides of one worker wake.
#[derive(Debug, Clone, Serialize)]
struct TraceState {
    config: FallbackConfig,
    caps_down: bool,
    hold_deadline_ms: Option<u64>,
    layer_active: bool,
    pressed: [bool; 3],
    pressed_codes: [Option<String>; 3],
    pressed_keyups: [u64; 3],
    ignore_caps_events: u8,
    ignore_caps_deadline_ms: Option<u64>,
    handoff: bool,
    handoff_keyups: u64,
    capslock_ups_at_press: u64,
}

impl TraceState {
    /// Snapshot the state with absolute worker-session timestamps.
    fn capture(state: &FallbackState) -> Self {
        Self {
            config: state.config.clone(),
            caps_down: state.caps_down,
            hold_deadline_ms: state.hold_deadline,
            layer_active: state.layer_active,
            pressed: state.pressed,
            pressed_codes: state.pressed_codes.clone(),
            pressed_keyups: state.pressed_keyups,
            ignore_caps_events: state.ignore_caps_events,
            ignore_caps_deadline_ms: state.ignore_caps_deadline,
            handoff: state.handoff,
            handoff_keyups: state.handoff_keyups,
            capslock_ups_at_press: state.capslock_ups_at_press,
        }
    }
}

/// What woke the worker for one trace record.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum TraceTrigger {
    /// A page key event.
    Key {
        /// DOM key code.
        code: String,
        /// Whether the event was a key-down or repeat.
        down: bool,
        /// Whether the event was an OS auto-repeat.
        repeat: bool,
    },
    /// The settings window lost focus.
    FocusLost,
    /// Settings or the master switch changed.
    SetConfig {
        /// The complete new fallback snapshot.
        config: FallbackConfig,
    },
    /// A timer or handoff poll expired on an empty channel.
    Timeout,
    /// The worker received its shutdown command.
    Shutdown,
    /// The command channel closed without a shutdown command.
    ChannelClosed,
}

/// First trace line of a worker session.
#[derive(Debug, Serialize)]
struct TraceSession<'a> {
    v: u8,
    kind: &'static str,
    pid: u32,
    started_unix_ms: u64,
    config: &'a FallbackConfig,
    handoff_poll_ms: u64,
    synthetic_caps_ignore_ms: u64,
}

/// One worker wake with exact reads, actions, and before/after state.
#[derive(Debug, Serialize)]
struct TraceWake<'a> {
    v: u8,
    kind: &'static str,
    t_ms: u64,
    trigger: &'a TraceTrigger,
    before: &'a TraceState,
    effects: &'a [TraceEffect],
    after: &'a TraceState,
}

/// Output wrapper that records reads and effects in execution order.
#[derive(Debug)]
struct TracingOutput<O> {
    inner: O,
    effects: Vec<TraceEffect>,
}

impl<O: Output> TracingOutput<O> {
    /// Wrap an output adapter.
    fn new(inner: O) -> Self {
        Self {
            inner,
            effects: Vec::new(),
        }
    }

    /// Effects recorded since the last clear.
    fn effects(&self) -> &[TraceEffect] {
        &self.effects
    }

    /// Start the next wake with an empty effect list.
    fn clear_effects(&mut self) {
        self.effects.clear();
    }
}

impl<O: Output> Output for TracingOutput<O> {
    fn set_layer(&mut self, active: bool) {
        self.effects.push(TraceEffect::SetLayer { active });
        self.inner.set_layer(active);
    }

    fn press_mouse(&mut self, button: MouseButton) {
        self.effects.push(TraceEffect::PressMouse {
            button: trace_button(button),
        });
        self.inner.press_mouse(button);
    }

    fn release_mouse(&mut self, button: MouseButton) {
        self.effects.push(TraceEffect::ReleaseMouse {
            button: trace_button(button),
        });
        self.inner.release_mouse(button);
    }

    fn tap_capslock(&mut self) {
        self.effects.push(TraceEffect::TapCapslock);
        self.inner.tap_capslock();
    }

    fn set_handoff(&mut self, active: bool) {
        self.effects.push(TraceEffect::SetHandoff { active });
        self.inner.set_handoff(active);
    }

    fn capslock_keyup_count(&mut self) -> u64 {
        let count = self.inner.capslock_keyup_count();
        self.effects.push(TraceEffect::CapslockKeyup { count });
        count
    }

    fn keyup_count(&mut self, code: &str) -> u64 {
        let count = self.inner.keyup_count(code);
        self.effects.push(TraceEffect::Keyup {
            code: code.to_owned(),
            count,
        });
        count
    }

    fn set_key_swallow(&mut self, code: &str, swallow: bool) {
        self.effects.push(TraceEffect::SetSwallow {
            code: code.to_owned(),
            swallow,
        });
        self.inner.set_key_swallow(code, swallow);
    }

    fn layer_active(&mut self) -> bool {
        let active = self.inner.layer_active();
        self.effects.push(TraceEffect::LayerActive { active });
        active
    }

    fn request_release(&mut self) {
        self.effects.push(TraceEffect::RequestRelease);
        self.inner.request_release();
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
struct WorkerTrace {
    sink: Option<TraceSink>,
}

#[cfg(windows)]
impl WorkerTrace {
    /// Open the structured trace; failure leaves the worker fully functional.
    fn open() -> Self {
        let Some(path) = crate::logging::webview_trace_path() else {
            log::warn!("webview fallback trace disabled: no writable data directory");
            return Self { sink: None };
        };
        match TraceSink::open(path.clone()) {
            Ok(sink) => {
                log::info!("webview fallback structured trace: {}", path.display());
                Self { sink: Some(sink) }
            }
            Err(error) => {
                log::warn!(
                    "could not open webview fallback trace {}: {error}",
                    path.display()
                );
                Self { sink: None }
            }
        }
    }

    /// Record the start of this worker session.
    fn session(&mut self, config: &FallbackConfig, started_unix_ms: u64) {
        let record = TraceSession {
            v: TRACE_SCHEMA_VERSION,
            kind: "session",
            pid: std::process::id(),
            started_unix_ms,
            config,
            handoff_poll_ms: HANDOFF_POLL_INTERVAL_MS,
            synthetic_caps_ignore_ms: SYNTHETIC_CAPS_IGNORE_MS,
        };
        self.write(&record);
    }

    /// Record one wake with its exact observations and resulting state.
    fn wake(
        &mut self,
        now_ms: u64,
        trigger: &TraceTrigger,
        before: &TraceState,
        effects: &[TraceEffect],
        after: &TraceState,
    ) {
        let record = TraceWake {
            v: TRACE_SCHEMA_VERSION,
            kind: "wake",
            t_ms: now_ms,
            trigger,
            before,
            effects,
            after,
        };
        self.write(&record);
    }

    /// Append one record, disabling trace best-effort after the first error.
    fn write<T: Serialize>(&mut self, record: &T) {
        let Some(sink) = self.sink.as_mut() else {
            return;
        };
        if let Err(error) = sink.append(record) {
            log::warn!("webview fallback trace disabled after write failure: {error}");
            self.sink = None;
        }
    }
}

/// What woke one iteration of the worker.
#[cfg(windows)]
enum WorkerWake {
    Command(Command),
    Timeout,
    ChannelClosed,
}

/// Run the fallback event loop on its own thread.
#[cfg(windows)]
fn run_worker<O: Output>(receiver: &Receiver<Command>, config: FallbackConfig, output: O) {
    let started = Instant::now();
    let started_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
        });
    let mut trace = WorkerTrace::open();
    trace.session(&config, started_unix_ms);
    let mut output = TracingOutput::new(output);
    let mut state = FallbackState::new(config);
    loop {
        let now_ms = elapsed_ms(started);
        let timeout = state
            .next_wake_ms(now_ms)
            .map(|wake| Duration::from_millis(wake.saturating_sub(now_ms)));
        let wake = if let Some(timeout) = timeout {
            match receiver.recv_timeout(timeout) {
                Ok(command) => WorkerWake::Command(command),
                Err(RecvTimeoutError::Timeout) => WorkerWake::Timeout,
                Err(RecvTimeoutError::Disconnected) => WorkerWake::ChannelClosed,
            }
        } else {
            match receiver.recv() {
                Ok(command) => WorkerWake::Command(command),
                Err(_) => WorkerWake::ChannelClosed,
            }
        };
        let now_ms = elapsed_ms(started);
        let before = TraceState::capture(&state);
        let trigger = match &wake {
            WorkerWake::Command(Command::Key { code, down, repeat }) => TraceTrigger::Key {
                code: code.clone(),
                down: *down,
                repeat: *repeat,
            },
            WorkerWake::Command(Command::FocusLost) => TraceTrigger::FocusLost,
            WorkerWake::Command(Command::SetConfig(config)) => TraceTrigger::SetConfig {
                config: config.clone(),
            },
            WorkerWake::Command(Command::Shutdown) => TraceTrigger::Shutdown,
            WorkerWake::Timeout => TraceTrigger::Timeout,
            WorkerWake::ChannelClosed => TraceTrigger::ChannelClosed,
        };
        let mut stop = false;
        match wake {
            WorkerWake::Command(Command::Key { code, down, repeat }) => {
                state.handle_event(
                    FallbackEvent::Key {
                        code: &code,
                        down,
                        repeat,
                    },
                    now_ms,
                    &mut output,
                );
            }
            WorkerWake::Command(Command::FocusLost) => {
                state.handle_event(FallbackEvent::FocusLost, now_ms, &mut output);
            }
            WorkerWake::Command(Command::SetConfig(config)) => {
                state.handle_event(FallbackEvent::SetConfig(config), now_ms, &mut output);
            }
            WorkerWake::Timeout => {
                state.advance(now_ms, &mut output);
            }
            WorkerWake::Command(Command::Shutdown) | WorkerWake::ChannelClosed => {
                state.cancel(&mut output);
                stop = true;
            }
        }
        let after = TraceState::capture(&state);
        trace.wake(now_ms, &trigger, &before, output.effects(), &after);
        if stop {
            return;
        }
        output.clear_effects();
    }
}

/// Milliseconds elapsed since the worker started.
#[cfg(windows)]
fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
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

    fn capslock_keyup_count(&mut self) -> u64 {
        etp_ffi::exit_guard::capslock_keyup_count()
    }

    fn keyup_count(&mut self, code: &str) -> u64 {
        crate::keys::code_to_vk(code).map_or(0, etp_ffi::exit_guard::keyup_count)
    }

    fn set_key_swallow(&mut self, code: &str, swallow: bool) {
        if let Some(vk) = crate::keys::code_to_vk(code) {
            etp_ffi::exit_guard::set_swallow_keydown(vk, swallow);
        }
    }

    fn layer_active(&mut self) -> bool {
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
mod sim;

#[cfg(test)]
mod tests {
    use super::{
        FallbackConfig, FallbackState, MouseButton, Output, TraceSession, TraceState, TraceTrigger,
        TraceWake, TracingOutput,
    };
    use crate::config::AppConfig;
    use crate::webview_trace::{TraceEffect, TraceMouseButton};
    use std::collections::HashMap;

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

        fn capslock_keyup_count(&mut self) -> u64 {
            self.capslock_keyups
        }

        fn keyup_count(&mut self, code: &str) -> u64 {
            self.keyups.get(code).copied().unwrap_or(0)
        }

        fn set_key_swallow(&mut self, code: &str, swallow: bool) {
            self.actions.push(Action::Swallow(code.to_owned(), swallow));
        }

        fn layer_active(&mut self) -> bool {
            self.effective_layer_active
        }

        fn request_release(&mut self) {
            self.actions.push(Action::ReleaseRequest);
        }
    }

    fn config(enabled: bool) -> FallbackConfig {
        FallbackConfig {
            feature_enabled: enabled,
            hold_delay_ms: 200,
            left_click_key: "KeyQ".to_owned(),
            middle_click_key: "KeyW".to_owned(),
            right_click_key: "KeyE".to_owned(),
        }
    }

    fn at(base: u64, ms: u64) -> u64 {
        base.saturating_add(ms)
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
        assert_eq!(snapshot.hold_delay_ms, 350);
        assert_eq!(snapshot.left_click_key, "KeyA");
        assert_eq!(snapshot.middle_click_key, "KeyS");
        assert_eq!(snapshot.right_click_key, "KeyD");
        assert!(snapshot.feature_enabled);
    }

    #[test]
    fn tap_toggles_nothing_in_the_fallback() {
        let base = 0;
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
        let base = 0;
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
        let base = 0;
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
        let base = 0;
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
        let base = 0;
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
        let base = 0;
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
        let base = 0;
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
        let base = 0;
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
        let base = 0;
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
        let base = 0;
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", false, false, at(base, 0), &mut output);
        assert_eq!(output.actions, [Action::ReleaseRequest]);
    }

    #[test]
    fn handoff_keeps_a_held_button_until_its_key_is_released() {
        let base = 0;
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
        let base = 0;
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
        let base = 0;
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

    #[test]
    fn tracing_output_records_reads_and_actions_in_order() {
        let mut inner = RecordingOutput {
            capslock_keyups: 3,
            effective_layer_active: true,
            ..RecordingOutput::default()
        };
        inner.keyups.insert("KeyQ".to_owned(), 2);
        let mut output = TracingOutput::new(inner);

        assert_eq!(output.capslock_keyup_count(), 3);
        assert_eq!(output.keyup_count("KeyQ"), 2);
        assert!(output.layer_active());
        output.set_layer(true);
        output.set_key_swallow("KeyQ", true);
        output.press_mouse(MouseButton::Left);
        output.set_handoff(true);
        output.release_mouse(MouseButton::Left);
        output.set_key_swallow("KeyQ", false);
        output.set_handoff(false);
        output.tap_capslock();
        output.request_release();

        assert_eq!(
            output.effects(),
            [
                TraceEffect::CapslockKeyup { count: 3 },
                TraceEffect::Keyup {
                    code: "KeyQ".to_owned(),
                    count: 2,
                },
                TraceEffect::LayerActive { active: true },
                TraceEffect::SetLayer { active: true },
                TraceEffect::SetSwallow {
                    code: "KeyQ".to_owned(),
                    swallow: true,
                },
                TraceEffect::PressMouse {
                    button: TraceMouseButton::Left,
                },
                TraceEffect::SetHandoff { active: true },
                TraceEffect::ReleaseMouse {
                    button: TraceMouseButton::Left,
                },
                TraceEffect::SetSwallow {
                    code: "KeyQ".to_owned(),
                    swallow: false,
                },
                TraceEffect::SetHandoff { active: false },
                TraceEffect::TapCapslock,
                TraceEffect::RequestRelease,
            ]
        );
        output.clear_effects();
        assert_eq!(output.effects().len(), 0);
    }

    #[test]
    fn trace_records_carry_full_state_and_ordered_effects() {
        let mut state = FallbackState::new(config(true));
        let mut output = RecordingOutput::default();
        state.key("CapsLock", true, false, 0, &mut output);
        let before = TraceState::capture(&state);
        output.actions.clear();
        state.tick(200, &mut output);
        let after = TraceState::capture(&state);
        let trigger = TraceTrigger::Timeout;
        let effects = [
            TraceEffect::SetLayer { active: true },
            TraceEffect::TapCapslock,
        ];
        let record = TraceWake {
            v: crate::webview_trace::TRACE_SCHEMA_VERSION,
            kind: "wake",
            t_ms: 200,
            trigger: &trigger,
            before: &before,
            effects: &effects,
            after: &after,
        };
        let Ok(value) = serde_json::to_value(&record) else {
            panic!("could not serialize trace wake");
        };
        assert_eq!(value["kind"], "wake");
        assert_eq!(value["t_ms"], 200);
        assert_eq!(value["trigger"]["type"], "timeout");
        assert_eq!(value["before"]["caps_down"], true);
        assert_eq!(value["before"]["layer_active"], false);
        assert_eq!(value["after"]["layer_active"], true);
        assert_eq!(value["effects"][0]["effect"], "set_layer");
        assert_eq!(value["effects"][1]["effect"], "tap_capslock");

        let session = TraceSession {
            v: crate::webview_trace::TRACE_SCHEMA_VERSION,
            kind: "session",
            pid: 1,
            started_unix_ms: 1_700_000_000_000,
            config: &state.config,
            handoff_poll_ms: super::HANDOFF_POLL_INTERVAL_MS,
            synthetic_caps_ignore_ms: super::SYNTHETIC_CAPS_IGNORE_MS,
        };
        let Ok(session_value) = serde_json::to_value(&session) else {
            panic!("could not serialize trace session");
        };
        assert_eq!(session_value["v"], 1);
        assert_eq!(session_value["kind"], "session");
        assert_eq!(session_value["config"]["hold_delay_ms"], 200);
    }

    #[test]
    fn trace_triggers_have_stable_tags() {
        let config = config(true);
        let triggers = [
            TraceTrigger::Key {
                code: "KeyQ".to_owned(),
                down: true,
                repeat: false,
            },
            TraceTrigger::FocusLost,
            TraceTrigger::SetConfig { config },
            TraceTrigger::Timeout,
            TraceTrigger::Shutdown,
            TraceTrigger::ChannelClosed,
        ];
        let mut tags = Vec::new();
        for trigger in &triggers {
            let Ok(value) = serde_json::to_value(trigger) else {
                panic!("could not serialize trace trigger");
            };
            let Some(tag) = value["type"].as_str() else {
                panic!("trace trigger has no type tag: {value}");
            };
            tags.push(tag.to_owned());
        }
        assert_eq!(
            tags,
            [
                "key",
                "focus_lost",
                "set_config",
                "timeout",
                "shutdown",
                "channel_closed",
            ]
        );
    }
}
