#![cfg(all(feature = "resilience", feature = "clock"))]

//! `CircuitBreaker::with_clock` drives the breaker from `Clock::monotonic_nanos`.

use std::sync::Arc;
use std::time::Duration;

use futures_util::FutureExt as _;
use pawells_common::clock::{Clock, ManualClock};
use pawells_common::resilience::{
    CircuitBreaker, CircuitBreakerConfig, CircuitError, CircuitState, ResilienceError,
};

fn config() -> CircuitBreakerConfig {
    CircuitBreakerConfig::default()
        .with_failure_threshold(2)
        .with_reset_timeout(Duration::from_secs(1))
}

fn make(clock: &Arc<ManualClock>) -> CircuitBreaker {
    CircuitBreaker::with_clock(config(), clock.clone()).unwrap()
}

#[test]
fn opens_becomes_half_open_after_the_reset_timeout_and_closes() {
    let clock = Arc::new(ManualClock::new(0));
    let breaker = make(&clock);
    assert_eq!(breaker.state(), CircuitState::Closed);
    breaker.record_failure();
    breaker.record_failure();
    assert_eq!(breaker.state(), CircuitState::Open);
    assert!(!breaker.allows_request());

    clock.advance(Duration::from_millis(999));
    assert_eq!(breaker.state(), CircuitState::Open);
    clock.advance(Duration::from_millis(1));
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
    assert!(breaker.allows_request());

    breaker.record_success();
    assert_eq!(breaker.state(), CircuitState::Closed);
}

#[test]
fn a_half_open_failure_reopens_and_restarts_the_timeout() {
    let clock = Arc::new(ManualClock::new(0));
    let breaker = make(&clock);
    breaker.record_failure();
    breaker.record_failure();
    clock.advance(Duration::from_secs(1));
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
    breaker.record_failure();
    assert_eq!(breaker.state(), CircuitState::Open);
    clock.advance(Duration::from_millis(999));
    assert_eq!(breaker.state(), CircuitState::Open);
    clock.advance(Duration::from_millis(1));
    assert_eq!(breaker.state(), CircuitState::HalfOpen);
}

#[test]
fn call_and_call_async_read_the_clock() {
    let clock = Arc::new(ManualClock::new(0));
    let breaker = make(&clock);
    for _ in 0..2 {
        assert_eq!(
            breaker.call(|| Err::<(), _>("boom")),
            Err(CircuitError::Inner("boom"))
        );
    }
    assert_eq!(breaker.call(|| Ok::<_, &str>(1)), Err(CircuitError::Open));

    clock.advance(Duration::from_secs(1));
    let result = breaker
        .call_async(|| std::future::ready(Ok::<_, &str>(7)))
        .now_or_never()
        .expect("the future is ready");
    assert_eq!(result, Ok(7));
    assert_eq!(breaker.state(), CircuitState::Closed);
}

#[test]
fn the_clock_form_and_the_nanos_form_agree() {
    let clock = Arc::new(ManualClock::new(0));
    let by_clock = make(&clock);
    let by_nanos = CircuitBreaker::new(config()).unwrap();
    let steps: [(u64, bool); 6] = [
        (0, false),
        (10, false),
        (1_010, true),
        (1_011, false),
        (2_011, true),
        (2_012, true),
    ];
    let mut elapsed = 0;
    for (at_ms, success) in steps {
        clock.advance(Duration::from_millis(at_ms - elapsed));
        elapsed = at_ms;
        let nanos = clock.monotonic_nanos();
        if success {
            by_clock.record_success();
            by_nanos.record_success_at_nanos(nanos);
        } else {
            by_clock.record_failure();
            by_nanos.record_failure_at_nanos(nanos);
        }
        assert_eq!(by_clock.state(), by_nanos.state_at_nanos(nanos));
    }
    assert_eq!(by_clock.state(), CircuitState::Closed);
}

#[test]
fn an_invalid_config_is_rejected() {
    let clock = Arc::new(ManualClock::new(0));
    let result = CircuitBreaker::with_clock(
        CircuitBreakerConfig::default().with_failure_threshold(0),
        clock,
    );
    assert!(matches!(result, Err(ResilienceError::InvalidConfig { .. })));
}

#[test]
fn a_breaker_with_a_clock_stays_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<CircuitBreaker>();
}
