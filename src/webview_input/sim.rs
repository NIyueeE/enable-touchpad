//! Deterministic simulation and property checks for the fallback state machine.
//!
//! The simulator drives the same `FallbackState` methods as the Windows
//! worker with a virtual millisecond clock. Its external world supplies page
//! commands, hook key-up observations, focus changes and effective-layer
//! flips. The worker's timer and handoff-poll cadence follows
//! `next_wake_ms`, so focus, hook and timer interleavings are explored
//! without real time or FFI.

use super::{
    CAPSLOCK_CODE, FallbackConfig, FallbackEvent, FallbackState, MouseButton, Output, mouse_index,
};
use crate::webview_trace::{TraceEffect, TraceMouseButton};
use std::collections::HashMap;

const CLICK_CODES: [&str; 5] = ["KeyQ", "KeyW", "KeyE", "KeyA", "KeyS"];
const CLICK_CODE_COUNT: usize = CLICK_CODES.len();
const FUZZ_SEEDS: u64 = 4_096;
const DEEP_FUZZ_SEEDS: u64 = 65_536;
const MAX_SETTLE_MS: u64 = 2_000;
const BUTTON_COUNT: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
enum EventKind {
    PageKey {
        code: String,
        down: bool,
        repeat: bool,
    },
    FocusLost,
    SetConfig(FallbackConfig),
    HookCapsUp,
    HookKeyUp {
        code: String,
    },
    EffectiveLayer {
        active: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SimEvent {
    at_ms: u64,
    kind: EventKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Scenario {
    initial_config: FallbackConfig,
    events: Vec<SimEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StateView {
    caps_down: bool,
    layer_active: bool,
    handoff: bool,
    pressed: [bool; BUTTON_COUNT],
    next_deadline: Option<u64>,
}

impl StateView {
    fn of(state: &FallbackState) -> Self {
        Self {
            caps_down: state.caps_down,
            layer_active: state.layer_active,
            handoff: state.handoff,
            pressed: state.pressed,
            next_deadline: state.next_deadline(),
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Coverage {
    wakes: u64,
    holds: u64,
    presses: u64,
    handoff_starts: u64,
    handoff_presses: u64,
    handoff_ends: u64,
}

impl Coverage {
    fn add(&mut self, other: Self) {
        self.wakes = self.wakes.saturating_add(other.wakes);
        self.holds = self.holds.saturating_add(other.holds);
        self.presses = self.presses.saturating_add(other.presses);
        self.handoff_starts = self.handoff_starts.saturating_add(other.handoff_starts);
        self.handoff_presses = self.handoff_presses.saturating_add(other.handoff_presses);
        self.handoff_ends = self.handoff_ends.saturating_add(other.handoff_ends);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailureKind {
    Invariant,
    DidNotSettle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Failure {
    kind: FailureKind,
    detail: String,
}

impl Failure {
    fn invariant(detail: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::Invariant,
            detail: detail.into(),
        }
    }

    fn did_not_settle(detail: impl Into<String>) -> Self {
        Self {
            kind: FailureKind::DidNotSettle,
            detail: detail.into(),
        }
    }
}

/// Simulated external world plus the fallback's output boundary.
#[derive(Debug)]
struct SimOutput {
    capslock_keyups: u64,
    keyups: HashMap<String, u64>,
    effective_layer: bool,
    fallback_layer: bool,
    handoff: bool,
    pressed: [bool; BUTTON_COUNT],
    pressed_keyups_at_press: [Option<u64>; BUTTON_COUNT],
    protected: [bool; BUTTON_COUNT],
    allow_release: [bool; BUTTON_COUNT],
    handoff_capslock_at_start: Option<u64>,
    swallowed: HashMap<String, bool>,
    bindings: [String; BUTTON_COUNT],
    effects: Vec<TraceEffect>,
    violations: Vec<String>,
}

impl SimOutput {
    fn new(config: &FallbackConfig) -> Self {
        Self {
            capslock_keyups: 0,
            keyups: HashMap::new(),
            effective_layer: false,
            fallback_layer: false,
            handoff: false,
            pressed: [false; BUTTON_COUNT],
            pressed_keyups_at_press: [None; BUTTON_COUNT],
            protected: [false; BUTTON_COUNT],
            allow_release: [false; BUTTON_COUNT],
            handoff_capslock_at_start: None,
            swallowed: HashMap::new(),
            bindings: bindings_from_config(config),
            effects: Vec::new(),
            violations: Vec::new(),
        }
    }

    fn set_bindings(&mut self, config: &FallbackConfig) {
        self.bindings = bindings_from_config(config);
    }

    fn begin_wake(&mut self, allow_all_releases: bool) {
        self.allow_release = [allow_all_releases; BUTTON_COUNT];
        self.effects.clear();
    }

    fn read_keyup_count(&self, code: &str) -> u64 {
        self.keyups.get(code).copied().unwrap_or(0)
    }

    fn note_release(&mut self, button: MouseButton) {
        let index = mouse_index(button);
        if !self.pressed[index] {
            self.violations
                .push(format!("released {button:?} while it was not pressed"));
        }
        if self.handoff && self.protected[index] {
            let code = self.bindings[index].clone();
            let observed = self.read_keyup_count(&code);
            let at_press = self.pressed_keyups_at_press[index].unwrap_or(0);
            let capslock_changed = self
                .handoff_capslock_at_start
                .is_some_and(|count| count != self.capslock_keyups);
            if !self.allow_release[index] && observed == at_press && !capslock_changed {
                self.violations.push(format!(
                    "released handed-off {button:?} for {code} without an observed release \
                     (key-up count {observed}, press count {at_press}, caps-up count {})",
                    self.capslock_keyups
                ));
            }
        }
        self.pressed[index] = false;
        self.pressed_keyups_at_press[index] = None;
        self.protected[index] = false;
    }

    fn drain_violations(&mut self) -> Vec<String> {
        std::mem::take(&mut self.violations)
    }
}

impl Output for SimOutput {
    fn set_layer(&mut self, active: bool) {
        self.effects.push(TraceEffect::SetLayer { active });
        self.fallback_layer = active;
    }

    fn press_mouse(&mut self, button: MouseButton) {
        let index = mouse_index(button);
        self.effects.push(TraceEffect::PressMouse {
            button: trace_button(button),
        });
        if self.pressed[index] {
            self.violations
                .push(format!("pressed {button:?} while it was already pressed"));
        }
        let code = self.bindings[index].clone();
        let count = self.read_keyup_count(&code);
        self.pressed[index] = true;
        self.pressed_keyups_at_press[index] = Some(count);
        if self.handoff {
            self.protected[index] = true;
        }
    }

    fn release_mouse(&mut self, button: MouseButton) {
        self.effects.push(TraceEffect::ReleaseMouse {
            button: trace_button(button),
        });
        self.note_release(button);
    }

    fn tap_capslock(&mut self) {
        self.effects.push(TraceEffect::TapCapslock);
    }

    fn set_handoff(&mut self, active: bool) {
        self.effects.push(TraceEffect::SetHandoff { active });
        self.handoff = active;
        if active {
            self.handoff_capslock_at_start = Some(self.capslock_keyups);
            for index in 0..BUTTON_COUNT {
                if self.pressed[index] {
                    self.protected[index] = true;
                }
            }
        } else {
            self.handoff_capslock_at_start = None;
            self.protected = [false; BUTTON_COUNT];
        }
    }

    fn capslock_keyup_count(&mut self) -> u64 {
        self.effects.push(TraceEffect::CapslockKeyup {
            count: self.capslock_keyups,
        });
        self.capslock_keyups
    }

    fn keyup_count(&mut self, code: &str) -> u64 {
        let count = self.read_keyup_count(code);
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
        self.swallowed.insert(code.to_owned(), swallow);
    }

    fn layer_active(&mut self) -> bool {
        self.effects.push(TraceEffect::LayerActive {
            active: self.effective_layer,
        });
        self.effective_layer
    }

    fn request_release(&mut self) {
        self.effects.push(TraceEffect::RequestRelease);
    }
}

fn trace_button(button: MouseButton) -> TraceMouseButton {
    match button {
        MouseButton::Left => TraceMouseButton::Left,
        MouseButton::Middle => TraceMouseButton::Middle,
        MouseButton::Right => TraceMouseButton::Right,
    }
}

fn bindings_from_config(config: &FallbackConfig) -> [String; BUTTON_COUNT] {
    [
        config.left_click_key.clone(),
        config.middle_click_key.clone(),
        config.right_click_key.clone(),
    ]
}

fn set_swallowed_violations(output: &SimOutput, state: &StateView) -> Vec<String> {
    let mut violations = Vec::new();
    if state.handoff {
        for index in 0..BUTTON_COUNT {
            if !state.pressed[index] {
                continue;
            }
            let code = output.bindings[index].as_str();
            if output.swallowed.get(code) != Some(&true) {
                violations.push(format!("handoff did not swallow key-down for held {code}"));
            }
        }
        for (code, swallow) in &output.swallowed {
            if *swallow
                && !state.pressed.iter().enumerate().any(|(index, pressed)| {
                    *pressed && output.bindings[index].as_str() == code.as_str()
                })
            {
                violations.push(format!("stale swallow flag for {code} during handoff"));
            }
        }
    } else {
        for (code, swallow) in &output.swallowed {
            if *swallow {
                violations.push(format!(
                    "swallow flag left armed for {code} outside handoff"
                ));
            }
        }
    }
    violations
}

fn check_wake(
    before: StateView,
    after: StateView,
    output: &mut SimOutput,
    feature_enabled: bool,
) -> Result<(), Failure> {
    let mut violations = output.drain_violations();
    let caps_taps = output
        .effects
        .iter()
        .filter(|effect| matches!(effect, TraceEffect::TapCapslock))
        .count();
    if caps_taps > 1 {
        violations.push(format!("emitted {caps_taps} CapsLock taps in one wake"));
    }
    if caps_taps == 1
        && !(before.caps_down && !before.layer_active && after.caps_down && after.layer_active)
    {
        violations.push(format!(
            "CapsLock tap was not a transition into a held layer: \
             before={before:?} after={after:?}"
        ));
    }
    if !feature_enabled {
        for effect in &output.effects {
            if matches!(
                effect,
                TraceEffect::PressMouse { .. }
                    | TraceEffect::SetLayer { active: true }
                    | TraceEffect::TapCapslock
            ) {
                violations.push(format!("emitted {effect:?} while the feature was disabled"));
            }
        }
    }
    if output.fallback_layer != after.layer_active {
        violations.push(format!(
            "published layer {} does not match state layer {}",
            output.fallback_layer, after.layer_active
        ));
    }
    if output.handoff != after.handoff {
        violations.push(format!(
            "published handoff {} does not match state handoff {}",
            output.handoff, after.handoff
        ));
    }
    if output.pressed != after.pressed {
        violations.push(format!(
            "mouse state {:?} does not match state {:?}",
            output.pressed, after.pressed
        ));
    }
    violations.extend(set_swallowed_violations(output, &after));
    if violations.is_empty() {
        Ok(())
    } else {
        Err(Failure::invariant(format!(
            "{violations:?} at a wake; before={before:?} after={after:?} effects={:?}",
            output.effects
        )))
    }
}

struct Driver {
    state: FallbackState,
    output: SimOutput,
    now_ms: u64,
    coverage: Coverage,
}

impl Driver {
    fn new(scenario: &Scenario) -> Self {
        Self {
            state: FallbackState::new(scenario.initial_config.clone()),
            output: SimOutput::new(&scenario.initial_config),
            now_ms: 0,
            coverage: Coverage::default(),
        }
    }

    fn apply_world_event(&mut self, event: &EventKind) {
        match event {
            EventKind::HookCapsUp => {
                self.output.capslock_keyups = self.output.capslock_keyups.saturating_add(1);
            }
            EventKind::HookKeyUp { code } => {
                let count = self.output.keyup_count(code);
                self.output
                    .keyups
                    .insert(code.clone(), count.saturating_add(1));
            }
            EventKind::EffectiveLayer { active } => {
                self.output.effective_layer = *active;
            }
            EventKind::PageKey { .. } | EventKind::FocusLost | EventKind::SetConfig(_) => {}
        }
    }

    fn handle_command(&mut self, event: &EventKind, now_ms: u64) -> Result<(), Failure> {
        let before = StateView::of(&self.state);
        let allow_all_releases = matches!(
            event,
            EventKind::PageKey { down: false, .. } | EventKind::SetConfig(_)
        );
        self.output.begin_wake(allow_all_releases);
        match event {
            EventKind::PageKey { code, down, repeat } => self.state.handle_event(
                FallbackEvent::Key {
                    code,
                    down: *down,
                    repeat: *repeat,
                },
                now_ms,
                &mut self.output,
            ),
            EventKind::FocusLost => {
                self.state
                    .handle_event(FallbackEvent::FocusLost, now_ms, &mut self.output);
            }
            EventKind::SetConfig(config) => {
                self.state.handle_event(
                    FallbackEvent::SetConfig(config.clone()),
                    now_ms,
                    &mut self.output,
                );
                self.output.set_bindings(config);
            }
            EventKind::HookCapsUp
            | EventKind::HookKeyUp { .. }
            | EventKind::EffectiveLayer { .. } => {}
        }
        let after = StateView::of(&self.state);
        self.account_coverage(before, after);
        check_wake(
            before,
            after,
            &mut self.output,
            self.state.config.feature_enabled,
        )
    }

    fn handle_timeout(&mut self, now_ms: u64) -> Result<(), Failure> {
        let before = StateView::of(&self.state);
        self.output.begin_wake(false);
        self.state.advance(now_ms, &mut self.output);
        let after = StateView::of(&self.state);
        self.account_coverage(before, after);
        check_wake(
            before,
            after,
            &mut self.output,
            self.state.config.feature_enabled,
        )
    }

    fn account_coverage(&mut self, before: StateView, after: StateView) {
        self.coverage.wakes = self.coverage.wakes.saturating_add(1);
        if !before.handoff && after.handoff {
            self.coverage.handoff_starts = self.coverage.handoff_starts.saturating_add(1);
        }
        if before.handoff && !after.handoff {
            self.coverage.handoff_ends = self.coverage.handoff_ends.saturating_add(1);
        }
        for effect in &self.output.effects {
            match effect {
                TraceEffect::TapCapslock => {
                    self.coverage.holds = self.coverage.holds.saturating_add(1);
                }
                TraceEffect::PressMouse { .. } => {
                    self.coverage.presses = self.coverage.presses.saturating_add(1);
                    if before.handoff {
                        self.coverage.handoff_presses =
                            self.coverage.handoff_presses.saturating_add(1);
                    }
                }
                _ => {}
            }
        }
    }
}

fn simulate(scenario: &Scenario) -> Result<Coverage, Failure> {
    let mut events = scenario.events.clone();
    let last_event_ms = events.last().map_or(0, |event| event.at_ms);
    events.extend(drain_events(last_event_ms));
    events.sort_by_key(|event| event.at_ms);

    let mut driver = Driver::new(scenario);
    let mut index = 0_usize;
    let settle_limit = last_event_ms.saturating_add(MAX_SETTLE_MS);

    loop {
        let next_event = events.get(index);
        let next_wake = driver.state.next_wake_ms(driver.now_ms);
        let event_at = next_event.map(|event| event.at_ms);
        let time = match (event_at, next_wake) {
            (Some(event_at), Some(wake)) => event_at.min(wake),
            (Some(event_at), None) => event_at,
            (None, Some(wake)) => wake,
            (None, None) => break,
        };
        if time > settle_limit && index >= events.len() {
            return Err(Failure::did_not_settle(format!(
                "still scheduling work at {time} ms without new input; state={}",
                serde_json::json!({
                    "caps_down": driver.state.caps_down,
                    "layer_active": driver.state.layer_active,
                    "handoff": driver.state.handoff,
                    "pressed": driver.state.pressed,
                    "next_wake_ms": next_wake,
                })
            )));
        }
        driver.now_ms = time;

        let event_is_world = next_event.is_some_and(|event| {
            event.at_ms == time
                && matches!(
                    event.kind,
                    EventKind::HookCapsUp
                        | EventKind::HookKeyUp { .. }
                        | EventKind::EffectiveLayer { .. }
                )
        });
        if event_is_world {
            let Some(event) = next_event else {
                break;
            };
            driver.apply_world_event(&event.kind);
            index += 1;
            continue;
        }

        if let Some(event) = next_event
            && event.at_ms == time
            && next_wake.is_none_or(|wake| time < wake)
        {
            driver.handle_command(&event.kind, time)?;
            index += 1;
            schedule_synthetic_capslock_echo(&mut events, index, time, &driver);
            continue;
        }

        if let Some(wake) = next_wake
            && wake == time
        {
            driver.handle_timeout(time)?;
            schedule_synthetic_capslock_echo(&mut events, index, time, &driver);
            continue;
        }

        return Err(Failure::invariant(format!(
            "simulator could not classify its next action at {time} ms"
        )));
    }

    verify_settled(&driver)?;
    Ok(driver.coverage)
}

fn verify_settled(driver: &Driver) -> Result<(), Failure> {
    let state = StateView::of(&driver.state);
    let summary = format!(
        "state={state:?} output_layer={} output_handoff={} pressed={:?} \
         swallowed={:?} violations={:?}",
        driver.output.fallback_layer,
        driver.output.handoff,
        driver.output.pressed,
        driver.output.swallowed,
        driver.output.violations
    );
    if !driver.output.violations.is_empty() {
        return Err(Failure::invariant(summary));
    }
    if state.handoff || state.layer_active || state.caps_down || state.pressed != [false; 3] {
        return Err(Failure::did_not_settle(format!(
            "state remained active after all inputs were released: {summary}"
        )));
    }
    if driver.output.fallback_layer || driver.output.handoff || driver.output.pressed != [false; 3]
    {
        return Err(Failure::did_not_settle(format!(
            "outputs remained active after all inputs were released: {summary}"
        )));
    }
    if driver.output.swallowed.values().any(|swallow| *swallow) {
        return Err(Failure::did_not_settle(format!(
            "swallow flags remained armed: {summary}"
        )));
    }
    if let Some(deadline) = driver.state.next_deadline() {
        return Err(Failure::did_not_settle(format!(
            "hold deadline {deadline} remained armed: {summary}"
        )));
    }
    Ok(())
}

/// The restore tap is an OS-injected `CapsLock` down/up pair. While the
/// settings page still has focus, `WebView2` delivers both events back to the
/// page; the next two page `CapsLock` events are the injected echo.
fn schedule_synthetic_capslock_echo(
    events: &mut Vec<SimEvent>,
    pending_from: usize,
    now_ms: u64,
    driver: &Driver,
) {
    if !driver
        .output
        .effects
        .iter()
        .any(|effect| matches!(effect, TraceEffect::TapCapslock))
    {
        return;
    }
    let echo = [
        SimEvent {
            at_ms: now_ms.saturating_add(1),
            kind: EventKind::PageKey {
                code: CAPSLOCK_CODE.to_owned(),
                down: true,
                repeat: false,
            },
        },
        SimEvent {
            at_ms: now_ms.saturating_add(2),
            kind: EventKind::PageKey {
                code: CAPSLOCK_CODE.to_owned(),
                down: false,
                repeat: false,
            },
        },
    ];
    for event in echo {
        let position = events[pending_from..]
            .iter()
            .position(|pending| pending.at_ms > event.at_ms)
            .map_or(events.len(), |offset| pending_from + offset);
        events.insert(position, event);
    }
}

fn drain_events(last_event_ms: u64) -> Vec<SimEvent> {
    let mut events = Vec::new();
    let mut at_ms = last_event_ms.saturating_add(5);
    for code in CLICK_CODES {
        events.push(SimEvent {
            at_ms,
            kind: EventKind::HookKeyUp {
                code: code.to_owned(),
            },
        });
        at_ms = at_ms.saturating_add(1);
    }
    for code in CLICK_CODES {
        events.push(SimEvent {
            at_ms,
            kind: EventKind::PageKey {
                code: code.to_owned(),
                down: false,
                repeat: false,
            },
        });
        at_ms = at_ms.saturating_add(1);
    }
    events.push(SimEvent {
        at_ms,
        kind: EventKind::HookCapsUp,
    });
    at_ms = at_ms.saturating_add(1);
    events.push(SimEvent {
        at_ms,
        kind: EventKind::PageKey {
            code: CAPSLOCK_CODE.to_owned(),
            down: false,
            repeat: false,
        },
    });
    events
}

fn check_invariants_and_shrink<F>(scenario: Scenario, predicate: F) -> Scenario
where
    F: Fn(&Scenario) -> bool,
{
    let mut current = scenario;
    loop {
        let mut changed = false;
        let mut index = 0_usize;
        while index < current.events.len() {
            let mut candidate = current.clone();
            candidate.events.remove(index);
            if predicate(&candidate) {
                current = candidate;
                changed = true;
            } else {
                index += 1;
            }
        }
        for index in 0..current.events.len() {
            let floor = if index == 0 {
                0
            } else {
                current.events[index - 1].at_ms
            };
            if current.events[index].at_ms > floor {
                let mut candidate = current.clone();
                candidate.events[index].at_ms = floor;
                if predicate(&candidate) {
                    current = candidate;
                    changed = true;
                }
            }
        }
        if !changed {
            return current;
        }
    }
}

fn default_config(hold_delay_ms: u64) -> FallbackConfig {
    FallbackConfig {
        feature_enabled: true,
        hold_delay_ms,
        left_click_key: "KeyQ".to_owned(),
        middle_click_key: "KeyW".to_owned(),
        right_click_key: "KeyE".to_owned(),
    }
}

#[derive(Debug, Clone, Copy)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(0x9E37_79B9_7F4A_7C15))
    }

    fn next(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }

    fn below(&mut self, limit: usize) -> usize {
        let limit = u64::try_from(limit).unwrap_or(u64::MAX).max(1);
        usize::try_from(self.next() % limit).unwrap_or(0)
    }

    fn chance(&mut self, numerator: u64, denominator: u64) -> bool {
        self.next() % denominator < numerator
    }
}

fn generated_config(rng: &mut Rng, initial: bool) -> FallbackConfig {
    let delays = [50_u64, 80, 100, 150, 200, 350];
    let mut config = default_config(delays[rng.below(delays.len())]);
    if !initial {
        config.feature_enabled = !rng.chance(1, 12);
        if rng.chance(1, 3) {
            let left = CLICK_CODES[rng.below(CLICK_CODE_COUNT)].to_owned();
            let middle = CLICK_CODES[rng.below(CLICK_CODE_COUNT)].to_owned();
            let right = CLICK_CODES[rng.below(CLICK_CODE_COUNT)].to_owned();
            if left != middle && middle != right && left != right {
                config.left_click_key = left;
                config.middle_click_key = middle;
                config.right_click_key = right;
            }
        }
    }
    config
}

fn generated_key(rng: &mut Rng) -> String {
    if rng.chance(1, 4) {
        CAPSLOCK_CODE.to_owned()
    } else {
        CLICK_CODES[rng.below(CLICK_CODE_COUNT)].to_owned()
    }
}

fn generate_scenario(seed: u64) -> Scenario {
    let mut rng = Rng::new(seed);
    let initial_config = generated_config(&mut rng, true);
    let length = 6 + rng.below(30);
    let increments = [
        0_u64, 1, 2, 5, 10, 19, 20, 25, 49, 50, 51, 100, 150, 200, 350,
    ];
    let mut at_ms = 0_u64;
    let mut events = Vec::with_capacity(length);
    for _ in 0..length {
        at_ms = at_ms.saturating_add(increments[rng.below(increments.len())]);
        let kind = match rng.below(100) {
            0..=31 => {
                let code = generated_key(&mut rng);
                let down = rng.chance(1, 2);
                SimEvent {
                    at_ms,
                    kind: EventKind::PageKey {
                        code,
                        down,
                        repeat: down && rng.chance(1, 3),
                    },
                }
                .kind
            }
            32..=43 => EventKind::FocusLost,
            44..=56 => EventKind::SetConfig(generated_config(&mut rng, false)),
            57..=69 => EventKind::HookKeyUp {
                code: CLICK_CODES[rng.below(CLICK_CODE_COUNT)].to_owned(),
            },
            70..=80 => EventKind::HookCapsUp,
            81..=89 => EventKind::EffectiveLayer {
                active: rng.chance(1, 2),
            },
            90..=93 => EventKind::EffectiveLayer { active: false },
            _ => {
                let code = generated_key(&mut rng);
                let down = rng.chance(1, 2);
                EventKind::PageKey {
                    code,
                    down,
                    repeat: down && rng.chance(1, 4),
                }
            }
        };
        events.push(SimEvent { at_ms, kind });
    }
    Scenario {
        initial_config,
        events,
    }
}

fn run_fuzz_range(seed_start: u64, seed_end: u64) -> Coverage {
    let mut total = Coverage::default();
    for seed in seed_start..seed_end {
        let scenario = generate_scenario(seed);
        match simulate(&scenario) {
            Ok(coverage) => total.add(coverage),
            Err(failure) => {
                let minimized = check_invariants_and_shrink(scenario.clone(), |candidate| {
                    simulate(candidate)
                        .err()
                        .is_some_and(|candidate_failure| candidate_failure.kind == failure.kind)
                });
                panic!(
                    "fallback simulation failed at seed {seed}: {failure:?}\n\
                     minimized scenario:\n{minimized:#?}\n\
                     original scenario:\n{scenario:#?}"
                );
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::{
        DEEP_FUZZ_SEEDS, FUZZ_SEEDS, MouseButton, Output, SimOutput, check_invariants_and_shrink,
        default_config, generate_scenario, run_fuzz_range,
    };

    #[test]
    fn simulated_fallback_state_machine_preserves_invariants() {
        let coverage = run_fuzz_range(0, FUZZ_SEEDS);
        assert!(coverage.wakes > 1_000, "{coverage:?}");
        assert!(coverage.holds > 100, "{coverage:?}");
        assert!(coverage.presses > 100, "{coverage:?}");
        assert!(coverage.handoff_starts > 10, "{coverage:?}");
        assert!(coverage.handoff_presses > 10, "{coverage:?}");
    }

    #[test]
    #[ignore = "deep search; run explicitly after touching fallback logic"]
    fn simulated_fallback_survives_deeper_fuzzing() {
        let coverage = run_fuzz_range(FUZZ_SEEDS, DEEP_FUZZ_SEEDS);
        assert!(coverage.handoff_starts > 100, "{coverage:?}");
    }

    #[test]
    fn shrinker_keeps_a_failing_scenario() {
        let scenario = generate_scenario(7);
        let minimized =
            check_invariants_and_shrink(scenario, |candidate| candidate.events.len() > 2);
        assert_eq!(minimized.events.len(), 3);
    }

    #[test]
    fn generated_scenarios_are_stable_for_a_seed() {
        let first = generate_scenario(123);
        let second = generate_scenario(123);
        assert_eq!(first, second);
        assert!(first.initial_config.feature_enabled);
        assert_ne!(first.events.len(), 0);
    }

    #[test]
    fn handoff_release_needs_an_observed_release() {
        let config = default_config(200);
        let mut output = SimOutput::new(&config);
        output.press_mouse(MouseButton::Left);
        output.set_handoff(true);
        output.begin_wake(false);
        output.release_mouse(MouseButton::Left);
        let violations = output.drain_violations();
        assert_eq!(violations.len(), 1);
        assert!(violations[0].contains("without an observed release"));

        let mut output = SimOutput::new(&config);
        output.press_mouse(MouseButton::Left);
        output.set_handoff(true);
        output.keyups.insert("KeyQ".to_owned(), 1);
        output.begin_wake(false);
        output.release_mouse(MouseButton::Left);
        assert_eq!(output.drain_violations().len(), 0);
    }
}
