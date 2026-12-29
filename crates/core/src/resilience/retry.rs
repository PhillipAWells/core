//! A runtime-free retry runner.

use std::fmt;
use std::future::Future;
use std::marker::PhantomData;
use std::time::Duration;

use crate::resilience::backoff::{Backoff, default_random};
use crate::resilience::error::{ResilienceError, RetryError};

/// How many times to retry and how long to wait in between.
///
/// ```
/// use pawells_core::resilience::{Backoff, RetryPolicy};
/// use std::time::Duration;
///
/// let policy = RetryPolicy::default()
///     .with_max_retries(5)
///     .with_backoff(Backoff::default().with_initial_delay(Duration::from_millis(200)));
/// assert_eq!(policy.max_retries, 5);
/// ```
///
/// The struct is `#[non_exhaustive]`: build it from [`Default`] and the `with_*` methods.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct RetryPolicy {
    /// Retries allowed after the first attempt; the operation runs at most `max_retries + 1`
    /// times.
    pub max_retries: u32,
    /// The wait between attempts.
    pub backoff: Backoff,
}

impl Default for RetryPolicy {
    /// 3 retries with the default [`Backoff`].
    fn default() -> Self {
        Self {
            max_retries: 3,
            backoff: Backoff::default(),
        }
    }
}

impl RetryPolicy {
    /// Sets the number of retries.
    #[must_use]
    pub fn with_max_retries(mut self, max_retries: u32) -> Self {
        self.max_retries = max_retries;
        self
    }

    /// Sets the backoff.
    #[must_use]
    pub fn with_backoff(mut self, backoff: Backoff) -> Self {
        self.backoff = backoff;
        self
    }

    /// Checks the policy.
    ///
    /// # Errors
    ///
    /// [`ResilienceError::InvalidConfig`] if the backoff fails [`Backoff::validate`].
    pub fn validate(&self) -> Result<(), ResilienceError> {
        self.backoff.validate()
    }
}

/// A configured retry run: a [`RetryPolicy`] plus optional hooks.
///
/// The runner depends on no async runtime. Time passes only through the `sleep` function given
/// to [`run`](Self::run), so pass `tokio::time::sleep` (or any equivalent) in production and a
/// ready future in tests.
///
/// The operation receives the zero-based attempt number. After a failed attempt that is not
/// the last one, the optional [`with_should_retry`](Self::with_should_retry) hook decides
/// whether to continue; if it declines, the run ends at once with [`RetryError::Stopped`].
/// Otherwise the runner sleeps for the backoff delay of that attempt and tries again. When the
/// last allowed attempt fails the result is [`RetryError::Exhausted`].
///
/// Per-attempt timeouts and overall deadlines are not part of this type: wrap the operation (or
/// the whole run) in your runtime's timeout. A fallback value is the caller's `Err` branch.
///
/// ```
/// use pawells_core::resilience::{Retry, RetryError, RetryPolicy};
/// use futures_util::FutureExt as _;
///
/// let result = Retry::new(RetryPolicy::default().with_max_retries(2))
///     .with_should_retry(|error: &&str, _attempt| *error != "fatal")
///     .run(
///         |_attempt| std::future::ready(Err::<(), _>("fatal")),
///         |_delay| std::future::ready(()),
///     )
///     .now_or_never()
///     .expect("every future is ready");
/// assert_eq!(result, Err(RetryError::Stopped { attempts: 1, last_error: "fatal" }));
/// ```
///
/// The hook and the jitter source are type parameters, not boxed trait objects, so a `Retry`
/// (and the future of [`run`](Self::run)) is `Send` or `Sync` exactly when its closures are;
/// neither is required. [`Retry::new`] starts with no hook and [`default_random`] as fn
/// pointers (the default type parameters).
pub struct Retry<E, S = fn(&E, u32) -> bool, R = fn() -> f64> {
    policy: RetryPolicy,
    should_retry: Option<S>,
    random: R,
    error: PhantomData<fn(&E)>,
}

impl<E, S, R> fmt::Debug for Retry<E, S, R> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Retry")
            .field("policy", &self.policy)
            .field("should_retry", &self.should_retry.is_some())
            .finish_non_exhaustive()
    }
}

impl<E> Retry<E> {
    /// Creates a runner that retries every error, with jitter from
    /// [`default_random`](crate::resilience::default_random).
    #[must_use]
    pub fn new(policy: RetryPolicy) -> Self {
        Self {
            policy,
            should_retry: None,
            random: default_random,
            error: PhantomData,
        }
    }
}

impl<E, S, R> Retry<E, S, R>
where
    S: Fn(&E, u32) -> bool,
    R: FnMut() -> f64,
{
    /// Sets the hook consulted after each failed attempt that is not the last one. It gets the
    /// error and the zero-based number of the attempt that failed; returning `false` stops the
    /// run with [`RetryError::Stopped`]. Without a hook every error is retried.
    #[must_use]
    pub fn with_should_retry<S2>(self, should_retry: S2) -> Retry<E, S2, R>
    where
        S2: Fn(&E, u32) -> bool,
    {
        Retry {
            policy: self.policy,
            should_retry: Some(should_retry),
            random: self.random,
            error: PhantomData,
        }
    }

    /// Replaces the source of jitter randomness (uniform values in `[0, 1)`).
    ///
    /// On `wasm32-unknown-unknown` call this with a real random source:
    /// [`default_random`] is seeded from the standard library's hasher keys, which have no
    /// entropy source there, so every run would jitter identically.
    #[must_use]
    pub fn with_random<R2>(self, random: R2) -> Retry<E, S, R2>
    where
        R2: FnMut() -> f64,
    {
        Retry {
            policy: self.policy,
            should_retry: self.should_retry,
            random,
            error: PhantomData,
        }
    }

    /// Runs `op` until it succeeds, the policy is exhausted, or the hook declines.
    ///
    /// `op` is called with the zero-based attempt number; `sleep` is called with the backoff
    /// delay between attempts.
    ///
    /// # Errors
    ///
    /// [`RetryError::Exhausted`] after `max_retries + 1` failed attempts, or
    /// [`RetryError::Stopped`] when the hook declined to retry. Both carry the last error.
    pub async fn run<T, Op, OpFut, Sleep, SleepFut>(
        mut self,
        mut op: Op,
        mut sleep: Sleep,
    ) -> Result<T, RetryError<E>>
    where
        Op: FnMut(u32) -> OpFut,
        OpFut: Future<Output = Result<T, E>>,
        Sleep: FnMut(Duration) -> SleepFut,
        SleepFut: Future<Output = ()>,
    {
        let mut attempt: u32 = 0;
        loop {
            let delay = match op(attempt).await {
                Ok(value) => return Ok(value),
                Err(error) => {
                    let attempts = attempt.saturating_add(1);
                    if attempt >= self.policy.max_retries {
                        return Err(RetryError::Exhausted {
                            attempts,
                            last_error: error,
                        });
                    }
                    let keep_going = self
                        .should_retry
                        .as_ref()
                        .is_none_or(|should_retry| should_retry(&error, attempt));
                    if !keep_going {
                        return Err(RetryError::Stopped {
                            attempts,
                            last_error: error,
                        });
                    }
                    self.policy.backoff.delay(attempt, &mut self.random)
                }
            };
            sleep(delay).await;
            attempt = attempt.saturating_add(1);
        }
    }
}

/// Runs `op` under `policy`, retrying every error. Shorthand for
/// `Retry::new(*policy).run(op, sleep)`; see [`Retry`] for the semantics and the hooks.
///
/// # Errors
///
/// [`RetryError::Exhausted`] after `max_retries + 1` failed attempts, carrying the last error.
///
/// ```
/// use pawells_core::clock::ManualClock;
/// use pawells_core::resilience::{CircuitBreaker, CircuitBreakerConfig, RetryPolicy, retry};
/// use std::sync::Arc;
/// use futures_util::FutureExt as _;
/// use std::cell::Cell;
///
/// let breaker =
///     CircuitBreaker::new(CircuitBreakerConfig::default(), Arc::new(ManualClock::new(0)))?;
/// let calls = Cell::new(0_u32);
/// let policy = RetryPolicy::default().with_max_retries(3);
///
/// let result = retry(
///     &policy,
///     |attempt| {
///         calls.set(calls.get() + 1);
///         breaker.call_async(move || std::future::ready(if attempt < 2 { Err("flaky") } else { Ok("done") }))
///     },
///     |_delay| std::future::ready(()),
/// )
/// .now_or_never()
/// .expect("every future is ready");
///
/// assert_eq!(result.ok(), Some("done"));
/// assert_eq!(calls.get(), 3);
/// # Ok::<(), pawells_core::resilience::ResilienceError>(())
/// ```
pub async fn retry<T, E, Op, OpFut, Sleep, SleepFut>(
    policy: &RetryPolicy,
    op: Op,
    sleep: Sleep,
) -> Result<T, RetryError<E>>
where
    Op: FnMut(u32) -> OpFut,
    OpFut: Future<Output = Result<T, E>>,
    Sleep: FnMut(Duration) -> SleepFut,
    SleepFut: Future<Output = ()>,
{
    Retry::new(*policy).run(op, sleep).await
}
