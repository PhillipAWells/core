//! Injected time: the [`Clock`] trait, the native [`SystemClock`] and the deterministic
//! [`ManualClock`].
//!
//! Code that needs the time takes a [`Clock`] instead of calling `std::time` itself, so tests
//! control time and the same code runs on `wasm32-unknown-unknown`, where `std::time::Instant`
//! and `SystemTime` are unusable. `SystemClock` exists only off wasm32; a browser clock is
//! implemented against the trait by the browser host.
//!
//! `Clock` has no `Send + Sync` supertraits, like `Entropy` in the `ids` module. A native crate
//! that shares one clock across threads names `Arc<dyn SharedClock>` at its own boundary;
//! [`SharedClock`] is `Clock + Send + Sync`.
//!
//! ```
//! use std::time::Duration;
//! use pawells_common::clock::{Clock, ManualClock};
//!
//! let clock = ManualClock::new(1_000_000_000);
//! assert_eq!(clock.now_millis(), 1_000);
//! clock.advance(Duration::from_millis(250));
//! assert_eq!(clock.now_millis(), 1_250);
//! assert_eq!(clock.monotonic_nanos(), 250_000_000);
//! ```

mod iso;
mod manual;
#[cfg(not(target_arch = "wasm32"))]
mod system;

pub use iso::format_iso8601_millis;
pub use manual::ManualClock;
#[cfg(not(target_arch = "wasm32"))]
pub use system::SystemClock;

use std::sync::Arc;

/// A source of wall-clock and monotonic time.
///
/// The trait is object safe. It has no `Send + Sync` supertraits; implementations that are
/// thread-safe say so themselves, and a caller that needs the bounds writes
/// `dyn SharedClock`.
pub trait Clock {
    /// Wall-clock time as nanoseconds since the Unix epoch. An `i64` of nanoseconds is good to
    /// the year 2262. The wall clock may jump in either direction.
    fn now_unix_nanos(&self) -> i64;

    /// Nanoseconds on a monotonic timeline. The value never decreases between calls on one
    /// clock; its origin is arbitrary, so only differences are meaningful and values of two
    /// clocks must not be compared.
    fn monotonic_nanos(&self) -> u64;

    /// Wall-clock time as milliseconds since the Unix epoch, truncated toward zero.
    fn now_millis(&self) -> i64 {
        self.now_unix_nanos() / 1_000_000
    }
}

/// A [`Clock`] that is also `Send + Sync`, for boundaries that share one clock across threads.
///
/// Implemented for every `Clock + Send + Sync` type, so nothing implements it by hand. A clock
/// that is not `Send + Sync` (for example a wasm-only clock over a JavaScript handle) does not
/// implement it. The trait exists on every target. `Arc<dyn SharedClock>` coerces to
/// `Arc<dyn Clock>` and to `Arc<dyn Clock + Send + Sync>`.
///
/// # Examples
///
/// ```
/// use std::sync::Arc;
/// use pawells_common::clock::{ManualClock, SharedClock};
///
/// fn takes(clock: Arc<dyn SharedClock>) -> i64 {
///     clock.now_millis()
/// }
///
/// assert_eq!(takes(Arc::new(ManualClock::new(5_000_000))), 5);
/// ```
pub trait SharedClock: Clock + Send + Sync {}

impl<T: Clock + Send + Sync + ?Sized> SharedClock for T {}

impl<C: Clock + ?Sized> Clock for &C {
    fn now_unix_nanos(&self) -> i64 {
        (**self).now_unix_nanos()
    }
    fn monotonic_nanos(&self) -> u64 {
        (**self).monotonic_nanos()
    }
    fn now_millis(&self) -> i64 {
        (**self).now_millis()
    }
}

impl<C: Clock + ?Sized> Clock for Box<C> {
    fn now_unix_nanos(&self) -> i64 {
        (**self).now_unix_nanos()
    }
    fn monotonic_nanos(&self) -> u64 {
        (**self).monotonic_nanos()
    }
    fn now_millis(&self) -> i64 {
        (**self).now_millis()
    }
}

impl<C: Clock + ?Sized> Clock for Arc<C> {
    fn now_unix_nanos(&self) -> i64 {
        (**self).now_unix_nanos()
    }
    fn monotonic_nanos(&self) -> u64 {
        (**self).monotonic_nanos()
    }
    fn now_millis(&self) -> i64 {
        (**self).now_millis()
    }
}

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/clock/README.md")]
struct ReadmeDoctests;
