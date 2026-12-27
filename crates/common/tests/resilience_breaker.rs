#![cfg(feature = "resilience")]

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use futures_util::FutureExt as _;
use pawells_common::resilience::{
    CircuitBreaker, CircuitBreakerConfig, CircuitError, CircuitState, ResilienceError,
};

fn make() -> CircuitBreaker {
    CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(3)
            .with_reset_timeout(Duration::from_millis(1000))
            .with_success_threshold(2),
    )
    .unwrap()
}

fn at(base: Instant, millis: u64) -> Instant {
    base + Duration::from_millis(millis)
}

fn trip(breaker: &CircuitBreaker, now: Instant) {
    for _ in 0..3 {
        breaker.record_failure_at(now);
    }
}

#[test]
fn starts_closed_with_defaults() {
    let breaker = CircuitBreaker::default();
    assert_eq!(breaker.state(), CircuitState::Closed);
    assert!(breaker.allows_request());
    assert_eq!(*breaker.config(), CircuitBreakerConfig::default());
}

#[test]
fn opens_after_the_failure_threshold() {
    let breaker = make();
    let t0 = Instant::now();
    breaker.record_failure_at(t0);
    breaker.record_failure_at(t0);
    assert_eq!(breaker.state_at(t0), CircuitState::Closed);
    breaker.record_failure_at(t0);
    assert_eq!(breaker.state_at(t0), CircuitState::Open);
    assert!(!breaker.allows_request_at(t0));
}

#[test]
fn a_success_resets_the_failure_count_while_closed() {
    let breaker = make();
    let t0 = Instant::now();
    breaker.record_failure_at(t0);
    breaker.record_failure_at(t0);
    breaker.record_success_at(t0);
    breaker.record_failure_at(t0);
    breaker.record_failure_at(t0);
    assert_eq!(breaker.state_at(t0), CircuitState::Closed);
}

#[test]
fn half_opens_after_the_reset_timeout() {
    let breaker = make();
    let t0 = Instant::now();
    trip(&breaker, t0);
    assert_eq!(breaker.state_at(at(t0, 999)), CircuitState::Open);
    assert_eq!(breaker.state_at(at(t0, 1000)), CircuitState::HalfOpen);
    assert!(breaker.allows_request_at(at(t0, 1000)));
}

#[test]
fn closes_after_the_success_threshold_in_half_open() {
    let breaker = make();
    let t0 = Instant::now();
    trip(&breaker, t0);
    let t1 = at(t0, 1000);
    breaker.record_success_at(t1);
    assert_eq!(breaker.state_at(t1), CircuitState::HalfOpen);
    breaker.record_success_at(t1);
    assert_eq!(breaker.state_at(t1), CircuitState::Closed);
}

#[test]
fn a_single_success_closes_with_the_default_success_threshold() {
    let breaker = CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(1)
            .with_reset_timeout(Duration::from_millis(10)),
    )
    .unwrap();
    let t0 = Instant::now();
    breaker.record_failure_at(t0);
    assert_eq!(breaker.state_at(at(t0, 10)), CircuitState::HalfOpen);
    breaker.record_success_at(at(t0, 10));
    assert_eq!(breaker.state_at(at(t0, 10)), CircuitState::Closed);
}

#[test]
fn a_half_open_failure_reopens_and_restarts_the_timeout() {
    let breaker = make();
    let t0 = Instant::now();
    trip(&breaker, t0);
    let t1 = at(t0, 1000);
    breaker.record_failure_at(t1);
    assert_eq!(breaker.state_at(t1), CircuitState::Open);
    assert_eq!(breaker.state_at(at(t1, 500)), CircuitState::Open);
    assert_eq!(breaker.state_at(at(t1, 1000)), CircuitState::HalfOpen);
}

#[test]
fn a_half_open_failure_discards_earlier_probe_successes() {
    let breaker = make();
    let t0 = Instant::now();
    trip(&breaker, t0);
    let t1 = at(t0, 1000);
    breaker.record_success_at(t1);
    breaker.record_failure_at(t1);
    assert_eq!(breaker.state_at(t1), CircuitState::Open);
    let t2 = at(t1, 1000);
    assert_eq!(breaker.state_at(t2), CircuitState::HalfOpen);
    breaker.record_success_at(t2);
    assert_eq!(breaker.state_at(t2), CircuitState::HalfOpen);
}

#[test]
fn closing_clears_the_failure_count() {
    let breaker = make();
    let t0 = Instant::now();
    trip(&breaker, t0);
    let t1 = at(t0, 1000);
    breaker.record_success_at(t1);
    breaker.record_success_at(t1);
    breaker.record_failure_at(t1);
    breaker.record_failure_at(t1);
    assert_eq!(breaker.state_at(t1), CircuitState::Closed);
}

#[test]
fn failures_recorded_while_open_are_ignored() {
    let breaker = make();
    let t0 = Instant::now();
    trip(&breaker, t0);
    breaker.record_failure_at(at(t0, 500));
    assert_eq!(breaker.state_at(at(t0, 1000)), CircuitState::HalfOpen);
}

#[test]
fn a_clock_that_runs_backwards_does_not_panic() {
    let breaker = make();
    let t0 = at(Instant::now(), 5000);
    trip(&breaker, t0);
    let earlier = t0.checked_sub(Duration::from_millis(100)).unwrap_or(t0);
    assert_eq!(breaker.state_at(earlier), CircuitState::Open);
}

#[test]
fn reset_closes_the_circuit() {
    let breaker = make();
    let t0 = Instant::now();
    trip(&breaker, t0);
    breaker.reset();
    assert_eq!(breaker.state_at(t0), CircuitState::Closed);
    breaker.record_failure_at(t0);
    assert_eq!(breaker.state_at(t0), CircuitState::Closed);
}

#[test]
fn reset_clears_the_failure_count() {
    let breaker = make();
    let t0 = Instant::now();
    breaker.record_failure_at(t0);
    breaker.record_failure_at(t0);
    breaker.reset();
    breaker.record_failure_at(t0);
    breaker.record_failure_at(t0);
    assert_eq!(breaker.state_at(t0), CircuitState::Closed);
}

#[test]
fn zero_thresholds_are_rejected() {
    for config in [
        CircuitBreakerConfig::default().with_failure_threshold(0),
        CircuitBreakerConfig::default().with_success_threshold(0),
    ] {
        assert!(matches!(
            CircuitBreaker::new(config),
            Err(ResilienceError::InvalidConfig { .. })
        ));
    }
}

#[test]
fn call_returns_the_result_and_records_success() {
    let breaker = make();
    assert_eq!(breaker.call(|| Ok::<_, &str>(42)), Ok(42));
}

#[test]
fn call_records_failures_and_passes_the_error_through() {
    let breaker = make();
    for _ in 0..3 {
        assert_eq!(
            breaker.call(|| Err::<u32, _>("boom")),
            Err(CircuitError::Inner("boom"))
        );
    }
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[test]
fn call_rejects_while_open_without_running_the_operation() {
    let breaker = make();
    trip(&breaker, Instant::now());
    let ran = Cell::new(false);
    let result = breaker.call(|| {
        ran.set(true);
        Ok::<_, &str>(1)
    });
    assert_eq!(result, Err(CircuitError::Open));
    assert!(!ran.get());
}

#[tokio::test]
async fn call_async_returns_the_result_and_records_success() {
    let breaker = make();
    let result = breaker.call_async(|| async { Ok::<_, &str>(42) }).await;
    assert_eq!(result, Ok(42));
}

#[tokio::test]
async fn call_async_records_failures_and_passes_the_error_through() {
    let breaker = make();
    for _ in 0..3 {
        let result = breaker.call_async(|| async { Err::<u32, _>("boom") }).await;
        assert_eq!(result, Err(CircuitError::Inner("boom")));
    }
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[tokio::test]
async fn call_async_rejects_while_open_without_invoking_the_operation() {
    let breaker = make();
    trip(&breaker, Instant::now());
    let invoked = Cell::new(false);
    let result = breaker
        .call_async(|| {
            invoked.set(true);
            async { Ok::<_, &str>(1) }
        })
        .await;
    assert_eq!(result, Err(CircuitError::Open));
    assert!(!invoked.get());
}

#[test]
fn a_dropped_call_async_future_records_nothing() {
    let breaker =
        CircuitBreaker::new(CircuitBreakerConfig::default().with_failure_threshold(1)).unwrap();
    let pending = breaker.call_async(std::future::pending::<Result<(), &str>>);
    assert!(pending.now_or_never().is_none());
    assert_eq!(breaker.state(), CircuitState::Closed);
}

#[test]
fn dropping_a_call_async_future_that_was_never_polled_records_nothing() {
    let breaker =
        CircuitBreaker::new(CircuitBreakerConfig::default().with_failure_threshold(1)).unwrap();
    let future = breaker.call_async(|| async { Err::<(), _>("boom") });
    drop(future);
    assert_eq!(breaker.state(), CircuitState::Closed);
}

fn boom() -> Result<(), &'static str> {
    panic!("boom");
}

fn one_failure_breaker(reset_timeout: Duration) -> CircuitBreaker {
    CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(1)
            .with_reset_timeout(reset_timeout),
    )
    .unwrap()
}

#[test]
fn a_panic_in_call_counts_as_a_failure_and_still_unwinds() {
    let breaker = one_failure_breaker(Duration::from_secs(3600));
    let outcome = catch_unwind(AssertUnwindSafe(|| breaker.call(boom)));
    assert!(outcome.is_err());
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[test]
fn a_panic_in_call_async_counts_as_a_failure_and_still_unwinds() {
    let breaker = one_failure_breaker(Duration::from_secs(3600));
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        breaker.call_async(|| async { boom() }).now_or_never()
    }));
    assert!(outcome.is_err());
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[test]
fn a_panic_while_building_the_call_async_future_counts_as_a_failure() {
    let breaker = one_failure_breaker(Duration::from_secs(3600));
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        breaker
            .call_async(|| -> std::future::Ready<Result<(), &'static str>> { panic!("boom") })
            .now_or_never()
    }));
    assert!(outcome.is_err());
    assert_eq!(breaker.state(), CircuitState::Open);
}

/// A breaker that tripped long enough ago to be half-open now, without sleeping.
fn half_open_breaker() -> CircuitBreaker {
    let breaker = one_failure_breaker(Duration::from_secs(60));
    let opened = Instant::now()
        .checked_sub(Duration::from_secs(120))
        .expect("the monotonic clock is past two minutes");
    breaker.record_failure_at(opened);
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
    breaker
}

#[test]
fn a_panicking_half_open_probe_reopens_the_circuit() {
    let breaker = half_open_breaker();

    let outcome = catch_unwind(AssertUnwindSafe(|| breaker.call(boom)));
    assert!(outcome.is_err());
    assert_eq!(breaker.state(), CircuitState::Open);
    assert!(!breaker.allows_request());
}

#[test]
fn a_panicking_async_half_open_probe_reopens_the_circuit() {
    let breaker = half_open_breaker();

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        breaker.call_async(|| async { boom() }).now_or_never()
    }));
    assert!(outcome.is_err());
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[test]
fn a_late_call_outcome_from_before_a_transition_is_ignored() {
    // A zero reset timeout makes the circuit half-open as soon as it opens.
    let breaker = CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(2)
            .with_reset_timeout(Duration::ZERO),
    )
    .unwrap();
    let result = breaker.call(|| {
        breaker.record_failure();
        breaker.record_failure();
        Ok::<_, &str>(())
    });
    assert_eq!(result, Ok(()));
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
}

#[test]
fn a_call_outcome_from_before_a_reset_is_ignored() {
    let breaker =
        CircuitBreaker::new(CircuitBreakerConfig::default().with_failure_threshold(1)).unwrap();
    let result = breaker.call(|| {
        breaker.reset();
        Err::<(), _>("boom")
    });
    assert_eq!(result, Err(CircuitError::Inner("boom")));
    assert_eq!(breaker.state(), CircuitState::Closed);
}

#[test]
fn display_messages() {
    assert_eq!(
        CircuitError::<&str>::Open.to_string(),
        "circuit breaker is open"
    );
    assert_eq!(CircuitError::Inner("boom").to_string(), "boom");
}

#[derive(Debug, thiserror::Error)]
#[error("outer")]
struct Outer(#[source] Leaf);

#[derive(Debug, thiserror::Error)]
#[error("leaf")]
struct Leaf;

#[test]
fn circuit_error_inner_is_transparent_to_the_source_chain() {
    use std::error::Error as _;

    let error = CircuitError::Inner(Outer(Leaf));
    assert_eq!(error.to_string(), "outer");
    assert_eq!(
        error.source().map(ToString::to_string),
        Some("leaf".to_owned())
    );
    assert!(CircuitError::<Outer>::Open.source().is_none());
}

#[test]
fn record_success_without_an_instant_resets_the_failure_count() {
    let breaker = make();
    breaker.record_failure();
    breaker.record_failure();
    breaker.record_success();
    breaker.record_failure();
    breaker.record_failure();
    assert_eq!(breaker.state(), CircuitState::Closed);
    breaker.record_failure();
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[test]
fn record_success_without_an_instant_closes_a_half_open_circuit() {
    let breaker = half_open_breaker();
    breaker.record_success();
    assert_eq!(breaker.state(), CircuitState::Closed);
}

#[test]
fn dropping_a_pending_call_async_future_during_an_unrelated_panic_records_nothing() {
    let breaker = one_failure_breaker(Duration::from_secs(3600));
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let mut pending = Box::pin(breaker.call_async(std::future::pending::<Result<(), &str>>));
        assert!((&mut pending).now_or_never().is_none());
        // `pending` is dropped while this unrelated panic unwinds.
        panic!("unrelated");
    }));
    assert!(outcome.is_err());
    assert_eq!(breaker.state(), CircuitState::Closed);
}

#[test]
fn a_panic_in_a_later_poll_of_call_async_counts_as_a_failure() {
    let breaker = one_failure_breaker(Duration::from_secs(3600));
    let polls = Cell::new(0_u32);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let mut future = Box::pin(breaker.call_async(|| {
            std::future::poll_fn(|cx| -> std::task::Poll<Result<(), &str>> {
                polls.set(polls.get() + 1);
                if polls.get() == 1 {
                    cx.waker().wake_by_ref();
                    return std::task::Poll::Pending;
                }
                panic!("second poll")
            })
        }));
        assert!((&mut future).now_or_never().is_none());
        assert_eq!(breaker.state(), CircuitState::Closed);
        let _ = (&mut future).now_or_never();
    }));
    assert!(outcome.is_err());
    assert_eq!(polls.get(), 2);
    assert_eq!(breaker.state(), CircuitState::Open);
}

fn limited_probe_breaker(max: u32) -> CircuitBreaker {
    let breaker = CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(1)
            .with_reset_timeout(Duration::from_secs(60))
            .with_success_threshold(2)
            .with_max_half_open_probes(Some(max)),
    )
    .unwrap();
    let opened = Instant::now()
        .checked_sub(Duration::from_secs(120))
        .expect("the monotonic clock is past two minutes");
    breaker.record_failure_at(opened);
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
    breaker
}

#[test]
fn max_half_open_probes_defaults_to_one_and_rejects_zero() {
    assert_eq!(
        CircuitBreakerConfig::default().max_half_open_probes,
        Some(1)
    );
    assert!(matches!(
        CircuitBreakerConfig::default()
            .with_max_half_open_probes(Some(0))
            .validate(),
        Err(ResilienceError::InvalidConfig { .. })
    ));
    assert!(
        CircuitBreakerConfig::default()
            .with_max_half_open_probes(Some(1))
            .validate()
            .is_ok()
    );
}

#[test]
fn half_open_admits_at_most_max_probes_at_once() {
    let breaker = limited_probe_breaker(1);
    let nested = breaker.call(|| {
        assert!(!breaker.allows_request());
        Ok::<_, &str>(breaker.call(|| Ok::<_, &str>(())))
    });
    assert_eq!(nested, Ok(Err(CircuitError::Open)));
    // The probe finished (one of two successes), so its slot is free again.
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
    assert!(breaker.allows_request());
    assert_eq!(breaker.call(|| Ok::<_, &str>(1)), Ok(1));
    assert_eq!(breaker.state(), CircuitState::Closed);
}

#[test]
fn a_cancelled_probe_releases_its_slot() {
    let breaker = limited_probe_breaker(1);
    let pending = breaker.call_async(std::future::pending::<Result<(), &str>>);
    let mut pending = Box::pin(pending);
    assert!((&mut pending).now_or_never().is_none());
    assert!(!breaker.allows_request());
    drop(pending);
    assert!(breaker.allows_request());
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
}

#[test]
fn a_panicking_probe_releases_its_slot_and_reopens() {
    let breaker = limited_probe_breaker(1);
    let outcome = catch_unwind(AssertUnwindSafe(|| breaker.call(boom)));
    assert!(outcome.is_err());
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[test]
fn concurrent_half_open_admission_respects_the_probe_limit() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicU32, Ordering};

    const THREADS: u32 = 8;
    const MAX: u32 = 3;
    let breaker = Arc::new(limited_probe_breaker(MAX));
    let running = Arc::new(AtomicU32::new(0));
    let peak = Arc::new(AtomicU32::new(0));
    let barrier = Arc::new(Barrier::new(THREADS as usize));

    let handles: Vec<_> = (0..THREADS)
        .map(|_| {
            let (breaker, running, peak, barrier) = (
                Arc::clone(&breaker),
                Arc::clone(&running),
                Arc::clone(&peak),
                Arc::clone(&barrier),
            );
            thread::spawn(move || {
                barrier.wait();
                let mut admitted = 0_u32;
                for _ in 0..200 {
                    let result = breaker.call(|| {
                        let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        thread::yield_now();
                        running.fetch_sub(1, Ordering::SeqCst);
                        // Fail so the circuit never closes; the next probe reopens it.
                        Err::<(), _>("probe")
                    });
                    if matches!(result, Err(CircuitError::Inner(_))) {
                        admitted += 1;
                    }
                }
                admitted
            })
        })
        .collect();
    let admitted: u32 = handles.into_iter().map(|h| h.join().unwrap()).sum();

    assert!(admitted >= 1);
    assert!(peak.load(Ordering::SeqCst) <= MAX);
    // A failing probe reopened the circuit with a 60 s timeout.
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[test]
fn survives_concurrent_use_from_many_threads() {
    const THREADS: usize = 8;
    const PER_THREAD: usize = 100;

    let breaker = Arc::new(
        CircuitBreaker::new(
            CircuitBreakerConfig::default()
                .with_failure_threshold(u32::try_from(THREADS * PER_THREAD).unwrap()),
        )
        .unwrap(),
    );
    let now = Instant::now();

    let handles: Vec<_> = (0..THREADS)
        .map(|_| {
            let breaker = Arc::clone(&breaker);
            thread::spawn(move || {
                let mut rejected = 0_usize;
                for _ in 0..PER_THREAD {
                    // Closed until the very last failure lands.
                    if !breaker.allows_request_at(now) {
                        rejected += 1;
                    }
                    breaker.record_failure_at(now);
                }
                rejected
            })
        })
        .collect();
    let rejected: usize = handles.into_iter().map(|h| h.join().unwrap()).sum();

    // Exactly `THREADS * PER_THREAD` failures were counted: no update was lost, and the
    // circuit opened only on the very last one, so no thread ever saw it open.
    assert_eq!(rejected, 0);
    assert_eq!(breaker.state_at(now), CircuitState::Open);
    breaker.reset();
    assert_eq!(breaker.state_at(now), CircuitState::Closed);
}

#[test]
fn concurrent_calls_through_the_breaker() {
    let breaker = Arc::new(CircuitBreaker::default());
    let handles: Vec<_> = (0..8)
        .map(|worker| {
            let breaker = Arc::clone(&breaker);
            thread::spawn(move || {
                let mut ran = 0_u32;
                for i in 0..500 {
                    let result = breaker.call(|| {
                        if (worker + i) % 3 == 0 {
                            Err("x")
                        } else {
                            Ok(i)
                        }
                    });
                    match result {
                        Ok(value) => {
                            assert_eq!(value, i);
                            ran += 1;
                        }
                        Err(CircuitError::Inner(error)) => {
                            assert_eq!(error, "x");
                            ran += 1;
                        }
                        Err(CircuitError::Open) => {}
                        Err(_) => unreachable!("unknown circuit error"),
                    }
                    // Every observed state is one of the three; the read never deadlocks.
                    assert!(matches!(
                        breaker.state(),
                        CircuitState::Closed | CircuitState::Open | CircuitState::HalfOpen
                    ));
                }
                ran
            })
        })
        .collect();
    let ran: u32 = handles.into_iter().map(|h| h.join().unwrap()).sum();
    // At most one failure in three and a threshold of 5 consecutive failures: the shared
    // failure count can still reach 5 under interleaving, so only a lower bound holds.
    assert!(ran >= 1);
    // Whatever interleaving happened, the breaker is still usable.
    breaker.reset();
    assert_eq!(breaker.state(), CircuitState::Closed);
    assert_eq!(breaker.call(|| Ok::<_, &str>(1)), Ok(1));
}

#[test]
fn concurrent_half_open_probes_close_the_circuit_exactly_once() {
    use std::sync::Barrier;

    const THREADS: usize = 8;
    let breaker = Arc::new(
        CircuitBreaker::new(
            CircuitBreakerConfig::default()
                .with_failure_threshold(1)
                .with_reset_timeout(Duration::from_secs(60))
                .with_success_threshold(3)
                .with_max_half_open_probes(None),
        )
        .unwrap(),
    );
    let opened = Instant::now()
        .checked_sub(Duration::from_secs(120))
        .expect("the monotonic clock is past two minutes");
    breaker.record_failure_at(opened);
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
    let barrier = Arc::new(Barrier::new(THREADS));

    let handles: Vec<_> = (0..THREADS)
        .map(|_| {
            let (breaker, barrier) = (Arc::clone(&breaker), Arc::clone(&barrier));
            thread::spawn(move || {
                barrier.wait();
                breaker.call(|| Ok::<_, &str>(()))
            })
        })
        .collect();
    for handle in handles {
        // Half-open admits every probe (no limit), and closing never rejects.
        assert_eq!(handle.join().unwrap(), Ok(()));
    }
    assert_eq!(breaker.state(), CircuitState::Closed);
    // Closed with a clean failure count: a single failure (threshold 1) opens it again.
    breaker.record_failure();
    assert_eq!(breaker.state(), CircuitState::Open);
}
