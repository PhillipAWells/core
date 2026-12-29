//! Retry backoff: the delay to wait before the next attempt.

use std::cell::Cell;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::Duration;

use crate::resilience::error::ResilienceError;

/// The curve a [`Backoff`] follows as attempts accumulate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum BackoffStrategy {
    /// `initial_delay * multiplier^attempt`.
    #[default]
    Exponential,
    /// `initial_delay * (attempt + 1)`; the multiplier is ignored.
    Linear,
}

/// How long to wait before retrying, as a function of the attempt that just failed.
///
/// The delay for a zero-based `attempt` is computed in whole milliseconds:
///
/// 1. the base delay follows [`strategy`](Self::strategy);
/// 2. it is capped at [`max_delay`](Self::max_delay);
/// 3. jitter of up to `±jitter` times the capped delay is added;
/// 4. the sum is floored to whole milliseconds, never below zero and never above
///    [`max_delay`](Self::max_delay).
///
/// At the cap, upward jitter is therefore cut off: a jittered delay spreads only downwards.
///
/// Configured delays are read as whole milliseconds (sub-millisecond parts are dropped).
///
/// ```
/// use pawells_common::resilience::{Backoff, BackoffStrategy};
/// use std::time::Duration;
///
/// let backoff = Backoff::default()
///     .with_strategy(BackoffStrategy::Exponential)
///     .with_initial_delay(Duration::from_millis(100))
///     .with_max_delay(Duration::from_secs(1))
///     .with_jitter(0.0);
/// let delays: Vec<_> = (0..5).map(|attempt| backoff.delay(attempt, || 0.5)).collect();
/// assert_eq!(
///     delays,
///     [100, 200, 400, 800, 1000].map(Duration::from_millis),
/// );
/// ```
///
/// The struct is `#[non_exhaustive]`: build it from [`Default`] and the `with_*` methods.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Backoff {
    /// The backoff curve.
    pub strategy: BackoffStrategy,
    /// Delay for the first attempt (attempt `0`).
    pub initial_delay: Duration,
    /// Upper bound of every delay, jitter included.
    pub max_delay: Duration,
    /// Growth factor per attempt for [`BackoffStrategy::Exponential`]; `validate` requires a
    /// finite value of at least `1.0`. Ignored by [`BackoffStrategy::Linear`].
    pub multiplier: f64,
    /// Jitter magnitude as a fraction of the capped delay (`0.2` is plus or minus 20%); `0`
    /// disables jitter.
    pub jitter: f64,
}

impl Default for Backoff {
    /// Exponential, 1 s initial delay, 30 s cap, multiplier 2, jitter 0.2.
    fn default() -> Self {
        Self {
            strategy: BackoffStrategy::Exponential,
            initial_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(30),
            multiplier: 2.0,
            jitter: 0.2,
        }
    }
}

impl Backoff {
    /// Sets the backoff curve.
    #[must_use]
    pub fn with_strategy(mut self, strategy: BackoffStrategy) -> Self {
        self.strategy = strategy;
        self
    }

    /// Sets the delay for the first attempt.
    #[must_use]
    pub fn with_initial_delay(mut self, initial_delay: Duration) -> Self {
        self.initial_delay = initial_delay;
        self
    }

    /// Sets the upper bound of every delay, jitter included.
    #[must_use]
    pub fn with_max_delay(mut self, max_delay: Duration) -> Self {
        self.max_delay = max_delay;
        self
    }

    /// Sets the growth factor for the exponential curve.
    #[must_use]
    pub fn with_multiplier(mut self, multiplier: f64) -> Self {
        self.multiplier = multiplier;
        self
    }

    /// Sets the jitter fraction.
    #[must_use]
    pub fn with_jitter(mut self, jitter: f64) -> Self {
        self.jitter = jitter;
        self
    }

    /// Checks the settings.
    ///
    /// # Errors
    ///
    /// [`ResilienceError::InvalidConfig`] if the strategy is [`BackoffStrategy::Exponential`]
    /// and `multiplier` is not finite or is below `1.0`, if `jitter` is not finite or lies
    /// outside `0.0..=1.0`, or if `initial_delay` exceeds `max_delay`. The multiplier is
    /// ignored, and so not checked, for [`BackoffStrategy::Linear`].
    ///
    /// ```
    /// use pawells_common::resilience::Backoff;
    /// use std::time::Duration;
    ///
    /// assert!(Backoff::default().validate().is_ok());
    /// assert!(Backoff::default().with_multiplier(f64::NAN).validate().is_err());
    /// assert!(Backoff::default().with_multiplier(0.5).validate().is_err());
    /// assert!(Backoff::default().with_max_delay(Duration::ZERO).validate().is_err());
    /// ```
    pub fn validate(&self) -> Result<(), ResilienceError> {
        if self.strategy == BackoffStrategy::Exponential
            && (!self.multiplier.is_finite() || self.multiplier < 1.0)
        {
            return Err(ResilienceError::InvalidConfig {
                setting: "backoff multiplier",
                requirement: "must be finite and at least 1",
            });
        }
        if !self.jitter.is_finite() || !(0.0..=1.0).contains(&self.jitter) {
            return Err(ResilienceError::InvalidConfig {
                setting: "backoff jitter",
                requirement: "must be between 0 and 1",
            });
        }
        if self.initial_delay > self.max_delay {
            return Err(ResilienceError::InvalidConfig {
                setting: "backoff initial delay",
                requirement: "must not exceed the maximum delay",
            });
        }
        Ok(())
    }

    /// The delay to wait after the zero-based `attempt` failed.
    ///
    /// Pure and deterministic for a given `random`, which should yield a uniform value in
    /// `[0, 1)`. It is called at most once, and not at all when `jitter` is not positive. The
    /// value is sanitised before use: a non-finite value is read as `0.5` (no jitter offset)
    /// and any other value is clamped into `[0.0, 1.0]`. Exponential growth that overflows
    /// saturates at `max_delay`.
    ///
    /// ```
    /// use pawells_common::resilience::Backoff;
    /// use std::time::Duration;
    ///
    /// let backoff = Backoff::default()
    ///     .with_initial_delay(Duration::from_millis(100))
    ///     .with_jitter(0.5);
    /// assert_eq!(backoff.delay(0, || 0.0), Duration::from_millis(50));
    /// assert_eq!(backoff.delay(0, || 0.5), Duration::from_millis(100));
    /// ```
    #[must_use]
    pub fn delay(&self, attempt: u32, random: impl FnOnce() -> f64) -> Duration {
        let initial = whole_millis(self.initial_delay);
        let max = whole_millis(self.max_delay);
        let base = if initial == 0.0 {
            0.0
        } else {
            match self.strategy {
                BackoffStrategy::Exponential => {
                    let exponent = i32::try_from(attempt).unwrap_or(i32::MAX);
                    initial * self.multiplier.powi(exponent)
                }
                BackoffStrategy::Linear => initial * (f64::from(attempt) + 1.0),
            }
        };
        // `f64::min` returns the other operand for NaN, so a degenerate multiplier lands on `max`.
        let capped = base.min(max);
        let jitter = if self.jitter > 0.0 {
            capped * self.jitter * (unit_interval(random()) * 2.0 - 1.0)
        } else {
            0.0
        };
        // `max` before `min`, so that a NaN sum (only from unvalidated settings) stays zero.
        let millis = (capped + jitter).floor().max(0.0).min(max);
        // The float-to-integer cast saturates, which is the wanted behaviour for huge values.
        Duration::from_millis(millis as u64)
    }

    /// An endless iterator over the delays for attempts `0, 1, 2, ...`, with jitter drawn from
    /// [`default_random`]. Use [`Iterator::take`] to bound it.
    ///
    /// ```
    /// use pawells_common::resilience::Backoff;
    /// use std::time::Duration;
    ///
    /// let backoff = Backoff::default().with_jitter(0.0);
    /// let delays: Vec<_> = backoff.delays().take(3).collect();
    /// assert_eq!(delays, [1000, 2000, 4000].map(Duration::from_millis));
    /// ```
    #[must_use]
    pub fn delays(&self) -> Delays<fn() -> f64> {
        self.delays_with(default_random as fn() -> f64)
    }

    /// Like [`delays`](Self::delays), with jitter drawn from `random` (uniform in `[0, 1)`;
    /// values are sanitised as described on [`delay`](Self::delay)).
    ///
    /// ```
    /// use pawells_common::resilience::Backoff;
    /// use std::time::Duration;
    ///
    /// let backoff = Backoff::default()
    ///     .with_initial_delay(Duration::from_millis(100))
    ///     .with_jitter(0.5);
    /// let delays: Vec<_> = backoff.delays_with(|| 1.0).take(2).collect();
    /// assert_eq!(delays, [150, 300].map(Duration::from_millis));
    /// ```
    #[must_use]
    pub fn delays_with<R: FnMut() -> f64>(&self, random: R) -> Delays<R> {
        Delays {
            backoff: *self,
            attempt: 0,
            random,
        }
    }
}

/// The endless delay schedule returned by [`Backoff::delays`] and [`Backoff::delays_with`].
#[derive(Debug, Clone)]
pub struct Delays<R> {
    backoff: Backoff,
    attempt: u32,
    random: R,
}

impl<R: FnMut() -> f64> Iterator for Delays<R> {
    type Item = Duration;

    fn next(&mut self) -> Option<Duration> {
        let delay = self.backoff.delay(self.attempt, &mut self.random);
        self.attempt = self.attempt.saturating_add(1);
        Some(delay)
    }
}

/// An injected random value as a usable fraction: non-finite becomes the neutral midpoint,
/// anything else is clamped into `[0.0, 1.0]`.
fn unit_interval(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.5
    }
}

fn whole_millis(duration: Duration) -> f64 {
    duration.as_millis() as f64
}

thread_local! {
    static RNG_STATE: Cell<u64> = const { Cell::new(0) };
}

/// A fast per-thread pseudo-random value in `[0, 1)`, for jitter.
///
/// This is an xorshift generator seeded from the standard library's randomly keyed hasher. It
/// is **not cryptographically secure** and must only be used to spread out retries. Inject your
/// own source through [`Backoff::delay`], [`Backoff::delays_with`] or
/// [`Retry::with_random`](crate::resilience::Retry::with_random) when you need reproducibility or a
/// different generator.
///
/// On `wasm32-unknown-unknown` the hasher keys come from no entropy source, so the seed (and
/// with it the whole jitter sequence) is the same in every instance: there, inject a random
/// source through [`Retry::with_random`](crate::resilience::Retry::with_random) or
/// [`Backoff::delays_with`], or jitter does not spread callers apart.
///
/// ```
/// let value = pawells_common::resilience::default_random();
/// assert!((0.0..1.0).contains(&value));
/// ```
#[must_use]
pub fn default_random() -> f64 {
    RNG_STATE.with(|cell| {
        let mut x = cell.get();
        if x == 0 {
            x = seed();
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        cell.set(x);
        // Keep the top 53 bits: exactly representable, and strictly below 2^53.
        (x >> 11) as f64 / 9_007_199_254_740_992.0
    })
}

fn seed() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(0x9E37_79B9_7F4A_7C15);
    // Never zero, which xorshift cannot leave.
    hasher.finish() | 1
}
