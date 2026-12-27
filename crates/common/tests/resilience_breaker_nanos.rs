#![cfg(feature = "resilience")]

//! The nanosecond forms of the breaker are the core path; the `Instant` forms wrap them and
//! must agree on every transition.

use std::time::{Duration, Instant};

use pawells_common::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitState};

const MS: u64 = 1_000_000;

fn make() -> CircuitBreaker {
    CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(2)
            .with_reset_timeout(Duration::from_millis(1000))
            .with_success_threshold(2),
    )
    .unwrap()
}

#[test]
fn external_time_breaker_validates_and_runs_on_the_nanos_forms() {
    let invalid = CircuitBreakerConfig::default().with_failure_threshold(0);
    assert!(CircuitBreaker::with_external_time(invalid).is_err());
    let breaker = CircuitBreaker::with_external_time(
        CircuitBreakerConfig::default()
            .with_failure_threshold(1)
            .with_reset_timeout(Duration::from_millis(10)),
    )
    .unwrap();
    breaker.record_failure_at_nanos(0);
    assert_eq!(breaker.state_at_nanos(5 * MS), CircuitState::Open);
    assert_eq!(breaker.state_at_nanos(10 * MS), CircuitState::HalfOpen);
}

#[derive(Clone, Copy)]
enum Step {
    Failure,
    Success,
    Check,
}

/// A script of (millisecond offset, step) covering close, open, half-open, reopen and close.
const SCRIPT: &[(u64, Step)] = &[
    (0, Step::Check),
    (10, Step::Failure),
    (20, Step::Success),
    (30, Step::Failure),
    (40, Step::Failure),
    (41, Step::Check),
    (500, Step::Failure),
    (999, Step::Check),
    (1040, Step::Check),
    (1041, Step::Failure),
    (1500, Step::Check),
    (2041, Step::Check),
    (2042, Step::Success),
    (2043, Step::Check),
    (2044, Step::Success),
    (2045, Step::Check),
];

#[test]
fn the_instant_forms_and_the_nanos_forms_agree_on_every_transition() {
    let by_instant = make();
    let by_nanos = make();
    let base = Instant::now();
    let origin = 5_000_000_000_u64;
    let mut seen = Vec::new();
    for &(offset, step) in SCRIPT {
        let at = base + Duration::from_millis(offset);
        let nanos = origin + offset * MS;
        match step {
            Step::Failure => {
                by_instant.record_failure_at(at);
                by_nanos.record_failure_at_nanos(nanos);
            }
            Step::Success => {
                by_instant.record_success_at(at);
                by_nanos.record_success_at_nanos(nanos);
            }
            Step::Check => {}
        }
        let a = by_instant.state_at(at);
        let b = by_nanos.state_at_nanos(nanos);
        assert_eq!(a, b, "state differs at {offset} ms");
        assert_eq!(
            by_instant.allows_request_at(at),
            by_nanos.allows_request_at_nanos(nanos),
            "admission differs at {offset} ms"
        );
        seen.push(a);
    }
    for state in [
        CircuitState::Closed,
        CircuitState::Open,
        CircuitState::HalfOpen,
    ] {
        assert!(seen.contains(&state), "script never reached {state:?}");
    }
    assert_eq!(seen.last(), Some(&CircuitState::Closed));
}

#[test]
fn nanos_forms_open_half_open_and_close_without_any_clock() {
    let breaker = make();
    breaker.record_failure_at_nanos(0);
    breaker.record_failure_at_nanos(0);
    assert_eq!(breaker.state_at_nanos(0), CircuitState::Open);
    assert!(!breaker.allows_request_at_nanos(999 * MS));
    assert_eq!(breaker.state_at_nanos(999 * MS), CircuitState::Open);
    assert_eq!(breaker.state_at_nanos(1000 * MS), CircuitState::HalfOpen);
    breaker.record_success_at_nanos(1000 * MS);
    assert_eq!(breaker.state_at_nanos(1000 * MS), CircuitState::HalfOpen);
    breaker.record_success_at_nanos(1000 * MS);
    assert_eq!(breaker.state_at_nanos(1000 * MS), CircuitState::Closed);
}

#[test]
fn a_nanos_value_before_the_opening_counts_as_no_time_elapsed() {
    let breaker = make();
    breaker.record_failure_at_nanos(5_000 * MS);
    breaker.record_failure_at_nanos(5_000 * MS);
    assert_eq!(breaker.state_at_nanos(0), CircuitState::Open);
    assert_eq!(breaker.state_at_nanos(u64::MAX), CircuitState::HalfOpen);
}

#[test]
fn an_instant_before_the_first_one_seen_counts_as_the_start_of_the_timeline() {
    let breaker = make();
    let base = Instant::now();
    breaker.record_failure_at(base + Duration::from_secs(5));
    breaker.record_failure_at(base + Duration::from_secs(5));
    assert_eq!(breaker.state_at(base), CircuitState::Open);
    assert_eq!(
        breaker.state_at(base + Duration::from_secs(6)),
        CircuitState::HalfOpen
    );
}

#[test]
fn a_huge_reset_timeout_saturates_instead_of_overflowing() {
    let breaker = CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(1)
            .with_reset_timeout(Duration::MAX),
    )
    .unwrap();
    breaker.record_failure_at_nanos(0);
    assert_eq!(breaker.state_at_nanos(u64::MAX - 1), CircuitState::Open);
}
