//! A thread-safe circuit breaker.

use std::fmt;
use std::future::{Future, poll_fn};
use std::pin::pin;
#[cfg(feature = "clock")]
use std::sync::Arc;
use std::sync::Mutex;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

#[cfg(feature = "clock")]
use crate::clock::Clock;

use crate::resilience::error::{CircuitError, ResilienceError};
use crate::sync::lock;

/// The state of a [`CircuitBreaker`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CircuitState {
    /// Calls flow; consecutive failures are counted.
    Closed,
    /// Calls are rejected until the reset timeout has elapsed.
    Open,
    /// Calls flow as probes; successes close the circuit, any failure reopens it.
    HalfOpen,
}

/// Thresholds and timing for a [`CircuitBreaker`].
///
/// ```
/// use pawells_common::resilience::CircuitBreakerConfig;
/// use std::time::Duration;
///
/// let config = CircuitBreakerConfig::default();
/// assert_eq!(config.failure_threshold, 5);
/// assert_eq!(config.reset_timeout, Duration::from_secs(30));
/// assert_eq!(config.success_threshold, 1);
/// assert_eq!(config.max_half_open_probes, Some(1));
/// ```
///
/// The struct is `#[non_exhaustive]`: build it from [`Default`] and the `with_*` methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct CircuitBreakerConfig {
    /// Consecutive failures in the closed state that open the circuit. At least 1.
    pub failure_threshold: u32,
    /// How long the circuit stays open before it becomes half-open.
    pub reset_timeout: Duration,
    /// Successes in the half-open state that close the circuit. At least 1.
    pub success_threshold: u32,
    /// Most probes [`CircuitBreaker::call`] and [`CircuitBreaker::call_async`] run at once
    /// while half-open; further calls are rejected with [`CircuitError::Open`] until a probe
    /// finishes. The default, `Some(1)`, sends one probe at a time so a recovering dependency
    /// is not hit by a herd of callers; `None` does not limit probes. When set, at least 1.
    pub max_half_open_probes: Option<u32>,
}

impl Default for CircuitBreakerConfig {
    /// 5 failures, 30 s reset timeout, 1 success, 1 half-open probe at a time.
    fn default() -> Self {
        Self {
            failure_threshold: 5,
            reset_timeout: Duration::from_secs(30),
            success_threshold: 1,
            max_half_open_probes: Some(1),
        }
    }
}

impl CircuitBreakerConfig {
    /// Sets the failure threshold.
    #[must_use]
    pub fn with_failure_threshold(mut self, failure_threshold: u32) -> Self {
        self.failure_threshold = failure_threshold;
        self
    }

    /// Sets the reset timeout.
    #[must_use]
    pub fn with_reset_timeout(mut self, reset_timeout: Duration) -> Self {
        self.reset_timeout = reset_timeout;
        self
    }

    /// Sets the success threshold.
    #[must_use]
    pub fn with_success_threshold(mut self, success_threshold: u32) -> Self {
        self.success_threshold = success_threshold;
        self
    }

    /// Sets the most concurrent half-open probes admitted by `call`/`call_async`; `None`
    /// removes the limit.
    #[must_use]
    pub fn with_max_half_open_probes(mut self, max_half_open_probes: Option<u32>) -> Self {
        self.max_half_open_probes = max_half_open_probes;
        self
    }

    /// Checks the settings.
    ///
    /// # Errors
    ///
    /// [`ResilienceError::InvalidConfig`] if either threshold is zero or
    /// `max_half_open_probes` is `Some(0)`.
    ///
    /// ```
    /// use pawells_common::resilience::CircuitBreakerConfig;
    ///
    /// assert!(CircuitBreakerConfig::default().validate().is_ok());
    /// assert!(CircuitBreakerConfig::default().with_failure_threshold(0).validate().is_err());
    /// ```
    pub fn validate(&self) -> Result<(), ResilienceError> {
        if self.failure_threshold == 0 {
            return Err(ResilienceError::InvalidConfig {
                setting: "circuit breaker failure threshold",
                requirement: "must be at least 1",
            });
        }
        if self.success_threshold == 0 {
            return Err(ResilienceError::InvalidConfig {
                setting: "circuit breaker success threshold",
                requirement: "must be at least 1",
            });
        }
        if self.max_half_open_probes == Some(0) {
            return Err(ResilienceError::InvalidConfig {
                setting: "circuit breaker max half-open probes",
                requirement: "must be at least 1",
            });
        }
        Ok(())
    }
}

#[derive(Debug)]
struct Inner {
    state: CircuitState,
    failures: u32,
    successes: u32,
    /// Monotonic nanoseconds at which the circuit opened; `None` when it is not open, or when it
    /// opened through a plain form with no time source (the reset timeout then counts as
    /// elapsed).
    opened_at: Option<u64>,
    /// Half-open probes admitted by `call`/`call_async` in the current epoch that have not
    /// finished yet.
    probes: u32,
    /// Incremented on every state transition; identifies the period a call was admitted in.
    epoch: u64,
}

impl Inner {
    const fn closed() -> Self {
        Self {
            state: CircuitState::Closed,
            failures: 0,
            successes: 0,
            opened_at: None,
            probes: 0,
            epoch: 0,
        }
    }

    /// Moves an open circuit to half-open once the reset timeout has elapsed. With no time
    /// (`now` is `None`) or no recorded opening time, the timeout counts as elapsed.
    fn refresh(&mut self, now: Option<u64>, reset_timeout: u64) {
        if self.state != CircuitState::Open {
            return;
        }
        let elapsed = match (now, self.opened_at) {
            (Some(now), Some(opened)) => now.saturating_sub(opened),
            _ => u64::MAX,
        };
        if elapsed >= reset_timeout {
            self.state = CircuitState::HalfOpen;
            self.successes = 0;
            self.probes = 0;
            self.epoch = self.epoch.wrapping_add(1);
        }
    }

    fn open(&mut self, now: Option<u64>) {
        self.state = CircuitState::Open;
        self.opened_at = now;
        self.failures = 0;
        self.successes = 0;
        self.probes = 0;
        self.epoch = self.epoch.wrapping_add(1);
    }

    fn close(&mut self) {
        self.state = CircuitState::Closed;
        self.opened_at = None;
        self.failures = 0;
        self.successes = 0;
        self.probes = 0;
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Applies a success to the (already refreshed) state.
    fn apply_success(&mut self, success_threshold: u32) {
        if self.state == CircuitState::HalfOpen {
            self.successes = self.successes.saturating_add(1);
            if self.successes >= success_threshold {
                self.close();
            }
        } else {
            self.failures = 0;
        }
    }

    /// Applies a failure to the (already refreshed) state.
    fn apply_failure(&mut self, now: Option<u64>, failure_threshold: u32) {
        match self.state {
            CircuitState::HalfOpen => self.open(now),
            CircuitState::Closed => {
                self.failures = self.failures.saturating_add(1);
                if self.failures >= failure_threshold {
                    self.open(now);
                }
            }
            CircuitState::Open => {}
        }
    }
}

/// Tracks one admitted call and records a failure if the call panics.
///
/// `running` is set only while user code runs (`op()`, and each poll of its future) and is
/// cleared as soon as that code returns. If the guard is dropped while `running` is still set,
/// the user code never returned, so it panicked: a failure is recorded. Any other drop (a
/// cancelled future, or a drop during some unrelated unwinding) records nothing.
/// [`Admission::finish`] records the normal outcome. Every exit releases the half-open probe
/// slot the call held.
struct Admission<'a> {
    breaker: &'a CircuitBreaker,
    epoch: u64,
    probe: bool,
    running: bool,
}

impl<'a> Admission<'a> {
    fn new(breaker: &'a CircuitBreaker, admitted: Admitted) -> Self {
        Self {
            breaker,
            epoch: admitted.epoch,
            probe: admitted.probe,
            running: false,
        }
    }

    /// Records the outcome of the admitted call and consumes the guard.
    fn finish(mut self, success: bool) {
        self.running = false;
        self.breaker
            .record_for(self.epoch, self.probe, Some(success), self.breaker.now());
        self.probe = false;
    }
}

impl Drop for Admission<'_> {
    fn drop(&mut self) {
        if self.running {
            self.breaker
                .record_for(self.epoch, self.probe, Some(false), self.breaker.now());
        } else if self.probe {
            self.breaker
                .record_for(self.epoch, true, None, self.breaker.now());
        }
    }
}

/// The result of a successful admission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Admitted {
    /// The epoch the call was admitted in.
    epoch: u64,
    /// Whether the call holds a half-open probe slot.
    probe: bool,
}

/// A closed / open / half-open circuit breaker.
///
/// - **Closed**: failures are counted; `failure_threshold` consecutive failures open the
///   circuit. A success resets the count.
/// - **Open**: requests are rejected until `reset_timeout` has elapsed since the circuit
///   opened, after which it is half-open. Failures recorded while open are ignored.
/// - **Half-open**: requests are allowed; `success_threshold` successes close the circuit, any
///   failure reopens it and restarts the timeout. One probe at a time runs through
///   [`call`](Self::call)/[`call_async`](Self::call_async) by default;
///   [`CircuitBreakerConfig::max_half_open_probes`] changes the limit, and only `None` removes it.
///
/// The breaker is `Send + Sync`; share it behind an `Arc`.
///
/// # Time
///
/// The state machine runs on a monotonic timeline of `u64` nanoseconds. Every method that
/// depends on time has an `*_at_nanos` form taking a point on that timeline; it is the core
/// path, needs no feature, builds on every target (including `wasm32-unknown-unknown`) and is
/// deterministic to test. Only differences between values matter. Callers pass a
/// non-decreasing sequence from one source; a value earlier than the circuit's opening counts
/// as no time elapsed.
///
/// The plain forms ([`state`](Self::state), [`allows_request`](Self::allows_request),
/// [`record_success`](Self::record_success), [`record_failure`](Self::record_failure),
/// [`call`](Self::call), [`call_async`](Self::call_async)) read the time themselves:
///
/// - A breaker built with `CircuitBreaker::with_clock` (feature `clock`) reads
///   `Clock::monotonic_nanos`.
/// - Any other breaker reads `Instant::now` on native targets.
/// - On `wasm32` [`CircuitBreaker::new`] fails and `Default` does not exist, because there is
///   no `Instant`: build the breaker with `with_clock` (real reset timeout) or with
///   [`with_external_time`](Self::with_external_time) and the `*_at_nanos` forms. The plain
///   forms of an externally timed breaker have no time source on `wasm32`: they treat the reset
///   timeout as already elapsed, so an open circuit is half-open at the next plain read and only
///   the half-open probe limit ([`CircuitBreakerConfig::max_half_open_probes`]) throttles calls
///   after a trip.
///
/// The `*_at(Instant)` forms (native targets only, not compiled on `wasm32`) are thin wrappers
/// over the `*_at_nanos` forms: the first `Instant` a breaker sees becomes nanosecond zero of
/// its `Instant` timeline and later instants are offsets from it, with earlier ones counting as
/// zero. Use one time source per breaker: do not mix `Instant`, `*_at_nanos` and clock timelines
/// on the same breaker.
///
/// Reading the state through [`state`](Self::state) or [`allows_request`](Self::allows_request)
/// performs the open-to-half-open transition.
///
/// # Cost
///
/// All state sits behind one `Mutex`. A [`call`](Self::call) or [`call_async`](Self::call_async)
/// locks it twice (admission, then the outcome) and reads the time twice; the lock is never held
/// while the wrapped operation runs. That fits the intended use: guarding calls to a remote
/// dependency, where each call costs far more than two uncontended lock acquisitions. A breaker
/// shared by many threads that make very short calls at a high rate contends on the lock; there
/// is no lock-free fast path for the closed state, so give each hot path its own breaker or
/// measure before sharing one.
///
/// ```
/// use pawells_common::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitState};
///
/// let breaker = CircuitBreaker::new(CircuitBreakerConfig::default().with_failure_threshold(2))?;
/// let start = 1_000_000_000_u64;
/// breaker.record_failure_at_nanos(start);
/// breaker.record_failure_at_nanos(start);
/// assert_eq!(breaker.state_at_nanos(start), CircuitState::Open);
/// assert!(!breaker.allows_request_at_nanos(start));
///
/// let later = start + 30_000_000_000;
/// assert_eq!(breaker.state_at_nanos(later), CircuitState::HalfOpen);
/// breaker.record_success_at_nanos(later);
/// assert_eq!(breaker.state_at_nanos(later), CircuitState::Closed);
/// # Ok::<(), pawells_common::resilience::ResilienceError>(())
/// ```
pub struct CircuitBreaker {
    config: CircuitBreakerConfig,
    inner: Mutex<Inner>,
    /// The time source of the plain forms, when built with `with_clock`.
    #[cfg(feature = "clock")]
    clock: Option<Arc<dyn Clock + Send + Sync>>,
    /// The first `Instant` seen: nanosecond zero of the `Instant` timeline.
    #[cfg(not(target_arch = "wasm32"))]
    anchor: OnceLock<Instant>,
}

impl fmt::Debug for CircuitBreaker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("CircuitBreaker");
        debug
            .field("config", &self.config)
            .field("inner", &self.inner);
        #[cfg(feature = "clock")]
        debug.field("clock", &self.clock.as_ref().map(|_| "dyn Clock"));
        debug.finish_non_exhaustive()
    }
}

/// Not available on `wasm32`, where a breaker needs an explicit time source
/// (`with_clock` or [`CircuitBreaker::with_external_time`]).
#[cfg(not(target_arch = "wasm32"))]
impl Default for CircuitBreaker {
    /// A closed breaker with the default [`CircuitBreakerConfig`].
    fn default() -> Self {
        Self::build(CircuitBreakerConfig::default())
    }
}

/// The time source of the plain forms of a breaker built without a `Clock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FallbackSource {
    /// `std::time::Instant` (native targets).
    Instant,
    /// No time source (wasm32): the plain forms read no time, and an open circuit counts its
    /// reset timeout as elapsed, so it is half-open at the next plain read and never stuck open.
    Unavailable,
}

/// Chooses the fallback time source: no `Instant` exists on wasm32.
const fn fallback_source(wasm32: bool) -> FallbackSource {
    if wasm32 {
        FallbackSource::Unavailable
    } else {
        FallbackSource::Instant
    }
}

/// Whole nanoseconds of `duration`, saturating at `u64::MAX`.
fn duration_nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
}

impl CircuitBreaker {
    fn build(config: CircuitBreakerConfig) -> Self {
        Self {
            config,
            inner: Mutex::new(Inner::closed()),
            #[cfg(feature = "clock")]
            clock: None,
            #[cfg(not(target_arch = "wasm32"))]
            anchor: OnceLock::new(),
        }
    }

    /// Creates a closed breaker whose plain time-dependent methods read `Instant::now`.
    ///
    /// On `wasm32` there is no `Instant`, so this always fails there: build the breaker with
    /// `with_clock` (feature `clock`), or with
    /// [`with_external_time`](Self::with_external_time) when the caller supplies the time through
    /// the `*_at_nanos` forms.
    ///
    /// # Errors
    ///
    /// [`ResilienceError::InvalidConfig`] if the configuration fails
    /// [`CircuitBreakerConfig::validate`], or on `wasm32` because the breaker would have no time
    /// source.
    pub fn new(config: CircuitBreakerConfig) -> Result<Self, ResilienceError> {
        config.validate()?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            Ok(Self::build(config))
        }
        #[cfg(target_arch = "wasm32")]
        {
            Err(ResilienceError::InvalidConfig {
                setting: "circuit breaker time source",
                requirement: "needs a clock on wasm32; use with_clock or with_external_time",
            })
        }
    }

    /// Creates a closed breaker for a caller that supplies the time itself through the
    /// `*_at_nanos` forms. It builds on every target, including `wasm32-unknown-unknown`.
    ///
    /// The plain forms ([`state`](Self::state), [`call`](Self::call) and the others) of such a
    /// breaker read `Instant::now` on native targets; on `wasm32` they have no time source and
    /// treat the reset timeout as elapsed (see [Time](Self#time)), so use the `*_at_nanos` forms
    /// there.
    ///
    /// # Errors
    ///
    /// [`ResilienceError::InvalidConfig`] if the configuration fails
    /// [`CircuitBreakerConfig::validate`].
    ///
    /// ```
    /// use pawells_common::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitState};
    ///
    /// let breaker = CircuitBreaker::with_external_time(
    ///     CircuitBreakerConfig::default().with_failure_threshold(1),
    /// )?;
    /// breaker.record_failure_at_nanos(0);
    /// assert_eq!(breaker.state_at_nanos(0), CircuitState::Open);
    /// # Ok::<(), pawells_common::resilience::ResilienceError>(())
    /// ```
    pub fn with_external_time(config: CircuitBreakerConfig) -> Result<Self, ResilienceError> {
        config.validate()?;
        Ok(Self::build(config))
    }

    /// Creates a closed breaker whose plain time-dependent methods read
    /// [`Clock::monotonic_nanos`] of `clock`, so the breaker needs no `std::time::Instant`
    /// and works on `wasm32-unknown-unknown`.
    ///
    /// The clock is shared as `Arc<dyn Clock + Send + Sync>` so the breaker stays
    /// `Send + Sync`; [`ManualClock`](crate::clock::ManualClock) qualifies. Do not mix the
    /// `*_at_nanos` forms with a different time source on the same breaker.
    ///
    /// Available with the `clock` feature.
    ///
    /// # Errors
    ///
    /// [`ResilienceError::InvalidConfig`] if the configuration fails
    /// [`CircuitBreakerConfig::validate`].
    ///
    /// ```
    /// use pawells_common::clock::ManualClock;
    /// use pawells_common::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitState};
    /// use std::sync::Arc;
    /// use std::time::Duration;
    ///
    /// let clock = Arc::new(ManualClock::new(0));
    /// let breaker = CircuitBreaker::with_clock(
    ///     CircuitBreakerConfig::default().with_failure_threshold(1),
    ///     clock.clone(),
    /// )?;
    /// breaker.record_failure();
    /// assert_eq!(breaker.state(), CircuitState::Open);
    /// clock.advance(Duration::from_secs(30));
    /// assert_eq!(breaker.state(), CircuitState::HalfOpen);
    /// breaker.record_success();
    /// assert_eq!(breaker.state(), CircuitState::Closed);
    /// # Ok::<(), pawells_common::resilience::ResilienceError>(())
    /// ```
    #[cfg(feature = "clock")]
    pub fn with_clock(
        config: CircuitBreakerConfig,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, ResilienceError> {
        let mut breaker = Self::with_external_time(config)?;
        breaker.clock = Some(clock);
        Ok(breaker)
    }

    /// The configuration the breaker was created with.
    #[must_use]
    pub fn config(&self) -> &CircuitBreakerConfig {
        &self.config
    }

    /// The reset timeout in nanoseconds.
    fn reset_nanos(&self) -> u64 {
        duration_nanos(self.config.reset_timeout)
    }

    /// The current point on the breaker's timeline for the plain forms, or `None` when the
    /// breaker has no time source (wasm32 without a clock).
    fn now(&self) -> Option<u64> {
        #[cfg(feature = "clock")]
        if let Some(clock) = &self.clock {
            return Some(clock.monotonic_nanos());
        }
        self.fallback_now(fallback_source(cfg!(target_arch = "wasm32")))
    }

    /// The time of the plain forms without a `Clock`, read from `source`.
    fn fallback_now(&self, source: FallbackSource) -> Option<u64> {
        match source {
            FallbackSource::Unavailable => None,
            FallbackSource::Instant => self.instant_now_nanos(),
        }
    }

    /// `Instant::now()` on the `Instant` timeline; `None` on wasm32, where there is no `Instant`
    /// (never selected there).
    fn instant_now_nanos(&self) -> Option<u64> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Some(self.instant_nanos(Instant::now()))
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    /// Maps `at` onto the `Instant` timeline, whose zero is the first `Instant` seen.
    #[cfg(not(target_arch = "wasm32"))]
    fn instant_nanos(&self, at: Instant) -> u64 {
        let anchor = *self.anchor.get_or_init(|| at);
        duration_nanos(at.saturating_duration_since(anchor))
    }

    /// The current state, at the current time (see [Time](Self#time)).
    #[must_use]
    pub fn state(&self) -> CircuitState {
        self.state_with(self.now())
    }

    /// The state at `now` nanoseconds. An open circuit whose reset timeout has elapsed becomes
    /// half-open.
    #[must_use]
    pub fn state_at_nanos(&self, now: u64) -> CircuitState {
        self.state_with(Some(now))
    }

    /// The state at `now`, or with the reset timeout counted as elapsed when `now` is `None`.
    fn state_with(&self, now: Option<u64>) -> CircuitState {
        let mut inner = lock(&self.inner);
        inner.refresh(now, self.reset_nanos());
        inner.state
    }

    /// The state at `now`: [`state_at_nanos`](Self::state_at_nanos) on the `Instant` timeline.
    /// Not compiled on `wasm32`.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn state_at(&self, now: Instant) -> CircuitState {
        self.state_at_nanos(self.instant_nanos(now))
    }

    /// Whether a request may proceed now: `true` unless the circuit is open, or half-open with
    /// every probe slot ([`CircuitBreakerConfig::max_half_open_probes`]) taken.
    #[must_use]
    pub fn allows_request(&self) -> bool {
        self.allows_request_with(self.now())
    }

    /// Whether a request may proceed at `now` nanoseconds.
    #[must_use]
    pub fn allows_request_at_nanos(&self, now: u64) -> bool {
        self.allows_request_with(Some(now))
    }

    /// Whether a request may proceed at `now` (`None`: no time source).
    fn allows_request_with(&self, now: Option<u64>) -> bool {
        let mut inner = lock(&self.inner);
        inner.refresh(now, self.reset_nanos());
        self.has_room(&inner)
    }

    /// Whether a request may proceed at `now`:
    /// [`allows_request_at_nanos`](Self::allows_request_at_nanos) on the `Instant` timeline.
    /// Not compiled on `wasm32`.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn allows_request_at(&self, now: Instant) -> bool {
        self.allows_request_at_nanos(self.instant_nanos(now))
    }

    /// Whether the refreshed state lets another call in.
    fn has_room(&self, inner: &Inner) -> bool {
        match inner.state {
            CircuitState::Open => false,
            CircuitState::HalfOpen => self
                .config
                .max_half_open_probes
                .is_none_or(|max| inner.probes < max),
            CircuitState::Closed => true,
        }
    }

    /// Records a successful call, now.
    ///
    /// Outcomes recorded directly are attributed by arrival time: they apply to whatever state
    /// the circuit is in when they arrive. Callers that bypass [`call`](Self::call) manage
    /// admission themselves.
    pub fn record_success(&self) {
        self.record_success_with(self.now());
    }

    /// Records a successful call at `now` nanoseconds: resets the failure count when closed,
    /// counts toward closing when half-open. Attributed by arrival time, like
    /// [`record_success`](Self::record_success).
    pub fn record_success_at_nanos(&self, now: u64) {
        self.record_success_with(Some(now));
    }

    /// Records a success at `now` (`None`: no time source).
    fn record_success_with(&self, now: Option<u64>) {
        let mut inner = lock(&self.inner);
        inner.refresh(now, self.reset_nanos());
        inner.apply_success(self.config.success_threshold);
    }

    /// Records a successful call at `now`:
    /// [`record_success_at_nanos`](Self::record_success_at_nanos) on the `Instant` timeline.
    /// Not compiled on `wasm32`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn record_success_at(&self, now: Instant) {
        self.record_success_at_nanos(self.instant_nanos(now));
    }

    /// Records a failed call, now.
    ///
    /// Outcomes recorded directly are attributed by arrival time: they apply to whatever state
    /// the circuit is in when they arrive. Callers that bypass [`call`](Self::call) manage
    /// admission themselves.
    pub fn record_failure(&self) {
        self.record_failure_with(self.now());
    }

    /// Records a failed call at `now` nanoseconds: reopens the circuit when half-open, counts
    /// toward opening when closed, and is ignored while open. Attributed by arrival time, like
    /// [`record_failure`](Self::record_failure).
    pub fn record_failure_at_nanos(&self, now: u64) {
        self.record_failure_with(Some(now));
    }

    /// Records a failure at `now` (`None`: no time source).
    fn record_failure_with(&self, now: Option<u64>) {
        let mut inner = lock(&self.inner);
        inner.refresh(now, self.reset_nanos());
        inner.apply_failure(now, self.config.failure_threshold);
    }

    /// Records a failed call at `now`:
    /// [`record_failure_at_nanos`](Self::record_failure_at_nanos) on the `Instant` timeline.
    /// Not compiled on `wasm32`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn record_failure_at(&self, now: Instant) {
        self.record_failure_at_nanos(self.instant_nanos(now));
    }

    /// Forces the circuit closed and clears all counters. Outcomes of calls admitted before the
    /// reset are ignored when they complete.
    pub fn reset(&self) {
        lock(&self.inner).close();
    }

    /// Admits a request at `now` if [`allows_request_at_nanos`](Self::allows_request_at_nanos)
    /// would (`None`: no time source),
    /// returning the epoch it was admitted in and taking a probe slot when half-open. The
    /// decision and the epoch come from one lock acquisition.
    fn admit_at(&self, now: Option<u64>) -> Option<Admitted> {
        let mut inner = lock(&self.inner);
        inner.refresh(now, self.reset_nanos());
        if !self.has_room(&inner) {
            return None;
        }
        let probe = inner.state == CircuitState::HalfOpen;
        if probe {
            inner.probes = inner.probes.saturating_add(1);
        }
        Some(Admitted {
            epoch: inner.epoch,
            probe,
        })
    }

    /// Finishes a call admitted in `epoch`: releases its probe slot and applies `outcome`
    /// (`Some(true)` success, `Some(false)` failure, `None` nothing). Ignored if the circuit
    /// has made a state transition since, which also cleared the probe count.
    fn record_for(&self, epoch: u64, probe: bool, outcome: Option<bool>, now: Option<u64>) {
        let mut inner = lock(&self.inner);
        inner.refresh(now, self.reset_nanos());
        if inner.epoch != epoch {
            return;
        }
        if probe {
            inner.probes = inner.probes.saturating_sub(1);
        }
        match outcome {
            Some(true) => inner.apply_success(self.config.success_threshold),
            Some(false) => inner.apply_failure(now, self.config.failure_threshold),
            None => {}
        }
    }

    /// Runs `op` through the breaker, recording its outcome.
    ///
    /// The outcome counts only if the circuit has made no state transition since the call was
    /// admitted: an outcome from a call admitted before the last transition is ignored. A panic
    /// inside `op` counts as a failure and then continues to unwind.
    ///
    /// # Errors
    ///
    /// [`CircuitError::Open`] if the circuit is open, or half-open with every probe slot taken
    /// (`op` is not run), or
    /// [`CircuitError::Inner`] with the error of `op` after the failure was recorded.
    ///
    /// ```
    /// use pawells_common::resilience::{CircuitBreaker, CircuitError};
    ///
    /// let breaker = CircuitBreaker::default();
    /// assert_eq!(breaker.call(|| Ok::<_, &str>(42)), Ok(42));
    /// assert_eq!(breaker.call(|| Err::<u32, _>("boom")), Err(CircuitError::Inner("boom")));
    /// ```
    pub fn call<T, E>(&self, op: impl FnOnce() -> Result<T, E>) -> Result<T, CircuitError<E>> {
        let Some(admitted) = self.admit_at(self.now()) else {
            return Err(CircuitError::Open);
        };
        let mut admission = Admission::new(self, admitted);
        admission.running = true;
        let outcome = op();
        admission.running = false;
        match outcome {
            Ok(value) => {
                admission.finish(true);
                Ok(value)
            }
            Err(error) => {
                admission.finish(false);
                Err(CircuitError::Inner(error))
            }
        }
    }

    /// Runs the future produced by `op` through the breaker, recording its outcome.
    ///
    /// `op` is only invoked when the circuit lets the request through. No lock is held while
    /// the future runs. If the returned future is dropped before it completes, no outcome is
    /// recorded. Otherwise the outcome counts only if the circuit has made no state transition
    /// since the call was admitted: an outcome from a call admitted before the last transition
    /// is ignored. A panic inside `op` or while polling its future counts as a failure and then
    /// continues to unwind. Dropping the future between polls, even while the thread is
    /// unwinding from an unrelated panic, records nothing.
    ///
    /// # Errors
    ///
    /// [`CircuitError::Open`] if the circuit is open, or half-open with every probe slot taken
    /// (`op` is not invoked), or
    /// [`CircuitError::Inner`] with the error of the future after the failure was recorded.
    ///
    /// ```
    /// use pawells_common::resilience::CircuitBreaker;
    /// use futures_util::FutureExt as _;
    ///
    /// let breaker = CircuitBreaker::default();
    /// let result = breaker
    ///     .call_async(|| std::future::ready(Ok::<_, &str>(7)))
    ///     .now_or_never()
    ///     .expect("the future is ready");
    /// assert_eq!(result, Ok(7));
    /// ```
    pub async fn call_async<T, E, F, Fut>(&self, op: F) -> Result<T, CircuitError<E>>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let Some(admitted) = self.admit_at(self.now()) else {
            return Err(CircuitError::Open);
        };
        let mut admission = Admission::new(self, admitted);
        admission.running = true;
        let future = op();
        admission.running = false;
        let mut future = pin!(future);
        let outcome = poll_fn(|cx| {
            admission.running = true;
            let poll = future.as_mut().poll(cx);
            admission.running = false;
            poll
        })
        .await;
        match outcome {
            Ok(value) => {
                admission.finish(true);
                Ok(value)
            }
            Err(error) => {
                admission.finish(false);
                Err(CircuitError::Inner(error))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000_000;

    fn success_for(breaker: &CircuitBreaker, epoch: u64, now: u64) {
        breaker.record_for(epoch, false, Some(true), Some(now));
    }

    fn failure_for(breaker: &CircuitBreaker, epoch: u64, now: u64) {
        breaker.record_for(epoch, false, Some(false), Some(now));
    }

    fn breaker() -> CircuitBreaker {
        CircuitBreaker::new(
            CircuitBreakerConfig::default()
                .with_failure_threshold(2)
                .with_reset_timeout(Duration::from_secs(1))
                .with_max_half_open_probes(None),
        )
        .unwrap()
    }

    #[test]
    fn wasm32_has_no_time_source_and_native_uses_instant() {
        assert_eq!(fallback_source(true), FallbackSource::Unavailable);
        assert_eq!(fallback_source(false), FallbackSource::Instant);
    }

    /// A breaker whose plain forms have no time source, as on wasm32 without a clock.
    fn timeless(
        config: CircuitBreakerConfig,
    ) -> (CircuitBreaker, impl Fn(&CircuitBreaker) -> Option<u64>) {
        let breaker = CircuitBreaker::new(config).unwrap();
        (breaker, |breaker: &CircuitBreaker| {
            breaker.fallback_now(FallbackSource::Unavailable)
        })
    }

    #[test]
    fn without_a_time_source_an_open_circuit_is_half_open_at_the_next_read() {
        let (breaker, now) = timeless(
            CircuitBreakerConfig::default()
                .with_failure_threshold(1)
                .with_reset_timeout(Duration::from_secs(3_600)),
        );
        assert_eq!(now(&breaker), None);
        breaker.record_failure_with(now(&breaker));
        assert_eq!(lock(&breaker.inner).state, CircuitState::Open);
        assert_eq!(lock(&breaker.inner).opened_at, None);
        assert_eq!(breaker.state_with(now(&breaker)), CircuitState::HalfOpen);
        breaker.record_success_with(now(&breaker));
        assert_eq!(breaker.state_with(now(&breaker)), CircuitState::Closed);
    }

    #[test]
    fn without_a_time_source_the_circuit_never_stays_open() {
        let (breaker, now) = timeless(
            CircuitBreakerConfig::default()
                .with_failure_threshold(1)
                .with_reset_timeout(Duration::MAX),
        );
        for _ in 0..1_000 {
            breaker.record_failure_with(now(&breaker));
            assert!(breaker.allows_request_with(now(&breaker)));
            assert_eq!(breaker.state_with(now(&breaker)), CircuitState::HalfOpen);
        }
    }

    #[test]
    fn without_a_time_source_the_probe_limit_throttles_after_a_trip() {
        let (breaker, now) = timeless(CircuitBreakerConfig::default().with_failure_threshold(1));
        breaker.record_failure_with(now(&breaker));
        let probe = breaker.admit_at(now(&breaker)).unwrap();
        assert!(probe.probe);
        // One probe in flight (the default limit): the next call is rejected.
        assert_eq!(breaker.admit_at(now(&breaker)), None);
        breaker.record_for(probe.epoch, probe.probe, Some(false), now(&breaker));
        // The failed probe reopened the circuit; the next read is half-open again.
        let next = breaker.admit_at(now(&breaker)).unwrap();
        assert_ne!(next.epoch, probe.epoch);
        breaker.record_for(next.epoch, next.probe, Some(true), now(&breaker));
        assert_eq!(breaker.state_with(now(&breaker)), CircuitState::Closed);
    }

    #[test]
    fn the_nanos_forms_keep_their_reset_timeout_on_a_timeless_breaker() {
        let (breaker, _) = timeless(
            CircuitBreakerConfig::default()
                .with_failure_threshold(1)
                .with_reset_timeout(Duration::from_secs(1)),
        );
        breaker.record_failure_at_nanos(0);
        assert_eq!(breaker.state_at_nanos(SECOND - 1), CircuitState::Open);
        assert_eq!(breaker.state_at_nanos(SECOND), CircuitState::HalfOpen);
    }

    #[test]
    fn the_instant_timeline_starts_at_zero_and_moves_forward() {
        let breaker = breaker();
        let first = breaker.fallback_now(FallbackSource::Instant).unwrap();
        let second = breaker.fallback_now(FallbackSource::Instant).unwrap();
        assert!(first <= second);
    }

    #[test]
    fn a_late_success_from_before_the_transition_does_not_close_a_half_open_circuit() {
        let breaker = breaker();
        let t0 = 0;
        let epoch = breaker.admit_at(Some(t0)).unwrap().epoch;
        breaker.record_failure_at_nanos(t0);
        breaker.record_failure_at_nanos(t0);
        let t1 = t0 + SECOND;
        assert_eq!(breaker.state_at_nanos(t1), CircuitState::HalfOpen);

        success_for(&breaker, epoch, t1);
        assert_eq!(breaker.state_at_nanos(t1), CircuitState::HalfOpen);
    }

    #[test]
    fn a_late_failure_from_before_the_transition_does_not_reopen_a_half_open_circuit() {
        let breaker = breaker();
        let t0 = 0;
        let epoch = breaker.admit_at(Some(t0)).unwrap().epoch;
        breaker.record_failure_at_nanos(t0);
        breaker.record_failure_at_nanos(t0);
        let t1 = t0 + SECOND;
        assert_eq!(breaker.state_at_nanos(t1), CircuitState::HalfOpen);

        failure_for(&breaker, epoch, t1);
        assert_eq!(breaker.state_at_nanos(t1), CircuitState::HalfOpen);
    }

    #[test]
    fn outcomes_from_the_current_epoch_behave_as_before() {
        let breaker = breaker();
        let t0 = 0;
        let first = breaker.admit_at(Some(t0)).unwrap().epoch;
        failure_for(&breaker, first, t0);
        let second = breaker.admit_at(Some(t0)).unwrap().epoch;
        assert_eq!(first, second);
        failure_for(&breaker, second, t0);
        assert_eq!(breaker.state_at_nanos(t0), CircuitState::Open);

        let t1 = t0 + SECOND;
        let probe = breaker.admit_at(Some(t1)).unwrap().epoch;
        success_for(&breaker, probe, t1);
        assert_eq!(breaker.state_at_nanos(t1), CircuitState::Closed);
    }

    #[test]
    fn the_lazy_half_open_transition_bumps_the_epoch_once() {
        let breaker = breaker();
        let t0 = 0;
        breaker.record_failure_at_nanos(t0);
        breaker.record_failure_at_nanos(t0);
        let opened = lock(&breaker.inner).epoch;
        let t1 = t0 + SECOND;
        let probe = breaker.admit_at(Some(t1)).unwrap().epoch;
        assert_eq!(probe, opened.wrapping_add(1));
        assert_eq!(breaker.state_at_nanos(t1), CircuitState::HalfOpen);
        assert_eq!(
            breaker.admit_at(Some(t1)).map(|admitted| admitted.epoch),
            Some(probe)
        );
        assert_eq!(lock(&breaker.inner).epoch, probe);
    }

    #[test]
    fn every_transition_bumps_the_epoch() {
        let breaker = breaker();
        let t0 = 0;
        let closed = breaker.admit_at(Some(t0)).unwrap().epoch;
        breaker.record_failure_at_nanos(t0);
        assert_eq!(lock(&breaker.inner).epoch, closed);
        breaker.record_failure_at_nanos(t0);
        let opened = lock(&breaker.inner).epoch;
        assert_ne!(opened, closed);

        let t1 = t0 + SECOND;
        let half_open = breaker.admit_at(Some(t1)).unwrap().epoch;
        assert_ne!(half_open, opened);
        breaker.record_failure_at_nanos(t1);
        let reopened = lock(&breaker.inner).epoch;
        assert_ne!(reopened, half_open);

        let t2 = t1 + SECOND;
        let probe = breaker.admit_at(Some(t2)).unwrap().epoch;
        breaker.record_success_at_nanos(t2);
        assert_eq!(breaker.state_at_nanos(t2), CircuitState::Closed);
        assert_ne!(lock(&breaker.inner).epoch, probe);
    }

    #[test]
    fn reset_bumps_the_epoch_and_ignores_earlier_outcomes() {
        let breaker = breaker();
        let t0 = 0;
        let epoch = breaker.admit_at(Some(t0)).unwrap().epoch;
        breaker.reset();
        assert_ne!(lock(&breaker.inner).epoch, epoch);

        failure_for(&breaker, epoch, t0);
        failure_for(&breaker, epoch, t0);
        assert_eq!(breaker.state_at_nanos(t0), CircuitState::Closed);
    }
}
