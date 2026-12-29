# pawells-core: resilience module

## Description

`pawells_core::resilience` helps a caller survive flaky dependencies: a backoff schedule for retries, a retry runner for async operations, and a circuit breaker that stops calling a dependency that keeps failing. See [`SPEC.md`](./SPEC.md) for the contract.

The module depends on **no async runtime**. It is built on `std::future::Future` and `std::time`; the retry runner takes the sleep function as an argument (pass `tokio::time::sleep`), and every time-dependent breaker method has an `*_at_nanos(u64)` form (the core path, no feature needed, builds for `wasm32-unknown-unknown`) and a native-only `*_at(Instant)` wrapper over it, so tests need no real clock. Per-attempt timeouts and overall deadlines are left to the caller's runtime (wrap the operation in its timeout), and a fallback value is the caller's handling of the returned `Err`.

## Usage

Add it as a Git dependency, pinned to a release tag:

```toml
[dependencies]
pawells-core = { git = "https://github.com/PhillipAWells/core", tag = "v4.0.0-dev.2", features = ["resilience"] }
```

`v4.0.0-dev.2` is the next dev build and is not tagged yet.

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
use pawells_core::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitError, Retry, RetryPolicy};
use std::{sync::Arc, time::Duration};

async fn fetch_guarded() -> Result<bool, pawells_core::resilience::ResilienceError> {
    let breaker = Arc::new(CircuitBreaker::new(
        CircuitBreakerConfig::default()
            .with_failure_threshold(3)
            .with_reset_timeout(Duration::from_secs(10)),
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

Deterministic breaker tests pass the time explicitly as monotonic nanoseconds:

```rust
use pawells_core::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitState};

let breaker = CircuitBreaker::new(CircuitBreakerConfig::default().with_failure_threshold(1))?;
let start = 1_000_000_000_u64;
breaker.record_failure_at_nanos(start);
assert_eq!(breaker.state_at_nanos(start), CircuitState::Open);
assert_eq!(breaker.state_at_nanos(start + 30_000_000_000), CircuitState::HalfOpen);
# Ok::<(), pawells_core::resilience::ResilienceError>(())
```

The `*_at_nanos` forms need no feature and build on every target, including `wasm32-unknown-unknown`. The `*_at(Instant)` forms are native-only wrappers over them (the first `Instant` a breaker sees is nanosecond zero of its `Instant` timeline) and are not compiled on `wasm32`. With the `clock` feature, `CircuitBreaker::with_clock(config, Arc<dyn Clock + Send + Sync>)` makes the plain methods (`state`, `allows_request`, `record_*`, `call`, `call_async`) read `Clock::monotonic_nanos`, which is the way to use them on `wasm32`:

```rust
# #[cfg(feature = "clock")] {
use pawells_core::clock::ManualClock;
use pawells_core::resilience::{CircuitBreaker, CircuitBreakerConfig, CircuitState};
use std::sync::Arc;
use std::time::Duration;

let clock = Arc::new(ManualClock::new(0));
let breaker = CircuitBreaker::with_clock(
    CircuitBreakerConfig::default().with_failure_threshold(1),
    clock.clone(),
)?;
breaker.record_failure();
assert_eq!(breaker.state(), CircuitState::Open);
clock.advance(Duration::from_secs(30));
assert_eq!(breaker.state(), CircuitState::HalfOpen);
# }
# Ok::<(), pawells_core::resilience::ResilienceError>(())
```

Use one time source per breaker. On `wasm32` `CircuitBreaker::new` returns `ResilienceError::InvalidConfig` and `Default` does not exist, because there is no `Instant`. Build the breaker with `with_clock` (a real reset timeout) or with `with_external_time` and pass nanoseconds to the `*_at_nanos` forms. The plain methods of a `with_external_time` breaker have no time source on `wasm32`: they treat the reset timeout as already elapsed, so an open circuit is half-open at the next plain read and only the half-open probe limit throttles calls after a trip.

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
| `CircuitBreaker` | `new(config)`, `with_clock(config, clock)` (feature `clock`), the plain forms `state`, `allows_request`, `record_success`, `record_failure`, the `*_at_nanos(u64)` form of each, the native-only `*_at(Instant)` form of each, `call`, `call_async`, `reset`, `config`. |
| `CircuitBreakerConfig` | `failure_threshold` (5), `reset_timeout` (30 s), `success_threshold` (1), `max_half_open_probes` (`Some(1)`; `None` is unlimited); `with_*` builders, `validate()`. |
| `CircuitState` | `Closed`, `Open`, `HalfOpen`. |
| `RetryError<E>` | `Exhausted { attempts, last_error }`, `Stopped { attempts, last_error }`; `last_error` is also the `source()`. |
| `CircuitError<E>` | `Open`, `Inner(E)` (transparent: the inner error's message and source). |
| `ResilienceError` | `InvalidConfig { setting, requirement }` (both `&'static str`). |

## Development

```bash
cargo test -p pawells-core --features resilience   # also compiles and runs this README's Rust blocks as doctests
cargo clippy -p pawells-core --features resilience --all-targets
cargo test -p pawells-core --features resilience,clock   # also runs the with_clock tests and example
cargo check --target wasm32-unknown-unknown -p pawells-core --no-default-features --features resilience,clock
```

## License

MIT; see [LICENSE](../../LICENSE).
