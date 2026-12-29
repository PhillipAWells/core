#![cfg(feature = "resilience")]

use std::cell::{Cell, RefCell};
use std::future::ready;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pawells_core::clock::ManualClock;
use pawells_core::resilience::{
    Backoff, BackoffStrategy, CircuitBreaker, CircuitBreakerConfig, CircuitError, CircuitState,
    ResilienceError, Retry, RetryError, RetryPolicy, retry,
};

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// 100 ms initial delay, 1 s cap, multiplier 2, no jitter, `max_retries` retries.
fn policy(max_retries: u32) -> RetryPolicy {
    RetryPolicy::default()
        .with_max_retries(max_retries)
        .with_backoff(
            Backoff::default()
                .with_initial_delay(ms(100))
                .with_max_delay(ms(1000))
                .with_multiplier(2.0)
                .with_jitter(0.0),
        )
}

#[tokio::test]
async fn returns_the_value_when_the_first_attempt_succeeds() {
    let calls = Cell::new(0_u32);
    let slept = RefCell::new(Vec::new());
    let result = retry(
        &policy(3),
        |_| {
            calls.set(calls.get() + 1);
            ready(Ok::<_, &str>("success"))
        },
        |delay| {
            slept.borrow_mut().push(delay);
            ready(())
        },
    )
    .await;
    assert_eq!(result, Ok("success"));
    assert_eq!(calls.get(), 1);
    assert!(slept.borrow().is_empty());
}

#[tokio::test]
async fn returns_the_value_after_retrying_failures() {
    let calls = Cell::new(0_u32);
    let slept = RefCell::new(Vec::new());
    let result = retry(
        &policy(3),
        |attempt| {
            calls.set(calls.get() + 1);
            ready(if attempt < 2 {
                Err("flaky")
            } else {
                Ok("success")
            })
        },
        |delay| {
            slept.borrow_mut().push(delay);
            ready(())
        },
    )
    .await;
    assert_eq!(result, Ok("success"));
    assert_eq!(calls.get(), 3);
    assert_eq!(*slept.borrow(), [ms(100), ms(200)]);
}

#[tokio::test]
async fn passes_the_zero_based_attempt_number_to_the_operation() {
    let seen = RefCell::new(Vec::new());
    let _ = retry(
        &policy(3),
        |attempt| {
            seen.borrow_mut().push(attempt);
            ready(Err::<(), _>("fail"))
        },
        |_| ready(()),
    )
    .await;
    assert_eq!(*seen.borrow(), [0, 1, 2, 3]);
}

#[tokio::test]
async fn exhaustion_carries_the_attempt_count_and_the_last_error() {
    let calls = Cell::new(0_u32);
    let slept = RefCell::new(Vec::new());
    let result = retry(
        &policy(2),
        |attempt| {
            calls.set(calls.get() + 1);
            ready(Err::<(), _>(format!("failure {attempt}")))
        },
        |delay| {
            slept.borrow_mut().push(delay);
            ready(())
        },
    )
    .await;
    assert_eq!(
        result,
        Err(RetryError::Exhausted {
            attempts: 3,
            last_error: "failure 2".to_owned(),
        })
    );
    assert_eq!(calls.get(), 3);
    // No sleep after the final attempt.
    assert_eq!(slept.borrow().len(), 2);
}

#[tokio::test]
async fn runs_exactly_max_retries_plus_one_attempts() {
    let calls = Cell::new(0_u32);
    let result = retry(
        &policy(4),
        |_| {
            calls.set(calls.get() + 1);
            ready(Err::<(), _>("fails"))
        },
        |_| ready(()),
    )
    .await;
    assert_eq!(result.unwrap_err().attempts(), 5);
    assert_eq!(calls.get(), 5);
}

#[tokio::test]
async fn does_not_retry_when_max_retries_is_zero() {
    let calls = Cell::new(0_u32);
    let slept = Cell::new(0_u32);
    let result = retry(
        &policy(0),
        |_| {
            calls.set(calls.get() + 1);
            ready(Err::<(), _>("fails"))
        },
        |_| {
            slept.set(slept.get() + 1);
            ready(())
        },
    )
    .await;
    assert_eq!(
        result,
        Err(RetryError::Exhausted {
            attempts: 1,
            last_error: "fails",
        })
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(slept.get(), 0);
}

#[tokio::test]
async fn the_default_policy_makes_four_attempts() {
    let calls = Cell::new(0_u32);
    let result = retry(
        &RetryPolicy::default(),
        |_| {
            calls.set(calls.get() + 1);
            ready(Err::<(), _>("fail"))
        },
        |_| ready(()),
    )
    .await;
    assert!(result.is_err());
    assert_eq!(calls.get(), 4);
}

#[tokio::test]
async fn should_retry_returning_false_stops_immediately() {
    let calls = Cell::new(0_u32);
    let slept = Cell::new(0_u32);
    let hook_calls = Arc::new(AtomicU32::new(0));
    let hook_counter = Arc::clone(&hook_calls);
    let result = Retry::new(policy(3))
        .with_should_retry(move |_: &&str, _| {
            hook_counter.fetch_add(1, Ordering::SeqCst);
            false
        })
        .run(
            |_| {
                calls.set(calls.get() + 1);
                ready(Err::<(), _>("fatal"))
            },
            |_| {
                slept.set(slept.get() + 1);
                ready(())
            },
        )
        .await;
    assert_eq!(
        result,
        Err(RetryError::Stopped {
            attempts: 1,
            last_error: "fatal",
        })
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(hook_calls.load(Ordering::SeqCst), 1);
    assert_eq!(slept.get(), 0);
}

#[tokio::test]
async fn should_retry_returning_true_continues() {
    let result = Retry::new(policy(3))
        .with_should_retry(|_: &&str, _| true)
        .run(
            |attempt| {
                ready(if attempt == 0 {
                    Err("fail")
                } else {
                    Ok("success")
                })
            },
            |_| ready(()),
        )
        .await;
    assert_eq!(result, Ok("success"));
}

#[tokio::test]
async fn should_retry_sees_each_failed_attempt_except_the_last() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&seen);
    let result = Retry::new(policy(3))
        .with_should_retry(move |error: &String, attempt| {
            recorder.lock().unwrap().push((attempt, error.clone()));
            true
        })
        .run(
            |attempt| ready(Err::<(), _>(format!("fail {attempt}"))),
            |_| ready(()),
        )
        .await;
    assert!(matches!(
        result,
        Err(RetryError::Exhausted { attempts: 4, .. })
    ));
    let expected: Vec<(u32, String)> = (0..3).map(|n| (n, format!("fail {n}"))).collect();
    assert_eq!(*seen.lock().unwrap(), expected);
}

#[tokio::test]
async fn should_retry_can_stop_part_way() {
    let calls = Cell::new(0_u32);
    let result = Retry::new(policy(5))
        .with_should_retry(|_: &&str, attempt| attempt < 1)
        .run(
            |_| {
                calls.set(calls.get() + 1);
                ready(Err::<(), _>("fail"))
            },
            |_| ready(()),
        )
        .await;
    assert_eq!(result.unwrap_err().attempts(), 2);
    assert_eq!(calls.get(), 2);
}

#[tokio::test]
async fn sleeps_follow_the_exponential_schedule() {
    let slept = RefCell::new(Vec::new());
    let _ = retry(
        &policy(3),
        |_| ready(Err::<(), _>("fail")),
        |delay| {
            slept.borrow_mut().push(delay);
            ready(())
        },
    )
    .await;
    assert_eq!(*slept.borrow(), [ms(100), ms(200), ms(400)]);
    let expected: Vec<_> = policy(3).backoff.delays_with(|| 0.5).take(3).collect();
    assert_eq!(*slept.borrow(), expected);
}

#[tokio::test]
async fn sleeps_follow_the_linear_schedule_and_ignore_the_multiplier() {
    let backoff = policy(3)
        .backoff
        .with_strategy(BackoffStrategy::Linear)
        .with_initial_delay(ms(50))
        .with_multiplier(10.0);
    let slept = RefCell::new(Vec::new());
    let _ = retry(
        &policy(3).with_backoff(backoff),
        |_| ready(Err::<(), _>("fail")),
        |delay| {
            slept.borrow_mut().push(delay);
            ready(())
        },
    )
    .await;
    assert_eq!(*slept.borrow(), [ms(50), ms(100), ms(150)]);
}

#[tokio::test]
async fn sleeps_are_capped_at_the_maximum_delay() {
    let backoff = policy(4)
        .backoff
        .with_initial_delay(ms(10_000))
        .with_multiplier(10.0)
        .with_max_delay(ms(300));
    let slept = RefCell::new(Vec::new());
    let _ = retry(
        &policy(4).with_backoff(backoff),
        |_| ready(Err::<(), _>("fail")),
        |delay| {
            slept.borrow_mut().push(delay);
            ready(())
        },
    )
    .await;
    assert_eq!(*slept.borrow(), [ms(300); 4]);
}

#[tokio::test]
async fn injected_randomness_drives_the_jitter() {
    let jittered = policy(1).with_backoff(policy(1).backoff.with_jitter(0.2));
    for (random, expected) in [(1.0, ms(120)), (0.0, ms(80)), (0.5, ms(100))] {
        let slept = RefCell::new(Vec::new());
        let _ = Retry::new(jittered)
            .with_random(move || random)
            .run(
                |_| ready(Err::<(), _>("fail")),
                |delay| {
                    slept.borrow_mut().push(delay);
                    ready(())
                },
            )
            .await;
        assert_eq!(*slept.borrow(), [expected]);
    }
}

#[tokio::test]
async fn randomness_is_not_consulted_without_jitter() {
    let draws = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&draws);
    let _ = Retry::new(policy(3))
        .with_random(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            0.5
        })
        .run(|_| ready(Err::<(), &str>("fail")), |_| ready(()))
        .await;
    assert_eq!(draws.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn default_randomness_keeps_the_delay_within_the_jitter_bounds() {
    let jittered = policy(1).with_backoff(policy(1).backoff.with_jitter(0.2));
    for _ in 0..50 {
        let slept = RefCell::new(Vec::new());
        let _ = retry(
            &jittered,
            |_| ready(Err::<(), _>("fail")),
            |delay| {
                slept.borrow_mut().push(delay);
                ready(())
            },
        )
        .await;
        let slept = slept.borrow();
        assert_eq!(slept.len(), 1);
        assert!((ms(80)..=ms(120)).contains(&slept[0]), "{:?}", slept[0]);
    }
}

#[test]
fn policy_defaults_and_validation() {
    let default = RetryPolicy::default();
    assert_eq!(default.max_retries, 3);
    assert_eq!(default.backoff, Backoff::default());
    assert!(default.validate().is_ok());
    let invalid = default.with_backoff(Backoff::default().with_jitter(5.0));
    assert!(matches!(
        invalid.validate(),
        Err(ResilienceError::InvalidConfig { .. })
    ));
}

#[test]
fn retry_error_accessors_and_messages() {
    let exhausted = RetryError::Exhausted {
        attempts: 3,
        last_error: "boom",
    };
    assert_eq!(exhausted.attempts(), 3);
    assert_eq!(*exhausted.last_error(), "boom");
    assert_eq!(exhausted.to_string(), "gave up after 3 attempts: boom");
    let stopped = RetryError::Stopped {
        attempts: 1,
        last_error: "fatal",
    };
    assert_eq!(stopped.to_string(), "stopped after 1 attempts: fatal");
    assert_eq!(stopped.into_last_error(), "fatal");
}

#[test]
fn retry_error_exposes_the_last_error_as_its_source() {
    use std::error::Error as _;

    let inner = std::io::Error::other("disk");
    let exhausted = RetryError::Exhausted {
        attempts: 2,
        last_error: inner,
    };
    assert_eq!(
        exhausted.source().map(ToString::to_string),
        Some("disk".to_owned())
    );
    let stopped = RetryError::Stopped {
        attempts: 1,
        last_error: std::io::Error::other("fatal"),
    };
    assert_eq!(
        stopped.source().map(ToString::to_string),
        Some("fatal".to_owned())
    );
}

#[tokio::test]
async fn the_run_future_is_send() {
    fn assert_send<T: Send>(_: &T) {}

    let run = Retry::<String>::new(policy(1)).run(
        |_| async { Err::<(), String>("boom".to_owned()) },
        |_| async {},
    );
    assert_send(&run);
    assert!(run.await.is_err());
}

#[tokio::test(start_paused = true)]
async fn waits_on_the_runtime_clock_when_given_tokio_sleep() {
    let start = tokio::time::Instant::now();
    let result = retry(
        &policy(3),
        |attempt| {
            ready(if attempt < 2 {
                Err("flaky")
            } else {
                Ok(attempt)
            })
        },
        tokio::time::sleep,
    )
    .await;
    assert_eq!(result, Ok(2));
    assert_eq!(start.elapsed(), ms(300));
}

#[tokio::test(start_paused = true)]
async fn composes_with_a_circuit_breaker() {
    let breaker = CircuitBreaker::new(
        CircuitBreakerConfig::default().with_failure_threshold(2),
        Arc::new(ManualClock::new(0)),
    )
    .unwrap();
    let calls = Cell::new(0_u32);
    let result = Retry::new(policy(5))
        .with_should_retry(|error: &CircuitError<&str>, _| !matches!(error, CircuitError::Open))
        .run(
            |_| {
                breaker.call_async(|| {
                    calls.set(calls.get() + 1);
                    ready(Err::<(), _>("down"))
                })
            },
            tokio::time::sleep,
        )
        .await;
    // Two real failures open the circuit; the third attempt is rejected and not retried.
    assert_eq!(
        result,
        Err(RetryError::Stopped {
            attempts: 3,
            last_error: CircuitError::Open,
        })
    );
    assert_eq!(calls.get(), 2);
    assert_eq!(breaker.state(), CircuitState::Open);
}

#[test]
fn retry_is_send_exactly_when_its_closures_are() {
    fn assert_send_sync<T: Send + Sync>(_: &T) {}
    let plain = Retry::<String>::new(policy(1));
    assert_send_sync(&plain);
    let hooked = Retry::<String>::new(policy(1))
        .with_should_retry(|_: &String, _| true)
        .with_random(|| 0.5);
    assert_send_sync(&hooked);

    // A non-`Send` hook and source are accepted: the bounds are not forced.
    let seen = std::rc::Rc::new(std::cell::Cell::new(0_u32));
    let hook_seen = std::rc::Rc::clone(&seen);
    let local = Retry::new(policy(2))
        .with_should_retry(move |_: &&str, attempt| {
            hook_seen.set(hook_seen.get() + 1);
            attempt < 1
        })
        .with_random({
            let calls = std::rc::Rc::new(std::cell::Cell::new(0_u32));
            move || {
                calls.set(calls.get() + 1);
                0.0
            }
        });
    let result = futures_util::FutureExt::now_or_never(local.run(
        |_| std::future::ready(Err::<(), _>("nope")),
        |_| std::future::ready(()),
    ))
    .expect("every future is ready");
    assert_eq!(
        result,
        Err(RetryError::Stopped {
            attempts: 2,
            last_error: "nope"
        })
    );
    assert_eq!(seen.get(), 2);
}

#[test]
fn invalid_config_names_the_setting_without_the_value() {
    let error = Backoff::default().with_jitter(7.25).validate().unwrap_err();
    assert_eq!(
        error,
        ResilienceError::InvalidConfig {
            setting: "backoff jitter",
            requirement: "must be between 0 and 1",
        }
    );
    assert!(!error.to_string().contains("7.25"));
}
