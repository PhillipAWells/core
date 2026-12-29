#![cfg(feature = "resilience")]

//! The backoff and circuit breaker cases shared with the TypeScript package, in
//! `testdata/vectors/` at the repository root. The files are read at run time, so only running
//! this test needs them. The breaker cases drive a `ManualClock`.

// Test code may use threads, time and files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::time::Duration;

use pawells_core::resilience::{Backoff, BackoffStrategy};
use serde_json::Value;

fn cases(file: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../testdata/vectors/{file}",
        env!("CARGO_MANIFEST_DIR")
    );
    let text = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let mut document: Value = serde_json::from_str(&text).unwrap();
    let cases = document["cases"].take();
    let cases = cases.as_array().unwrap().clone();
    assert!(!cases.is_empty(), "{file}: no cases");
    cases
}

fn text<'a>(case: &'a Value, key: &str) -> &'a str {
    case[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} is not a string in {case}"))
}

fn integer(case: &Value, key: &str) -> u64 {
    case[key]
        .as_u64()
        .unwrap_or_else(|| panic!("{key} is not an unsigned integer in {case}"))
}

fn number(case: &Value, key: &str) -> f64 {
    case[key]
        .as_f64()
        .unwrap_or_else(|| panic!("{key} is not a number in {case}"))
}

#[test]
fn backoff() {
    let mut failures = Vec::new();
    for case in cases("backoff.json") {
        let strategy = match text(&case, "strategy") {
            "exponential" => BackoffStrategy::Exponential,
            "linear" => BackoffStrategy::Linear,
            other => panic!("unknown strategy {other}"),
        };
        let delay = Backoff::default()
            .with_strategy(strategy)
            .with_initial_delay(Duration::from_millis(integer(&case, "initialMs")))
            .with_max_delay(Duration::from_millis(integer(&case, "maxMs")))
            .with_multiplier(number(&case, "multiplier"))
            .with_jitter(number(&case, "jitter"))
            .delay(u32::try_from(integer(&case, "attempt")).unwrap(), || {
                number(&case, "random")
            });
        if delay != Duration::from_millis(integer(&case, "expectedMs")) {
            failures.push(format!("{case}: got {delay:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

mod breaker {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::future::{Future, poll_fn};
    use std::pin::Pin;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};

    use pawells_core::clock::ManualClock;
    use pawells_core::resilience::{
        CircuitBreaker, CircuitBreakerConfig, CircuitError, CircuitState,
    };

    use super::*;

    /// A call that stays pending until its outcome is set.
    struct Pending<'a> {
        outcome: Rc<Cell<Option<Result<(), ()>>>>,
        future: Pin<Box<dyn Future<Output = Result<(), CircuitError<()>>> + 'a>>,
    }

    impl Pending<'_> {
        fn poll(&mut self) -> Poll<Result<(), CircuitError<()>>> {
            self.future
                .as_mut()
                .poll(&mut Context::from_waker(Waker::noop()))
        }
    }

    fn start(breaker: &CircuitBreaker) -> Pending<'_> {
        let outcome = Rc::new(Cell::new(None));
        let seen = Rc::clone(&outcome);
        let future =
            Box::pin(breaker.call_async(move || {
                poll_fn(move |_| seen.get().map_or(Poll::Pending, Poll::Ready))
            }));
        Pending { outcome, future }
    }

    fn state(breaker: &CircuitBreaker) -> Value {
        Value::from(match breaker.state() {
            CircuitState::Closed => "closed",
            CircuitState::Open => "open",
            CircuitState::HalfOpen => "halfOpen",
            _ => "unknown",
        })
    }

    fn small(config: &Value, key: &str) -> u32 {
        u32::try_from(integer(config, key)).unwrap()
    }

    fn run(case: &Value, failures: &mut Vec<String>) {
        let config = &case["config"];
        let probes = &config["maxHalfOpenProbes"];
        let probes = (!probes.is_null()).then(|| small(config, "maxHalfOpenProbes"));
        let clock = Arc::new(ManualClock::new(0));
        let breaker = CircuitBreaker::new(
            CircuitBreakerConfig::default()
                .with_failure_threshold(small(config, "failureThreshold"))
                .with_reset_timeout(Duration::from_millis(integer(config, "resetTimeoutMs")))
                .with_success_threshold(small(config, "successThreshold"))
                .with_max_half_open_probes(probes),
            clock.clone(),
        )
        .unwrap();
        let mut calls = HashMap::new();
        let mut now = 0;
        for (index, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let at = integer(step, "atMs");
            clock.advance(Duration::from_millis(at.checked_sub(now).unwrap()));
            now = at;
            let actual = match text(step, "operation") {
                "start" => {
                    let mut call = start(&breaker);
                    match call.poll() {
                        Poll::Pending => {
                            calls.insert(text(step, "call"), call);
                            Value::from("admitted")
                        }
                        Poll::Ready(Err(CircuitError::Open)) => Value::from("rejected"),
                        Poll::Ready(other) => panic!("unexpected {other:?} at {step}"),
                    }
                }
                operation @ ("succeed" | "fail") => {
                    let mut call = calls.remove(text(step, "call")).unwrap();
                    call.outcome.set(Some(if operation == "succeed" {
                        Ok(())
                    } else {
                        Err(())
                    }));
                    assert!(call.poll().is_ready(), "{step}");
                    state(&breaker)
                }
                "cancel" => {
                    drop(calls.remove(text(step, "call")).unwrap());
                    state(&breaker)
                }
                "recordSuccess" => {
                    breaker.record_success();
                    state(&breaker)
                }
                "recordFailure" => {
                    breaker.record_failure();
                    state(&breaker)
                }
                "reset" => {
                    breaker.reset();
                    state(&breaker)
                }
                "state" => state(&breaker),
                "canExecute" => Value::from(breaker.allows_request()),
                other => panic!("unknown operation {other}"),
            };
            if actual != step["expected"] {
                failures.push(format!(
                    "{}, step {index} {step}: got {actual}",
                    text(case, "name")
                ));
                // Later steps build on this one.
                return;
            }
        }
    }

    #[test]
    fn circuit_breaker() {
        let mut failures = Vec::new();
        for case in cases("circuit-breaker.json") {
            run(&case, &mut failures);
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
