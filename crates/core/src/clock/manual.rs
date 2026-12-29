//! The deterministic clock for tests and simulation.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::Clock;

/// A clock that only moves when told to.
///
/// [`advance`](Self::advance) moves both timelines forward; [`set_unix_nanos`](Self::set_unix_nanos)
/// moves only the wall clock, which may go backwards, while the monotonic timeline never does.
/// All arithmetic saturates: advancing past the `i64` or `u64` bound pins the value there.
/// Both timelines sit behind one lock, so `advance` moves them together: no reader sees one
/// advanced without the other. A `ManualClock` is `Send + Sync` and can be shared through an
/// `Arc`.
#[derive(Debug, Default)]
pub struct ManualClock {
    state: Mutex<Timelines>,
}

#[derive(Debug, Default, Clone, Copy)]
struct Timelines {
    unix_nanos: i64,
    monotonic: u64,
}

impl ManualClock {
    /// A clock whose wall time is `unix_nanos` and whose monotonic timeline starts at zero.
    #[must_use]
    pub fn new(unix_nanos: i64) -> Self {
        Self {
            state: Mutex::new(Timelines {
                unix_nanos,
                monotonic: 0,
            }),
        }
    }

    /// The state; a poisoned lock is recovered, since every update leaves it consistent.
    fn lock(&self) -> MutexGuard<'_, Timelines> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves both timelines forward by `by`, atomically with respect to readers. A `Duration`
    /// cannot be negative, so time never runs backwards through this method.
    pub fn advance(&self, by: Duration) {
        let nanos = by.as_nanos();
        let wide = u64::try_from(nanos).unwrap_or(u64::MAX);
        let signed = i64::try_from(nanos).unwrap_or(i64::MAX);
        let mut state = self.lock();
        state.monotonic = state.monotonic.saturating_add(wide);
        state.unix_nanos = state.unix_nanos.saturating_add(signed);
    }

    /// Sets the wall clock. The monotonic timeline is unchanged.
    pub fn set_unix_nanos(&self, unix_nanos: i64) {
        self.lock().unix_nanos = unix_nanos;
    }

    /// Both timelines read under one lock: `(now_unix_nanos, monotonic_nanos)`.
    #[must_use]
    pub fn snapshot(&self) -> (i64, u64) {
        let state = *self.lock();
        (state.unix_nanos, state.monotonic)
    }
}

impl Clock for ManualClock {
    fn now_unix_nanos(&self) -> i64 {
        self.lock().unix_nanos
    }

    fn monotonic_nanos(&self) -> u64 {
        self.lock().monotonic
    }
}
