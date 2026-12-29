//! The operating-system clock: [`SystemClock`], a [`Clock`] of `pawells-core`.
//!
//! ```
//! use pawells_core::clock::Clock;
//! use pawells_core_native::clock::SystemClock;
//!
//! assert!(SystemClock.now_millis() > 0);
//! ```

use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use pawells_core::clock::Clock;

/// The monotonic origin shared by every `SystemClock` in the process.
static ORIGIN: OnceLock<Instant> = OnceLock::new();

/// The operating-system clock.
///
/// Wall time comes from `SystemTime`; a time before the epoch is negative, and a value outside the
/// `i64` nanosecond range saturates. The monotonic timeline counts nanoseconds from the first use
/// of any `SystemClock` in the process, so all instances agree. The type is `Send + Sync`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_unix_nanos(&self) -> i64 {
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(after) => i64::try_from(after.as_nanos()).unwrap_or(i64::MAX),
            Err(err) => i64::try_from(err.duration().as_nanos()).map_or(i64::MIN, |n| -n),
        }
    }

    fn monotonic_nanos(&self) -> u64 {
        let origin = ORIGIN.get_or_init(Instant::now);
        u64::try_from(origin.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}
