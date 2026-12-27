#![cfg(feature = "clock")]

use std::sync::Arc;
use std::time::Duration;

use pawells_common::clock::{Clock, ManualClock, SharedClock};

#[test]
fn advance_moves_both_timelines() {
    let c = ManualClock::new(5_000_000_000);
    c.advance(Duration::from_millis(1500));
    assert_eq!(c.now_unix_nanos(), 6_500_000_000);
    assert_eq!(c.monotonic_nanos(), 1_500_000_000);
    assert_eq!(c.now_millis(), 6_500);
}

#[test]
fn monotonic_never_decreases_when_wall_is_set_back() {
    let c = ManualClock::default();
    c.advance(Duration::from_secs(10));
    let before = c.monotonic_nanos();
    c.set_unix_nanos(-42);
    assert_eq!(c.now_unix_nanos(), -42);
    assert_eq!(c.monotonic_nanos(), before);
    c.advance(Duration::ZERO);
    assert_eq!(c.monotonic_nanos(), before);
}

#[test]
fn advance_saturates_at_the_bounds() {
    let c = ManualClock::new(i64::MAX - 10);
    c.advance(Duration::from_nanos(100));
    assert_eq!(c.now_unix_nanos(), i64::MAX);
    c.advance(Duration::MAX);
    assert_eq!(c.now_unix_nanos(), i64::MAX);
    assert_eq!(c.monotonic_nanos(), u64::MAX);
    c.advance(Duration::from_secs(1));
    assert_eq!(c.monotonic_nanos(), u64::MAX);
}

#[test]
fn now_millis_truncates_toward_zero() {
    let c = ManualClock::new(-1_999_999);
    assert_eq!(c.now_millis(), -1);
    c.set_unix_nanos(1_999_999);
    assert_eq!(c.now_millis(), 1);
}

#[test]
fn clock_is_object_safe_without_send_sync() {
    let boxed: Box<dyn Clock> = Box::new(ManualClock::new(7_000_000));
    assert_eq!(boxed.now_millis(), 7);
    let arc: Arc<dyn Clock> = Arc::new(ManualClock::new(9_000_000));
    assert_eq!(arc.now_millis(), 9);
    let by_ref: &dyn Clock = &*arc;
    assert_eq!(by_ref.now_unix_nanos(), 9_000_000);
}

#[test]
fn a_clock_that_is_not_send_implements_the_trait() {
    struct Local(std::cell::Cell<i64>);
    impl Clock for Local {
        fn now_unix_nanos(&self) -> i64 {
            self.0.get()
        }
        fn monotonic_nanos(&self) -> u64 {
            0
        }
    }
    let c: Box<dyn Clock> = Box::new(Local(std::cell::Cell::new(3_000_000)));
    assert_eq!(c.now_millis(), 3);
}

#[test]
fn manual_clock_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ManualClock>();
}

#[test]
fn shared_manual_clock_is_seen_through_arc() {
    let c = Arc::new(ManualClock::new(0));
    let dynamic: Arc<dyn Clock + Send + Sync> = c.clone();
    c.advance(Duration::from_secs(1));
    assert_eq!(dynamic.monotonic_nanos(), 1_000_000_000);
}

#[cfg(not(target_arch = "wasm32"))]
mod system {
    use pawells_common::clock::{Clock, SystemClock};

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
    fn system_clock_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SystemClock>();
    }
}

mod iso {
    use pawells_common::clock::format_iso8601_millis as fmt;

    const DAY: i64 = 86_400_000;

    #[test]
    fn golden_table() {
        let table: [(i64, &str); 22] = [
            (0, "1970-01-01T00:00:00.000Z"),
            (5, "1970-01-01T00:00:00.005Z"),
            (45, "1970-01-01T00:00:00.045Z"),
            (1_700_000_000_123, "2023-11-14T22:13:20.123Z"),
            (1_709_164_800_000, "2024-02-29T00:00:00.000Z"),
            (1_709_164_800_000 + DAY, "2024-03-01T00:00:00.000Z"),
            (-1, "1969-12-31T23:59:59.999Z"),
            (-1000, "1969-12-31T23:59:59.000Z"),
            (-DAY, "1969-12-31T00:00:00.000Z"),
            (-DAY - 1, "1969-12-30T23:59:59.999Z"),
            (-2_203_891_200_000, "1900-03-01T00:00:00.000Z"),
            (-2_203_891_200_000 - DAY, "1900-02-28T00:00:00.000Z"),
            (951_782_400_000, "2000-02-29T00:00:00.000Z"),
            (951_782_400_000 + DAY, "2000-03-01T00:00:00.000Z"),
            (946_684_799_999, "1999-12-31T23:59:59.999Z"),
            (946_684_800_000, "2000-01-01T00:00:00.000Z"),
            (253_402_300_799_999, "9999-12-31T23:59:59.999Z"),
            (253_402_300_800_000, "+010000-01-01T00:00:00.000Z"),
            (-62_167_219_200_000, "0000-01-01T00:00:00.000Z"),
            (-62_167_219_200_001, "-000001-12-31T23:59:59.999Z"),
            (i64::MAX, "+292278994-08-17T07:12:55.807Z"),
            (i64::MIN, "-292275055-05-16T16:47:04.192Z"),
        ];
        for (ms, expected) in table {
            assert_eq!(fmt(ms), expected, "{ms}");
        }
    }
}

// ---- SharedClock ----

fn assert_shared<T: SharedClock + ?Sized>() {}

#[test]
fn shared_clock_is_implemented_for_thread_safe_clocks() {
    assert_shared::<ManualClock>();
    assert_shared::<Arc<ManualClock>>();
    assert_shared::<Box<dyn SharedClock>>();
    assert_shared::<dyn SharedClock>();
    #[cfg(not(target_arch = "wasm32"))]
    assert_shared::<pawells_common::clock::SystemClock>();
}

#[test]
fn arc_dyn_shared_clock_is_accepted_and_coerces() {
    fn takes(c: Arc<dyn SharedClock>) -> i64 {
        c.now_millis()
    }
    fn takes_clock(c: Arc<dyn Clock>) -> i64 {
        c.now_millis()
    }
    fn takes_send_sync(c: Arc<dyn Clock + Send + Sync>) -> i64 {
        c.now_millis()
    }
    assert_eq!(takes(Arc::new(ManualClock::new(7_000_000))), 7);
    let shared: Arc<dyn SharedClock> = Arc::new(ManualClock::new(8_000_000));
    assert_eq!(takes_clock(shared.clone()), 8);
    assert_eq!(takes_send_sync(shared), 8);
}

#[test]
fn advance_moves_both_timelines_together_under_concurrency() {
    let clock = Arc::new(ManualClock::new(0));
    let writer = {
        let clock = Arc::clone(&clock);
        std::thread::spawn(move || {
            for _ in 0..10_000 {
                clock.advance(Duration::from_nanos(3));
            }
        })
    };
    for _ in 0..10_000 {
        let (wall, mono) = clock.snapshot();
        assert_eq!(u64::try_from(wall).unwrap(), mono);
    }
    writer.join().unwrap();
    assert_eq!(clock.snapshot(), (30_000, 30_000));
}
