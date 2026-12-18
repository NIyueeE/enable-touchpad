//! Touchpad state watchdog.
//!
//! The input engine reports when the touchpad layer is active. The watchdog
//! keeps the desired touchpad state in sync with that layer: on while the
//! layer is held, off otherwise. All policy lives here; the platform-specific
//! mechanism stays behind [`Touchpad`].

use crate::touchpad::{SyncOutcome, Touchpad};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How often the watchdog samples the touchpad state.
const WATCHDOG_INTERVAL: Duration = Duration::from_millis(1200);
/// A correction may take a moment to reflect in the system state.
const SETTLE_MS: u64 = 400;
/// After this many consecutive failed corrections, pause idle retries.
const FAILURE_BACKOFF_THRESHOLD: u8 = 3;
/// How long idle corrections are paused after repeated failures.
const FAILURE_BACKOFF_MS: u64 = 60_000;

/// Desired-state watchdog for one [`Touchpad`].
pub struct Watchdog<T: Touchpad> {
    touchpad: T,
    layer_active: AtomicBool,
    last_attempt_ms: AtomicU64,
    consecutive_failures: AtomicU8,
    backoff_until_ms: AtomicU64,
    unavailable: AtomicBool,
}

impl<T: Touchpad> Watchdog<T> {
    /// Create a watchdog with the layer initially inactive.
    pub fn new(touchpad: T) -> Self {
        Self {
            touchpad,
            layer_active: AtomicBool::new(false),
            last_attempt_ms: AtomicU64::new(0),
            consecutive_failures: AtomicU8::new(0),
            backoff_until_ms: AtomicU64::new(0),
            unavailable: AtomicBool::new(false),
        }
    }

    /// Report that the touchpad layer became active or inactive.
    pub fn set_layer_active(&self, active: bool) {
        self.layer_active.store(active, Ordering::Relaxed);
        self.sync_desired(false);
    }

    /// Enforce the current desired state immediately.
    ///
    /// This is also what the watchdog loop does when it starts, so the
    /// touchpad is turned off at startup rather than after the first interval.
    pub fn enforce_now(&self) {
        self.sync_desired(false);
    }

    /// Run the watchdog on the current thread.
    ///
    /// Layer events arrive immediately; the periodic tick keeps the touchpad
    /// off outside the layer and corrects state drift.
    pub fn run(&self, layer_events: &Receiver<bool>) {
        self.enforce_now();
        loop {
            match layer_events.recv_timeout(WATCHDOG_INTERVAL) {
                Ok(active) => self.set_layer_active(active),
                Err(RecvTimeoutError::Timeout) => self.sync_desired(true),
                Err(RecvTimeoutError::Disconnected) => {
                    // The engine died, so the layer can no longer be active.
                    // Force the safe off state and avoid a busy loop:
                    // `recv_timeout` returns Disconnected immediately once
                    // the sender is gone.
                    self.layer_active.store(false, Ordering::Relaxed);
                    self.sync_desired(false);
                    std::thread::sleep(WATCHDOG_INTERVAL);
                }
            }
        }
    }

    /// Apply the desired state, guarding against stale post-tap reads and,
    /// for periodic ticks, against a failure backoff.
    fn sync_desired(&self, respect_backoff: bool) {
        if self.unavailable.load(Ordering::Relaxed) {
            return;
        }
        let now = now_ms();
        if respect_backoff && now < self.backoff_until_ms.load(Ordering::Relaxed) {
            return;
        }
        if now.saturating_sub(self.last_attempt_ms.load(Ordering::Relaxed)) < SETTLE_MS {
            return;
        }
        let desired = self.layer_active.load(Ordering::Relaxed);
        match self.touchpad.sync(desired) {
            Ok(SyncOutcome::InSync) => {
                self.consecutive_failures.store(0, Ordering::Relaxed);
            }
            Ok(SyncOutcome::Corrected) => {
                self.record_attempt(now);
                log::info!("touchpad state corrected to on={desired}");
                self.record_failure(now);
            }
            Ok(SyncOutcome::Unsupported) => {
                if !self.unavailable.swap(true, Ordering::Relaxed) {
                    log::warn!("touchpad control unavailable on this system; watchdog disabled");
                }
            }
            Err(error) => {
                self.record_attempt(now);
                log::error!("touchpad sync failed: {error}");
                self.record_failure(now);
            }
        }
    }

    fn record_attempt(&self, now: u64) {
        self.last_attempt_ms.store(now, Ordering::Relaxed);
    }

    fn record_failure(&self, now: u64) {
        let failures = self.consecutive_failures.fetch_add(1, Ordering::Relaxed) + 1;
        if failures >= FAILURE_BACKOFF_THRESHOLD {
            self.consecutive_failures.store(0, Ordering::Relaxed);
            self.backoff_until_ms
                .store(now + FAILURE_BACKOFF_MS, Ordering::Relaxed);
            log::warn!(
                "touchpad corrections did not stick after {failures} attempts; \
                 pausing idle retries for 60s"
            );
        }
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
    use super::{SyncOutcome, Touchpad, Watchdog};
    use crate::error::BackendError;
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

    #[test]
    fn layer_state_drives_desired_touchpad_state() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let watchdog = Watchdog::new(MockTouchpad {
            calls: Arc::clone(&calls),
            outcome: SyncOutcome::InSync,
        });
        watchdog.enforce_now();
        watchdog.set_layer_active(true);
        watchdog.set_layer_active(false);
        let Ok(calls) = calls.lock() else {
            panic!("mock call log poisoned");
        };
        assert_eq!(*calls, [false, true, false]);
    }
}
