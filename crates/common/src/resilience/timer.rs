//! The runtime-free timer port.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// The future returned by [`Timer::sleep`]: boxed, type-erased and not `Send`.
pub type SleepFuture = Pin<Box<dyn Future<Output = ()>>>;

/// A source of sleeps, so code that waits does not name an async runtime.
///
/// The trait is object safe. [`sleep`](Self::sleep) returns a boxed future that is not `Send`,
/// because the futures of the messaging layer are not `Send` either and a single-threaded
/// browser timer cannot be. Dropping the future cancels the sleep. An implementation backed by
/// a runtime (for example `tokio::time::sleep`) lives in the crate that owns the runtime; the
/// deterministic `ManualTimer` for tests is in the `testing` module.
///
/// ```
/// use std::time::Duration;
/// use pawells_common::resilience::{SleepFuture, Timer};
///
/// struct Immediate;
///
/// impl Timer for Immediate {
///     fn sleep(&self, _duration: Duration) -> SleepFuture {
///         Box::pin(std::future::ready(()))
///     }
/// }
///
/// let _sleep = Immediate.sleep(Duration::from_secs(1));
/// ```
pub trait Timer {
    /// A future that completes once `duration` has passed on this timer's timeline.
    fn sleep(&self, duration: Duration) -> SleepFuture;
}

impl<T: Timer + ?Sized> Timer for &T {
    fn sleep(&self, duration: Duration) -> SleepFuture {
        (**self).sleep(duration)
    }
}

impl<T: Timer + ?Sized> Timer for Box<T> {
    fn sleep(&self, duration: Duration) -> SleepFuture {
        (**self).sleep(duration)
    }
}

impl<T: Timer + ?Sized> Timer for Arc<T> {
    fn sleep(&self, duration: Duration) -> SleepFuture {
        (**self).sleep(duration)
    }
}
