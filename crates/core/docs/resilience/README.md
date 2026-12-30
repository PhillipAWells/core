# pawells-core: resilience module

## Description

`pawells_core::resilience` helps a caller survive flaky dependencies: a backoff schedule for retries, a retry runner for async operations, and a circuit breaker that stops calling a dependency that keeps failing. See [`SPEC.md`](./SPEC.md) for the contract.

The module depends on **no async runtime**. It is built on `std::future::Future` and `std::time`; the retry runner takes the sleep function as an argument (pass `tokio::time::sleep`), and the breaker reads the time from an injected `Clock` (so `resilience` enables the `clock` feature), which also lets tests run without a real clock and the module build for `wasm32-unknown-unknown`. Per-attempt timeouts and overall deadlines are left to the caller's runtime (wrap the operation in its timeout), and a fallback value is the caller's handling of the returned `Err`.

## Usage

Add the crate from the `pawells` registry:

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["resilience"] }
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage). `4.0.0-dev.2` is the next dev build and is not published yet.

Backoff delays are pure given an injected random source:

```rust
use pawells_core::resilience::{Backoff, BackoffStrategy};
use std::time::Duration;

let backoff = Backoff::default()
    .with_strategy(BackoffStrategy::Exponential)
    .with_initial_delay(Duration::from_millis(100))
    .with_max_delay(Duration::from_secs(1))
    .with_jitter(0.0);

let delays: Vec<_> = backoff.delays().take(5).collect();
assert_eq!(delays, [100, 200, 400, 800, 1000].map(Duration::from_millis));

// With jitter, pass your own uniform [0, 1) source for reproducible results. Non-finite
// values count as 0.5 (no offset) and other values are clamped into [0, 1].
let jittered = backoff.with_jitter(0.5);
assert_eq!(jittered.delay(0, || 1.0), Duration::from_millis(150));
```

Retrying an async operation, sleeping on the runtime's clock:

```rust
use pawells_core::resilience::{Retry, RetryError, RetryPolicy};

async fn fetch(url: &str) -> Result<String, RetryError<std::io::Error>> {
    let policy = RetryPolicy::default().with_max_retries(5);
    Retry::new(policy)
        // Optional: stop at once on errors that retrying cannot fix.
        .with_should_retry(|error: &std::io::Error, _attempt| {
            error.kind() != std::io::ErrorKind::PermissionDenied
        })
        .run(|_attempt| download(url), tokio::time::sleep)
        .await
}
# async fn download(_: &str) -> Result<String, std::io::Error> { Ok(String::new()) }
```

A circuit breaker on its own, and composed with retry. The retry runner does not know about the breaker; guard each attempt and let the hook stop retrying once the circuit is open:

```rust
use pawells_core::clock::Clock;
use pawells_core::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitError, Retry, RetryPolicy};
use std::{sync::Arc, time::Duration};

async fn fetch_guarded(
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<bool, pawells_core::resilience::ResilienceError> {
    let breaker = Arc::new(CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(3)
            .with_reset_timeout(Duration::from_secs(10)),
        clock,
    )?);

    let result = Retry::new(RetryPolicy::default())
        .with_should_retry(|error: &CircuitError<std::io::Error>, _| {
            !matches!(error, CircuitError::Open)
        })
        .run(
            |_attempt| breaker.call_async(|| download("https://example.com")),
            tokio::time::sleep,
        )
        .await;
    Ok(result.is_ok())
}
# async fn download(_: &str) -> Result<String, std::io::Error> { Ok(String::new()) }
```

`call` and `call_async` attribute each outcome to the circuit period the call was admitted in: an outcome from a call admitted before the last state transition is ignored. A panic inside the operation counts as a failure and then continues to unwind; dropping a `call_async` future between polls records nothing. By default one half-open probe runs at a time; `CircuitBreakerConfig::with_max_half_open_probes(Some(n))` changes the cap and `None` removes it; a call over the cap gets `CircuitError::Open`. `record_success` and `record_failure` called directly apply to whatever state the circuit is in when they arrive.

The breaker takes its time from the `Clock` passed to `CircuitBreaker::new`. For real time on a native target pass `Arc::new(SystemClock)` from `pawells-core-native`; on `wasm32` implement `Clock` over the host's monotonic timer. A `ManualClock` makes breaker tests deterministic:

```rust
use pawells_core::clock::ManualClock;
use pawells_core::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitState};
use std::sync::Arc;
use std::time::Duration;

let clock = Arc::new(ManualClock::new(0));
let breaker = CircuitBreaker::new(
    CircuitBreakerConfig::default().with_failure_threshold(1),
    clock.clone(),
)?;
breaker.record_failure();
assert_eq!(breaker.state(), CircuitState::Open);
clock.advance(Duration::from_secs(30));
assert_eq!(breaker.state(), CircuitState::HalfOpen);
# Ok::<(), pawells_core::resilience::ResilienceError>(())
```

Every time-dependent method also has an `*_at_nanos(u64)` form that takes a point on the same timeline. Use one time source per breaker.

## API

| Item | Description |
|---|---|
| `Backoff` | `strategy`, `initial_delay`, `max_delay` (bounds every delay, jitter included), `multiplier`, `jitter`; `with_*` builders, `validate()` (exponential multiplier finite and at least 1, jitter in `0..=1`, `initial_delay <= max_delay`). |
| `Backoff::delay(attempt, random) -> Duration` | The delay after a failed attempt; pure given `random`. |
| `Backoff::delays()`, `Backoff::delays_with(random)` | Endless iterator (`Delays`) over the schedule. |
| `BackoffStrategy` | `Exponential` or `Linear`. |
| `default_random() -> f64` | Non-cryptographic per-thread `[0, 1)` source for jitter. Constant-seeded on `wasm32`: inject a source with `Retry::with_random` there. |
| `RetryPolicy` | `max_retries` (3) and a `Backoff`; `with_*` builders, `validate()`. |
| `Retry<E, S, R>` | `new(policy)`, `with_should_retry(hook)`, `with_random(source)`, `run(op, sleep)`. The hook and source are type parameters, so `Retry` is `Send` only when they are. |
| `retry(&policy, op, sleep)` | `Retry::new(*policy).run(op, sleep)`. |
| `Timer`, `SleepFuture` | The runtime-free sleep port: `sleep(Duration)` returns a boxed future that is not `Send`; dropping it cancels the sleep. `Retry::run` still takes a sleep function. The deterministic `pawells_core::testing::ManualTimer` (features `testing`, `resilience`, `clock`) completes sleeps when a `ManualClock` advances. |
| `CircuitBreaker` | `new(config, clock)`, the plain forms `state`, `allows_request`, `record_success`, `record_failure`, the `*_at_nanos(u64)` form of each, `call`, `call_async`, `reset`, `config`. |
| `CircuitBreakerConfig` | `failure_threshold` (5), `reset_timeout` (30 s), `success_threshold` (1), `max_half_open_probes` (`Some(1)`; `None` is unlimited); `with_*` builders, `validate()`. |
| `CircuitState` | `Closed`, `Open`, `HalfOpen`. |
| `RetryError<E>` | `Exhausted { attempts, last_error }`, `Stopped { attempts, last_error }`; `last_error` is also the `source()`. |
| `CircuitError<E>` | `Open`, `Inner(E)` (transparent: the inner error's message and source). |
| `ResilienceError` | `InvalidConfig { setting, requirement }` (both `&'static str`). |

## Development

```bash
cargo test -p pawells-core --features resilience   # also compiles and runs this README's Rust blocks as doctests
cargo clippy -p pawells-core --features resilience --all-targets
cargo check --target wasm32-unknown-unknown -p pawells-core --no-default-features --features resilience
```

## License

MIT; see [LICENSE](../../LICENSE).
