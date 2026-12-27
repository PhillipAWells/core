//! Error types.

use thiserror::Error;

/// A configuration value was rejected by validation.
///
/// ```
/// use pawells_common::resilience::{Backoff, ResilienceError};
///
/// let error = Backoff::default().with_jitter(2.0).validate().unwrap_err();
/// assert!(matches!(error, ResilienceError::InvalidConfig { setting: "backoff jitter", .. }));
/// assert_eq!(error.to_string(), "invalid configuration: backoff jitter must be between 0 and 1");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ResilienceError {
    /// A setting is out of range. Both fields are fixed text and never carry the rejected value.
    #[error("invalid configuration: {setting} {requirement}")]
    InvalidConfig {
        /// The setting, for example `"backoff jitter"`.
        setting: &'static str,
        /// What the setting must satisfy, for example `"must be between 0 and 1"`.
        requirement: &'static str,
    },
}

/// Why [`Retry::run`](crate::resilience::Retry::run) returned an error instead of a value.
///
/// Both variants keep the error of the final attempt and the number of attempts that ran. The
/// final error is part of the message and is also the [`source`](std::error::Error::source);
/// the `Error` impl therefore needs `E: Error + 'static` (`Display` needs only `E: Display`).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum RetryError<E> {
    /// Every allowed attempt failed (`max_retries + 1` attempts).
    #[error("gave up after {attempts} attempts: {last_error}")]
    Exhausted {
        /// Number of attempts that ran.
        attempts: u32,
        /// The error of the final attempt.
        #[source]
        last_error: E,
    },
    /// The `should_retry` hook declined to retry, so the loop stopped early.
    #[error("stopped after {attempts} attempts: {last_error}")]
    Stopped {
        /// Number of attempts that ran.
        attempts: u32,
        /// The error the hook declined to retry.
        #[source]
        last_error: E,
    },
}

impl<E> RetryError<E> {
    /// The number of attempts that ran before the error was returned.
    #[must_use]
    pub fn attempts(&self) -> u32 {
        match self {
            Self::Exhausted { attempts, .. } | Self::Stopped { attempts, .. } => *attempts,
        }
    }

    /// The error of the final attempt.
    #[must_use]
    pub fn last_error(&self) -> &E {
        match self {
            Self::Exhausted { last_error, .. } | Self::Stopped { last_error, .. } => last_error,
        }
    }

    /// Consumes the error and returns the error of the final attempt.
    #[must_use]
    pub fn into_last_error(self) -> E {
        match self {
            Self::Exhausted { last_error, .. } | Self::Stopped { last_error, .. } => last_error,
        }
    }
}

/// The result of a call guarded by a [`CircuitBreaker`](crate::resilience::CircuitBreaker) that did not
/// produce a value.
///
/// `Inner` is transparent: its message and [`source`](std::error::Error::source) are those of
/// the inner error. The `Error` impl needs `E: Error + 'static`; `Display` needs only
/// `E: Display`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum CircuitError<E> {
    /// The circuit is open; the operation was not run.
    #[error("circuit breaker is open")]
    Open,
    /// The operation ran and failed; its error is passed through unchanged.
    #[error(transparent)]
    Inner(E),
}
