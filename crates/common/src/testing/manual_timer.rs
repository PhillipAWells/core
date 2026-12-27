//! The deterministic timer for tests.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use crate::clock::{Clock, ManualClock};
use crate::resilience::{SleepFuture, Timer};

/// Registered sleepers keyed by `(deadline, creation order)`, with the waker of the last poll.
#[derive(Debug, Default)]
struct State {
    next_seq: u64,
    sleepers: BTreeMap<(u64, u64), Option<Waker>>,
}

#[derive(Debug)]
struct Shared {
    clock: Arc<ManualClock>,
    state: Mutex<State>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A [`Timer`] driven by a [`ManualClock`]: a sleep completes when the clock reaches its
/// deadline, never earlier and never by real time passing.
///
/// [`advance`](Self::advance) moves the clock and wakes the sleepers that are due, ordered by
/// deadline and, for equal deadlines, by the order in which `sleep` was called. A sleeper that
/// is dropped is deregistered and never woken. A clone shares the clock and the sleepers.
///
/// The deadline is taken from the clock's monotonic timeline when `sleep` is called, so a sleep
/// of zero completes on its first poll. Advancing the clock directly instead of through the
/// timer does not wake anyone until [`wake_due`](Self::wake_due) is called or the sleeper is
/// polled again.
///
/// ```
/// use std::pin::pin;
/// use std::sync::Arc;
/// use std::task::{Context, Poll, Waker};
/// use std::time::Duration;
/// use pawells_common::clock::ManualClock;
/// use pawells_common::resilience::Timer;
/// use pawells_common::testing::ManualTimer;
///
/// let timer = ManualTimer::new(Arc::new(ManualClock::new(0)));
/// let mut sleep = pin!(timer.sleep(Duration::from_secs(5)));
/// let mut cx = Context::from_waker(Waker::noop());
///
/// assert_eq!(sleep.as_mut().poll(&mut cx), Poll::Pending);
/// timer.advance(Duration::from_secs(5));
/// assert_eq!(sleep.as_mut().poll(&mut cx), Poll::Ready(()));
/// ```
#[derive(Debug, Clone)]
pub struct ManualTimer {
    shared: Arc<Shared>,
}

impl ManualTimer {
    /// A timer whose sleeps are measured on the monotonic timeline of `clock`.
    #[must_use]
    pub fn new(clock: Arc<ManualClock>) -> Self {
        Self {
            shared: Arc::new(Shared {
                clock,
                state: Mutex::new(State::default()),
            }),
        }
    }

    /// The clock that drives this timer.
    #[must_use]
    pub fn clock(&self) -> &ManualClock {
        &self.shared.clock
    }

    /// Advances the clock by `by` and wakes the sleepers that are now due, in deadline order.
    pub fn advance(&self, by: Duration) {
        self.shared.clock.advance(by);
        self.wake_due();
    }

    /// Wakes, in deadline order, the sleepers whose deadline the clock has reached, and returns
    /// how many wakers were called. A sleeper is woken once per poll.
    pub fn wake_due(&self) -> usize {
        let now = self.shared.clock.monotonic_nanos();
        let due: Vec<Waker> = {
            let mut state = self.shared.lock();
            state
                .sleepers
                .range_mut(..=(now, u64::MAX))
                .filter_map(|(_, waker)| waker.take())
                .collect()
        };
        let woken = due.len();
        for waker in due {
            waker.wake();
        }
        woken
    }

    /// The number of sleeps that are created, not yet completed and not dropped.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.shared.lock().sleepers.len()
    }
}

impl Timer for ManualTimer {
    fn sleep(&self, duration: Duration) -> SleepFuture {
        let now = self.shared.clock.monotonic_nanos();
        let wait = u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX);
        let deadline = now.saturating_add(wait);
        let mut state = self.shared.lock();
        let seq = state.next_seq;
        state.next_seq = seq.saturating_add(1);
        state.sleepers.insert((deadline, seq), None);
        drop(state);
        Box::pin(ManualSleep {
            shared: Arc::clone(&self.shared),
            key: (deadline, seq),
        })
    }
}

/// One registered sleep; dropping it removes the registration.
struct ManualSleep {
    shared: Arc<Shared>,
    key: (u64, u64),
}

impl Future for ManualSleep {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let now = self.shared.clock.monotonic_nanos();
        let mut state = self.shared.lock();
        if now >= self.key.0 {
            state.sleepers.remove(&self.key);
            return Poll::Ready(());
        }
        if let Some(slot) = state.sleepers.get_mut(&self.key) {
            *slot = Some(cx.waker().clone());
        }
        Poll::Pending
    }
}

impl Drop for ManualSleep {
    fn drop(&mut self) {
        self.shared.lock().sleepers.remove(&self.key);
    }
}
