#![cfg(feature = "clock")]

use pawells_core::clock::{Clock, SharedClock};
use pawells_core_native::clock::SystemClock;

#[test]
fn system_clock_is_plausible_and_monotonic() {
    let c = SystemClock;
    // After 2020-01-01.
    assert!(c.now_unix_nanos() > 1_577_836_800_000_000_000);
    let a = c.monotonic_nanos();
    let b = c.monotonic_nanos();
    assert!(b >= a);
    assert!(SystemClock.monotonic_nanos() >= b);
}

#[test]
fn system_clock_is_a_shared_clock() {
    fn assert_shared<T: SharedClock>() {}
    assert_shared::<SystemClock>();
}
