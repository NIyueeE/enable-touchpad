//! Touchpad state watchdog.
//!
//! The input engine reports when the touchpad layer is active. The watchdog
//! keeps the desired touchpad state in sync with that layer: on while the
//! layer is held, off otherwise. All policy lives here; the platform-specific
//! mechanism stays behind [`Touchpad`].
//!
//! The tray's master switch maps to a `managed` flag. When it is off, the
//! watchdog leaves the touchpad to Windows. Turning it off while the layer
//! is held still performs a bounded final "off" cleanup so the touchpad
//! cannot be stranded on with nobody left to correct it.

use crate::touchpad::{SyncOutcome, Touchpad};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How often the watchdog samples the touchpad state while idle.
const WATCHDOG_INTERVAL: Duration = Duration::from_millis(250);
/// A correction may take a moment to reflect in the system state.
const SETTLE_MS: u64 = 400;
/// After this many consecutive failed corrections, pause idle retries.
const FAILURE_BACKOFF_THRESHOLD: u8 = 3;
/// How long idle corrections are paused after repeated failures.
const FAILURE_BACKOFF_MS: u64 = 60_000;
/// Turning the touchpad off is the safe direction; never pause it for long.
const SAFE_FAILURE_BACKOFF_MS: u64 = 2_000;
/// Bound on the final off cleanup when the feature is disabled.
const DISABLE_CLEANUP_TIMEOUT_MS: u64 = 2_500;

/// Result of one desired-state attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SyncAttempt {
    /// The touchpad already had the desired state.
    InSync,
    /// A correction was sent; it has not been verified yet.
    Corrected,
    /// The touchpad query is unavailable on this machine.
    Unsupported,
    /// The correction failed to reach the touchpad.
    Failed,
    /// The settle guard or failure backoff skipped this attempt.
    Deferred,
    /// The watchdog is unmanaged.
    Disabled,
}

/// Desired-state watchdog for one [`Touchpad`].
pub struct Watchdog<T: Touchpad> {
    touchpad: T,
    managed: AtomicBool,
    layer_active: AtomicBool,
    last_attempt_ms: AtomicU64,
    /// Desired state of the most recent correction: 0 none, 1 off, 2 on.
    last_correction: AtomicU8,
    consecutive_failures: AtomicU8,
    backoff_until_ms: AtomicU64,
    unavailable: AtomicBool,
    stop: AtomicBool,
    /// Serialises state changes with `Touchpad::sync`; without this an
    /// unmanage could race a stale layer transition and turn the touchpad
    /// back on after the master switch went off.
    sync_lock: Mutex<()>,
}

impl<T: Touchpad> Watchdog<T> {
    /// Create a watchdog, optionally managing the touchpad immediately.
    pub fn new(touchpad: T, managed: bool) -> Self {
        Self {
            touchpad,
            managed: AtomicBool::new(managed),
            layer_active: AtomicBool::new(false),
            last_attempt_ms: AtomicU64::new(0),
            last_correction: AtomicU8::new(0),
            consecutive_failures: AtomicU8::new(0),
            backoff_until_ms: AtomicU64::new(0),
            unavailable: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            sync_lock: Mutex::new(()),
        }
    }

    /// Report that the touchpad layer became active or inactive.
    pub fn set_layer_active(&self, active: bool) {
        let _guard = self.lock_sync();
        if !self.managed.load(Ordering::Relaxed) {
            return;
        }
        if self.layer_active.swap(active, Ordering::Relaxed) != active {
            // A new desired state deserves a fresh attempt and a fresh
            // failure window; retaining a 60s idle backoff across a layer
            // change can leave the previous state in effect.
            self.last_correction.store(0, Ordering::Relaxed);
            self.consecutive_failures.store(0, Ordering::Relaxed);
            self.backoff_until_ms.store(0, Ordering::Relaxed);
        }
        self.sync_locked(false);
    }

    /// Enforce the current desired state immediately.
    ///
    /// This is also what the watchdog loop does when it starts, so the
    /// touchpad is turned off at startup rather than after the first interval.
    pub fn enforce_now(&self) {
        let _guard = self.lock_sync();
        self.sync_locked(false);
    }

    /// Turn the feature's touchpad management on or off.
    ///
    /// Enabling enforces "off" until the layer is held. Disabling first
    /// verifies that the touchpad is off (with a bounded wait for a recent
    /// correction to settle), then leaves it to Windows. This is idempotent.
    pub fn set_managed(&self, managed: bool) {
        let _guard = self.lock_sync();
        if self.managed.load(Ordering::Relaxed) == managed {
            return;
        }
        if managed {
            self.managed.store(true, Ordering::Relaxed);
            self.layer_active.store(false, Ordering::Relaxed);
            self.last_correction.store(0, Ordering::Relaxed);
            self.consecutive_failures.store(0, Ordering::Relaxed);
            self.backoff_until_ms.store(0, Ordering::Relaxed);
            self.sync_locked(false);
        } else {
            self.layer_active.store(false, Ordering::Relaxed);
            self.last_correction.store(0, Ordering::Relaxed);
            self.consecutive_failures.store(0, Ordering::Relaxed);
            self.backoff_until_ms.store(0, Ordering::Relaxed);
            self.cleanup_off_locked();
            self.managed.store(false, Ordering::Relaxed);
        }
    }

    /// Stop the watchdog loop after the current wait.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Whether the touchpad state query is still usable.
    #[must_use]
    pub fn touchpad_available(&self) -> bool {
        !self.unavailable.load(Ordering::Relaxed)
    }

    /// Whether the mouse layer is currently held.
    #[must_use]
    pub fn layer_active(&self) -> bool {
        self.layer_active.load(Ordering::Relaxed)
    }

    /// Run the watchdog on the current thread.
    ///
    /// Layer events arrive immediately; the periodic tick keeps the touchpad
    /// off outside the layer and corrects state drift. The loop exits after
    /// [`Watchdog::stop`] is set.
    pub fn run(&self, layer_events: &Receiver<bool>) {
        self.enforce_now();
        while !self.stop.load(Ordering::Relaxed) {
            match layer_events.recv_timeout(WATCHDOG_INTERVAL) {
                Ok(active) => self.set_layer_active(active),
                Err(RecvTimeoutError::Timeout) => {
                    let _guard = self.lock_sync();
                    self.sync_locked(true);
                }
                Err(RecvTimeoutError::Disconnected) => {
                    // The engine died, so the layer can no longer be active.
                    // Force the safe off state and avoid a busy loop:
                    // `recv_timeout` returns Disconnected immediately once
                    // the sender is gone.
                    self.set_layer_active(false);
                    std::thread::sleep(WATCHDOG_INTERVAL);
                }
            }
        }
    }

    /// Try the final off cleanup while the watchdog still counts as managed.
    ///
    /// The settle guard is respected: a touchpad state read immediately
    /// after our own toggle can be stale, and acting on it would invert the
    /// state again.
    fn cleanup_off_locked(&self) {
        let deadline = now_ms().saturating_add(DISABLE_CLEANUP_TIMEOUT_MS);
        loop {
            if self.unavailable.load(Ordering::Relaxed) || now_ms() >= deadline {
                return;
            }
            match self.sync_locked(false) {
                SyncAttempt::InSync | SyncAttempt::Unsupported | SyncAttempt::Disabled => return,
                SyncAttempt::Corrected | SyncAttempt::Deferred => {
                    // A correction needs SETTLE_MS before it can be verified;
                    // a deferral is the same wait. Loop and re-check.
                    if now_ms() >= deadline {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
                SyncAttempt::Failed => {
                    if now_ms() >= deadline {
                        log::warn!(
                            "touchpad could not be confirmed off while disabling; \
                             handing it back to Windows unconverted"
                        );
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }

    /// Apply one desired-state attempt. The caller must hold `sync_lock`.
    fn sync_locked(&self, respect_backoff: bool) -> SyncAttempt {
        if !self.managed.load(Ordering::Relaxed) {
            return SyncAttempt::Disabled;
        }
        if self.unavailable.load(Ordering::Relaxed) {
            return SyncAttempt::Unsupported;
        }
        let now = now_ms();
        if respect_backoff && now < self.backoff_until_ms.load(Ordering::Relaxed) {
            return SyncAttempt::Deferred;
        }
        if now.saturating_sub(self.last_attempt_ms.load(Ordering::Relaxed)) < SETTLE_MS {
            return SyncAttempt::Deferred;
        }
        let desired = self.layer_active.load(Ordering::Relaxed);
        match self.touchpad.sync(desired) {
            Ok(SyncOutcome::InSync) => {
                self.consecutive_failures.store(0, Ordering::Relaxed);
                self.last_correction.store(0, Ordering::Relaxed);
                self.backoff_until_ms.store(0, Ordering::Relaxed);
                SyncAttempt::InSync
            }
            Ok(SyncOutcome::Corrected) => {
                self.record_attempt(now);
                let correction = u8::from(desired) + 1;
                let previous = self.last_correction.swap(correction, Ordering::Relaxed);
                if previous == correction {
                    self.record_failure(desired, now);
                } else {
                    self.consecutive_failures.store(0, Ordering::Relaxed);
                }
                log::info!("touchpad state corrected to on={desired}");
                SyncAttempt::Corrected
            }
            Ok(SyncOutcome::Unsupported) => {
                if !self.unavailable.swap(true, Ordering::Relaxed) {
                    log::warn!("touchpad control unavailable on this system; watchdog disabled");
                }
                SyncAttempt::Unsupported
            }
            Err(error) => {
                self.record_attempt(now);
                log::error!("touchpad sync failed: {error}");
                self.record_failure(desired, now);
                SyncAttempt::Failed
            }
        }
    }

    fn record_attempt(&self, now: u64) {
        self.last_attempt_ms.store(now, Ordering::Relaxed);
    }

    fn record_failure(&self, desired: bool, now: u64) {
        let failures = self.consecutive_failures.fetch_add(1, Ordering::Relaxed) + 1;
        if failures >= FAILURE_BACKOFF_THRESHOLD {
            self.consecutive_failures.store(0, Ordering::Relaxed);
            let (delay, seconds) = if desired {
                (FAILURE_BACKOFF_MS, FAILURE_BACKOFF_MS / 1_000)
            } else {
                (SAFE_FAILURE_BACKOFF_MS, SAFE_FAILURE_BACKOFF_MS / 1_000)
            };
            self.backoff_until_ms.store(now + delay, Ordering::Relaxed);
            log::warn!(
                "touchpad sync failed or did not stick after {failures} attempts; \
                 pausing idle retries for {seconds}s"
            );
        }
    }

    fn lock_sync(&self) -> std::sync::MutexGuard<'_, ()> {
        // A panic in a touchpad sync must not make the watchdog permanently
        // unusable; the touchpad calls return Results and the remaining state
        // is safe to inspect.
        self.sync_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Spawn the watchdog thread.
pub fn spawn<T>(
    state: Arc<Watchdog<T>>,
    layer_events: Receiver<bool>,
) -> std::thread::JoinHandle<()>
where
    T: Touchpad + 'static,
{
    std::thread::spawn(move || state.run(&layer_events))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            u64::try_from(duration.as_millis()).unwrap_or_default()
        })
}

#[cfg(test)]
mod tests {
    use super::{
        FAILURE_BACKOFF_THRESHOLD, SAFE_FAILURE_BACKOFF_MS, SyncAttempt, SyncOutcome, Touchpad,
        Watchdog, now_ms,
    };
    use crate::error::BackendError;
    use std::sync::atomic::Ordering;
    use std::sync::{Arc, Mutex};

    struct MockTouchpad {
        calls: Arc<Mutex<Vec<bool>>>,
        outcome: SyncOutcome,
    }

    impl Touchpad for MockTouchpad {
        fn sync(&self, desired: bool) -> Result<SyncOutcome, BackendError> {
            let Ok(mut calls) = self.calls.lock() else {
                panic!("mock call log poisoned");
            };
            calls.push(desired);
            Ok(self.outcome)
        }
    }

    fn mock(outcome: SyncOutcome) -> (Watchdog<MockTouchpad>, Arc<Mutex<Vec<bool>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let watchdog = Watchdog::new(
            MockTouchpad {
                calls: Arc::clone(&calls),
                outcome,
            },
            true,
        );
        (watchdog, calls)
    }

    #[test]
    fn layer_state_drives_desired_touchpad_state() {
        let (watchdog, calls) = mock(SyncOutcome::InSync);
        watchdog.enforce_now();
        watchdog.set_layer_active(true);
        assert!(watchdog.layer_active());
        watchdog.set_layer_active(false);
        assert!(!watchdog.layer_active());
        let Ok(calls) = calls.lock() else {
            panic!("mock call log poisoned");
        };
        assert_eq!(*calls, [false, true, false]);
    }

    #[test]
    fn alternating_layer_changes_do_not_trigger_failure_backoff() {
        let (watchdog, _) = mock(SyncOutcome::Corrected);
        for active in [true, false, true, false, true, false] {
            watchdog.layer_active.store(active, Ordering::Relaxed);
            watchdog.last_attempt_ms.store(0, Ordering::Relaxed);
            assert_eq!(watchdog.sync_locked(false), SyncAttempt::Corrected);
        }
        assert_eq!(watchdog.backoff_until_ms.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn repeated_corrections_for_the_same_state_trigger_backoff() {
        let (watchdog, _) = mock(SyncOutcome::Corrected);
        watchdog.layer_active.store(true, Ordering::Relaxed);
        for _ in 0..=usize::from(FAILURE_BACKOFF_THRESHOLD) {
            watchdog.last_attempt_ms.store(0, Ordering::Relaxed);
            assert_eq!(watchdog.sync_locked(false), SyncAttempt::Corrected);
        }
        assert!(watchdog.backoff_until_ms.load(Ordering::Relaxed) > 0);
        watchdog.last_attempt_ms.store(0, Ordering::Relaxed);
        assert_eq!(watchdog.sync_locked(true), SyncAttempt::Deferred);
    }

    #[test]
    fn turning_off_uses_only_a_short_backoff() {
        let (watchdog, _) = mock(SyncOutcome::Corrected);
        watchdog.layer_active.store(false, Ordering::Relaxed);
        for _ in 0..=usize::from(FAILURE_BACKOFF_THRESHOLD) {
            watchdog.last_attempt_ms.store(0, Ordering::Relaxed);
            assert_eq!(watchdog.sync_locked(false), SyncAttempt::Corrected);
        }
        let backoff_until = watchdog.backoff_until_ms.load(Ordering::Relaxed);
        assert!(backoff_until > 0);
        assert!(backoff_until <= now_ms().saturating_add(SAFE_FAILURE_BACKOFF_MS));
    }

    #[test]
    fn a_new_layer_state_clears_backoff() {
        let (watchdog, _) = mock(SyncOutcome::Corrected);
        watchdog.backoff_until_ms.store(u64::MAX, Ordering::Relaxed);
        watchdog.last_attempt_ms.store(0, Ordering::Relaxed);
        watchdog.set_layer_active(true);
        assert_eq!(watchdog.backoff_until_ms.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn unmanaged_watchdog_leaves_the_touchpad_alone() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let watchdog = Watchdog::new(
            MockTouchpad {
                calls: Arc::clone(&calls),
                outcome: SyncOutcome::InSync,
            },
            false,
        );
        watchdog.enforce_now();
        watchdog.set_layer_active(true);
        watchdog.set_layer_active(false);
        let Ok(calls) = calls.lock() else {
            panic!("mock call log poisoned");
        };
        assert!(calls.is_empty());
    }

    #[test]
    fn disabling_performs_a_final_off_check() {
        let (watchdog, calls) = mock(SyncOutcome::InSync);
        watchdog.set_managed(false);
        watchdog.set_layer_active(true);
        watchdog.enforce_now();
        let Ok(calls) = calls.lock() else {
            panic!("mock call log poisoned");
        };
        assert_eq!(*calls, [false]);
    }

    #[test]
    fn enabling_enforces_off_before_the_layer_is_used() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let watchdog = Watchdog::new(
            MockTouchpad {
                calls: Arc::clone(&calls),
                outcome: SyncOutcome::InSync,
            },
            false,
        );
        watchdog.set_managed(true);
        let Ok(calls) = calls.lock() else {
            panic!("mock call log poisoned");
        };
        assert_eq!(*calls, [false]);
    }

    #[test]
    fn stop_is_observable() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let watchdog = Watchdog::new(
            MockTouchpad {
                calls,
                outcome: SyncOutcome::InSync,
            },
            true,
        );
        watchdog.stop();
        let _ = watchdog.touchpad_available();
    }
}
