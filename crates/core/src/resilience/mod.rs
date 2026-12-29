//! Retry backoff, a retry runner and a circuit breaker for fallible operations.
//!
//! - [`Backoff`] computes the delay before the next attempt (exponential or linear, capped,
//!   with jitter). It is pure: randomness is injected.
//! - [`Retry`] and [`fn@retry`] run an async operation up to `max_retries + 1` times, sleeping
//!   between attempts. The module depends on no async runtime: the caller supplies the sleep
//!   function, for example `tokio::time::sleep`.
//! - [`CircuitBreaker`] is a thread-safe closed / open / half-open state machine that stops
//!   calling a failing dependency until a reset timeout has passed.
//! - [`Timer`] is the runtime-free sleep port: `sleep(Duration)` returns a boxed future that is
//!   not `Send`. [`Retry`] does not use it; its caller passes a sleep function.
//!
//! Per-attempt timeouts and overall deadlines are left to the caller's runtime, and a fallback
//! value is simply the caller's handling of the returned `Err`.
//!
//! The retry runner knows nothing about the breaker; compose them by guarding each attempt:
//!
//! ```
//! use pawells_core::clock::ManualClock;
//! use pawells_core::resilience::{
//!     CircuitBreaker, CircuitBreakerConfig, CircuitError, Retry, RetryError, RetryPolicy,
//! };
//! use std::sync::Arc;
//! use futures_util::FutureExt as _;
//!
//! let breaker =
//!     CircuitBreaker::new(CircuitBreakerConfig::default(), Arc::new(ManualClock::new(0)))?;
//!
//! // Stop retrying as soon as the breaker rejects the call.
//! let result = Retry::new(RetryPolicy::default())
//!     .with_should_retry(|error: &CircuitError<&str>, _attempt| {
//!         !matches!(error, CircuitError::Open)
//!     })
//!     .run(
//!         |_attempt| breaker.call_async(|| std::future::ready(Ok::<_, &str>("response"))),
//!         |_delay| std::future::ready(()),
//!     )
//!     .now_or_never()
//!     .expect("every future is ready");
//!
//! let outcome: Result<&str, RetryError<CircuitError<&str>>> = result;
//! assert_eq!(outcome, Ok("response"));
//! # Ok::<(), pawells_core::resilience::ResilienceError>(())
//! ```

mod backoff;
mod breaker;
mod error;
mod retry;
mod timer;

pub use backoff::{Backoff, BackoffStrategy, Delays, default_random};
pub use breaker::{CircuitBreaker, CircuitBreakerConfig, CircuitState};
pub use error::{CircuitError, ResilienceError, RetryError};
pub use retry::{Retry, RetryPolicy, retry};
pub use timer::{SleepFuture, Timer};

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/resilience/README.md")]
struct ReadmeDoctests;
