#![cfg(all(feature = "resilience", feature = "testing", feature = "clock"))]

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use pawells_common::clock::{Clock, ManualClock};
use pawells_common::resilience::{SleepFuture, Timer};
use pawells_common::testing::ManualTimer;

/// Records its id in a shared log each time it is woken.
struct Recorder {
    id: u32,
    log: Arc<Mutex<Vec<u32>>>,
}

impl Wake for Recorder {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.log.lock().unwrap().push(self.id);
    }
}

fn recorder(id: u32, log: &Arc<Mutex<Vec<u32>>>) -> Waker {
    Waker::from(Arc::new(Recorder {
        id,
        log: Arc::clone(log),
    }))
}

fn poll(sleep: &mut SleepFuture, waker: &Waker) -> Poll<()> {
    Pin::new(sleep).poll(&mut Context::from_waker(waker))
}

fn timer() -> ManualTimer {
    ManualTimer::new(Arc::new(ManualClock::new(0)))
}

#[test]
fn sleepers_wake_in_deadline_order() {
    let timer = timer();
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut late = timer.sleep(Duration::from_secs(20));
    let mut early = timer.sleep(Duration::from_secs(10));
    assert_eq!(poll(&mut late, &recorder(1, &log)), Poll::Pending);
    assert_eq!(poll(&mut early, &recorder(2, &log)), Poll::Pending);

    timer.advance(Duration::from_secs(9));
    assert!(log.lock().unwrap().is_empty());

    timer.advance(Duration::from_secs(1));
    assert_eq!(*log.lock().unwrap(), [2]);
    assert_eq!(poll(&mut early, &recorder(2, &log)), Poll::Ready(()));
    assert_eq!(poll(&mut late, &recorder(1, &log)), Poll::Pending);

    timer.advance(Duration::from_secs(10));
    assert_eq!(*log.lock().unwrap(), [2, 1]);
    assert_eq!(poll(&mut late, &recorder(1, &log)), Poll::Ready(()));
    assert_eq!(timer.pending(), 0);
}

#[test]
fn one_advance_wakes_all_due_sleepers_in_deadline_order() {
    let timer = timer();
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut third = timer.sleep(Duration::from_secs(30));
    let mut first = timer.sleep(Duration::from_secs(10));
    let mut second = timer.sleep(Duration::from_secs(20));
    assert_eq!(poll(&mut third, &recorder(3, &log)), Poll::Pending);
    assert_eq!(poll(&mut first, &recorder(1, &log)), Poll::Pending);
    assert_eq!(poll(&mut second, &recorder(2, &log)), Poll::Pending);

    timer.advance(Duration::from_secs(60));
    assert_eq!(*log.lock().unwrap(), [1, 2, 3]);
}

#[test]
fn equal_deadlines_wake_in_creation_order() {
    let timer = timer();
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut a = timer.sleep(Duration::from_secs(5));
    let mut b = timer.sleep(Duration::from_secs(5));
    assert_eq!(poll(&mut b, &recorder(2, &log)), Poll::Pending);
    assert_eq!(poll(&mut a, &recorder(1, &log)), Poll::Pending);

    timer.advance(Duration::from_secs(5));
    assert_eq!(*log.lock().unwrap(), [1, 2]);
}

#[test]
fn dropped_sleeper_never_wakes() {
    let timer = timer();
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut dropped = timer.sleep(Duration::from_secs(5));
    let mut kept = timer.sleep(Duration::from_secs(5));
    assert_eq!(poll(&mut dropped, &recorder(1, &log)), Poll::Pending);
    assert_eq!(poll(&mut kept, &recorder(2, &log)), Poll::Pending);
    assert_eq!(timer.pending(), 2);

    drop(dropped);
    assert_eq!(timer.pending(), 1);

    timer.advance(Duration::from_secs(5));
    assert_eq!(*log.lock().unwrap(), [2]);
}

#[test]
fn zero_sleep_is_ready_on_first_poll() {
    let timer = timer();
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut sleep = timer.sleep(Duration::ZERO);
    assert_eq!(poll(&mut sleep, &recorder(1, &log)), Poll::Ready(()));
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn deadline_is_relative_to_the_clock_at_creation() {
    let clock = Arc::new(ManualClock::new(0));
    let timer = ManualTimer::new(Arc::clone(&clock));
    let log = Arc::new(Mutex::new(Vec::new()));
    clock.advance(Duration::from_secs(100));
    let mut sleep = timer.sleep(Duration::from_secs(5));
    assert_eq!(poll(&mut sleep, &recorder(1, &log)), Poll::Pending);

    clock.advance(Duration::from_secs(5));
    assert_eq!(timer.wake_due(), 1);
    assert_eq!(*log.lock().unwrap(), [1]);
    assert_eq!(timer.clock().monotonic_nanos(), 105_000_000_000);
    assert_eq!(poll(&mut sleep, &recorder(1, &log)), Poll::Ready(()));
}

#[test]
fn timer_is_usable_through_references_and_arcs() {
    let timer = Arc::new(timer());
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut sleep = Timer::sleep(&timer, Duration::from_secs(1));
    assert_eq!(poll(&mut sleep, &recorder(1, &log)), Poll::Pending);
    timer.advance(Duration::from_secs(1));
    assert_eq!(poll(&mut sleep, &recorder(1, &log)), Poll::Ready(()));
}
