# pawells-common: resilience module Specification

Public-API specification and invariants for `pawells_common::resilience`. See `README.md` for usage examples.

## Purpose

Retry backoff, a retry runner and a circuit breaker for fallible operations. The module uses no async runtime: it is built on `std::future::Future` and `std::time::Duration`, with `std::time::Instant` only in the native-only `*_at(Instant)` wrappers, and the caller supplies the sleep function. It performs no I/O and spawns nothing.

## Public API

Every item is available at `pawells_common::resilience`.

```text
#[non_exhaustive] pub struct Backoff { pub strategy: BackoffStrategy, pub initial_delay: Duration, pub max_delay: Duration, pub multiplier: f64, pub jitter: f64 }
#[non_exhaustive] pub enum BackoffStrategy { Exponential, Linear }
impl Backoff {
    pub fn with_strategy / with_initial_delay / with_max_delay / with_multiplier / with_jitter(self, _) -> Self;
    pub fn validate(&self) -> Result<(), ResilienceError>;
    pub fn delay(&self, attempt: u32, random: impl FnOnce() -> f64) -> Duration;
    pub fn delays(&self) -> Delays<fn() -> f64>;
    pub fn delays_with<R: FnMut() -> f64>(&self, random: R) -> Delays<R>;
}
pub struct Delays<R>;                      // Iterator<Item = Duration>, endless
pub fn default_random() -> f64;

#[non_exhaustive] pub struct RetryPolicy { pub max_retries: u32, pub backoff: Backoff }
pub struct Retry<E, S = fn(&E, u32) -> bool, R = fn() -> f64>;   // Send/Sync exactly when S and R are
impl<E> Retry<E> { pub fn new(policy: RetryPolicy) -> Self; }
impl<E, S: Fn(&E, u32) -> bool, R: FnMut() -> f64> Retry<E, S, R> {
    pub fn with_should_retry<S2: Fn(&E, u32) -> bool>(self, hook: S2) -> Retry<E, S2, R>;
    pub fn with_random<R2: FnMut() -> f64>(self, random: R2) -> Retry<E, S, R2>;
    pub async fn run<T, Op, OpFut, Sleep, SleepFut>(self, op: Op, sleep: Sleep) -> Result<T, RetryError<E>>;
}
pub async fn retry<T, E, Op, OpFut, Sleep, SleepFut>(policy: &RetryPolicy, op: Op, sleep: Sleep) -> Result<T, RetryError<E>>;
// Op: FnMut(u32) -> OpFut, OpFut: Future<Output = Result<T, E>>
// Sleep: FnMut(Duration) -> SleepFut, SleepFut: Future<Output = ()>

pub type SleepFuture = Pin<Box<dyn Future<Output = ()>>>;   // not Send
pub trait Timer { fn sleep(&self, duration: Duration) -> SleepFuture; }   // object safe; also for &T, Box<T>, Arc<T>

pub struct CircuitBreaker;                 // Send + Sync
#[non_exhaustive] pub struct CircuitBreakerConfig { pub failure_threshold: u32, pub reset_timeout: Duration, pub success_threshold: u32, pub max_half_open_probes: Option<u32> }
#[non_exhaustive] pub enum CircuitState { Closed, Open, HalfOpen }
impl CircuitBreaker {
    pub fn new(config: CircuitBreakerConfig) -> Result<Self, ResilienceError>;  // always Err on wasm32
    pub fn with_external_time(config: CircuitBreakerConfig) -> Result<Self, ResilienceError>;  // every target
    pub fn config(&self) -> &CircuitBreakerConfig;
    #[cfg(feature = "clock")]
    pub fn with_clock(config: CircuitBreakerConfig, clock: Arc<dyn Clock + Send + Sync>) -> Result<Self, ResilienceError>;
    // Core path: `now` is a point on a monotonic u64-nanosecond timeline. No feature, every target.
    pub fn state_at_nanos(&self, now: u64) -> CircuitState;
    pub fn allows_request_at_nanos(&self, now: u64) -> bool;
    pub fn record_success_at_nanos(&self, now: u64);
    pub fn record_failure_at_nanos(&self, now: u64);
    // Plain forms: read the time themselves (see "Time" below).
    pub fn state(&self) -> CircuitState;
    pub fn allows_request(&self) -> bool;
    pub fn record_success(&self);
    pub fn record_failure(&self);
    // Wrappers over the nanos forms; `#[cfg(not(target_arch = "wasm32"))]`.
    pub fn state_at(&self, now: Instant) -> CircuitState;
    pub fn allows_request_at(&self, now: Instant) -> bool;
    pub fn record_success_at(&self, now: Instant);
    pub fn record_failure_at(&self, now: Instant);
    pub fn reset(&self);
    pub fn call<T, E>(&self, op: impl FnOnce() -> Result<T, E>) -> Result<T, CircuitError<E>>;
    pub async fn call_async<T, E, F, Fut>(&self, op: F) -> Result<T, CircuitError<E>>;   // F: FnOnce() -> Fut
}

#[non_exhaustive] pub enum ResilienceError { InvalidConfig { setting: &'static str, requirement: &'static str } }   // Copy
#[non_exhaustive] pub enum RetryError<E> { Exhausted { attempts: u32, last_error: E }, Stopped { attempts: u32, last_error: E } }
#[non_exhaustive] pub enum CircuitError<E> { Open, Inner(E) }
```

- Every public struct with public fields and every public enum is `#[non_exhaustive]`: outside the module, build the config structs from `Default` plus the `with_*` builders (each field has one; `CircuitBreakerConfig::with_max_half_open_probes` takes an `Option<u32>`) and match the enums with a wildcard arm.
- `Backoff`, `RetryPolicy`, `CircuitBreakerConfig` implement `Default` and `Debug`, `Clone`, `Copy`, `PartialEq` (`Eq` on the config); `CircuitBreaker` implements `Default` (closed, default config; not on `wasm32`) and `Debug`. The error enums derive `Debug`, `Clone`, `PartialEq`, `Eq`.
- Defaults: `Backoff` is exponential, 1 s initial delay, 30 s cap, multiplier 2, jitter 0.2. `RetryPolicy` is 3 retries. `CircuitBreakerConfig` is 5 failures, 30 s reset timeout, 1 success, 1 half-open probe at a time.
- `RetryError` also has `attempts()`, `last_error()` and `into_last_error()`.

## Backoff

For a zero-based `attempt` that just failed, with `initial` and `max` taken in whole milliseconds (sub-millisecond parts of the configured durations are dropped):

1. `base = initial * multiplier^attempt` (exponential) or `initial * (attempt + 1)` (linear; `multiplier` is ignored). If `initial` is zero, `base` is zero.
2. `capped = min(base, max)`. An overflowing or non-numeric `base` yields `max`: growth saturates at the cap.
3. If `jitter > 0`, `random()` is called once, sanitised, and `capped * jitter * (r * 2 - 1)` is added, where `r` is the sanitised value. If `jitter <= 0` (or NaN), `random` is not called.
4. The result is `floor(capped + jitter_term)`, never below zero and never above `max_delay`, as whole milliseconds.

The injected `random()` value is sanitised before use: a non-finite value (NaN, infinities) is read as `0.5`, the neutral midpoint with no jitter offset; any finite value is clamped into `[0.0, 1.0]`. The same applies to `delays_with` and `Retry::with_random`.

`delay` is pure and deterministic for a given `random`, which should be uniform in `[0, 1)`. Jitter is applied to the capped delay and the sum is clamped to `max_delay`, so at the cap upward jitter is cut off and delays spread only downwards. `delay` does not validate; out-of-range settings only produce arithmetic results (a jitter above 1 can yield zero, never a negative duration).

`validate` returns `InvalidConfig` when: the strategy is `Exponential` and `multiplier` is not finite or is below `1.0`; `jitter` is not finite or outside `0.0..=1.0`; `initial_delay > max_delay`. For `Linear` the multiplier is ignored and not checked.

`delays()` and `delays_with(random)` return an endless iterator yielding `delay(0)`, `delay(1)`, ... (the attempt counter saturates at `u32::MAX`), drawing randomness as `delay` does.

`default_random()` returns a value in `[0, 1)` from a per-thread xorshift64 generator seeded from `std::hash::RandomState`. It is not cryptographically secure and is only meant for jitter. On `wasm32-unknown-unknown` `RandomState` has no entropy source, so the sequence is the same in every instance: callers there inject a random source with `Retry::with_random` or `Backoff::delays_with`.

## Circuit breaker

State transitions, evaluated under one lock. "Refresh" first moves an `Open` circuit to `HalfOpen` (clearing the success count) when `now - opened_at >= reset_timeout` (`now` before `opened_at` counts as no time elapsed).

| State (after refresh) | `allows_request` | `record_success` | `record_failure` |
|---|---|---|---|
| `Closed` | yes | failure count reset to 0 | count + 1; at `failure_threshold` the circuit opens |
| `Open` | no | no effect | ignored |
| `HalfOpen` | yes, unless `max_half_open_probes` is set and that many `call`/`call_async` probes are in flight | count + 1; at `success_threshold` the circuit closes and all counters clear | the circuit opens |

- Opening records `opened_at = now` and clears both counters. Closing and `reset()` clear both counters and `opened_at`.
- `state`, `allows_request` and every `record_*` refresh first, so reading the state can perform the open-to-half-open transition.
- Time: the state machine runs on a monotonic `u64` nanosecond timeline. `opened_at` is nanoseconds and elapsed time is `now.saturating_sub(opened_at)`, so a value before the opening counts as no time elapsed and nothing panics; the reset timeout is `Duration::as_nanos` saturated at `u64::MAX`. The `*_at_nanos(now)` forms are the single code path and need no feature.
- The plain forms read the time: a breaker built with `with_clock` reads `Clock::monotonic_nanos`; any other breaker reads `Instant::now()` on native targets; on `wasm32` `new` fails and `Default` is absent, and a `with_external_time` breaker has no time source, so its plain forms count the reset timeout as elapsed: an open circuit is half-open at the next plain read (so it never stays open for good), and after a trip only `max_half_open_probes` throttles `call`/`call_async`. A circuit opened that way records no `opened_at`; a later `*_at_nanos` refresh then also counts the timeout as elapsed. `call` and `call_async` use the plain-form time for admission and for recording the outcome.
- The `*_at(Instant)` forms exist only off `wasm32` and delegate to the nanos forms: the first `Instant` a breaker sees is nanosecond zero of its `Instant` timeline, later instants are offsets from it and earlier ones count as zero. A breaker uses one time source; the `Instant`, `*_at_nanos` and clock timelines are not interchangeable.
- `with_clock` validates the configuration like `new` and shares the clock as `Arc<dyn Clock + Send + Sync>` so the breaker stays `Send + Sync` (`Clock` itself has no such supertraits; `ManualClock` qualifies). It is available with features `resilience` and `clock`; without `clock`, `resilience` does not depend on the `clock` module.
- `CircuitBreakerConfig::validate` returns `InvalidConfig` if `failure_threshold` or `success_threshold` is zero, or `max_half_open_probes` is `Some(0)`. `CircuitBreaker::new` and `CircuitBreaker::with_external_time` validate. `new` reads `Instant::now` for the plain forms and on `wasm32` always returns `InvalidConfig { setting: "circuit breaker time source", .. }` (no time source); `with_external_time(config)` builds on every target for callers that pass time through the `*_at_nanos` forms, and `with_clock` is the way to a real reset timeout on `wasm32`. A zero `reset_timeout` is allowed (the circuit is half-open immediately).
- The state carries an epoch that increments on every state transition: closed to open, open to half-open (the lazy refresh, once), half-open to closed, half-open to open, and `reset()` (which bumps it even from closed).
- `max_half_open_probes` (default `Some(1)`: one probe at a time, so a recovering dependency is not hit by a herd; `None` is unlimited) caps the `call`/`call_async` operations admitted in one half-open period that have not finished yet. A call takes a slot at admission and releases it when it finishes, panics or (for `call_async`) is dropped; every state transition clears the count. Direct `record_*` calls and `state` neither take nor release slots.
- `call` and `call_async` return `CircuitError::Open` without running the operation when `allows_request` is false; otherwise they run it and record success or failure, returning `CircuitError::Inner(error)` for an error. Admission and the epoch are read in one lock acquisition, and the outcome is recorded against that epoch: an outcome from a call admitted before the last state transition is ignored (for example, a late success from a call admitted while closed does not close a half-open circuit). Within one epoch outcomes apply as in the table above.
- The public `record_success[_at]` and `record_failure[_at]` are attributed by arrival time: they apply to whatever state the circuit is in when they arrive. Callers that bypass `call` manage admission themselves.
- A panic inside the operation (or while polling its future) counts as a failure, recorded against the admitted epoch, and then continues to unwind. Completion is tracked explicitly (a flag set only while user code runs), not through `std::thread::panicking`: dropping a `call_async` future between polls records nothing, even when the drop happens during an unrelated unwind.
- `call_async` holds no lock while the future runs.
- The internal mutex recovers from poisoning, so a panic in one thread never disables the breaker for others.

## Retry

`Retry::run(op, sleep)` and `retry(&policy, op, sleep)`:

1. `op(attempt)` is awaited, with `attempt` starting at 0.
2. `Ok(value)` is returned immediately.
3. On `Err(error)`: if `attempt >= max_retries`, return `RetryError::Exhausted { attempts: attempt + 1, last_error: error }`. The operation therefore runs at most `max_retries + 1` times.
4. Otherwise, if a `should_retry` hook is set, call it with `(&error, attempt)`; `false` returns `RetryError::Stopped { attempts: attempt + 1, last_error: error }` with no sleep. The hook is not called after the final attempt. Without a hook every error is retried.
5. Otherwise `sleep(backoff.delay(attempt, random))` is awaited and the loop continues with `attempt + 1`. No sleep follows the final attempt.

- `random` defaults to `default_random` and can be replaced with `with_random`. It is not called when the backoff has no jitter.
- The hook and the random source are type parameters, not boxed trait objects: neither needs `Send`, `Sync` or `'static`, and `Retry` is `Send`/`Sync` exactly when they are.
- The run future holds no error value across an await point. It is `Send` when the caller's closures and futures are `Send`.
- Per-attempt timeouts and overall deadlines are not part of the module; wrap the operation or the run in the runtime's timeout. A fallback value is the caller's `Err` handling.
- `RetryPolicy::validate` delegates to `Backoff::validate`; `run` does not validate.

## Timer

`Timer::sleep(&self, duration) -> SleepFuture` is the runtime-free sleep port for code that waits without naming a runtime.

- The future is `Pin<Box<dyn Future<Output = ()>>>` and is deliberately not `Send`: the messaging futures are not `Send` and a browser timer cannot be. A native crate that needs `Send` wraps its own runtime sleep.
- The trait is object safe, has no `Send + Sync` supertraits and is implemented for `&T`, `Box<T>` and `Arc<T>` of a `Timer`. It needs no feature besides `resilience` and builds for `wasm32-unknown-unknown`.
- Dropping the future cancels the sleep. `Retry::run` is unchanged and takes a sleep function, not a `Timer`.
- `pawells_common::testing::ManualTimer` (features `testing`, `resilience` and `clock`) implements it on a shared `ManualClock`: the deadline is the clock's monotonic time at the `sleep` call plus the duration (saturating), and a sleep completes when a poll sees the clock at or past the deadline. `ManualTimer::advance(by)` advances the clock and wakes the due sleepers in `(deadline, creation order)` order; `wake_due()` does the same after the clock was advanced elsewhere; `pending()` counts sleeps neither completed nor dropped. A dropped sleep is deregistered and never woken.

## Errors

| Error | Message |
|---|---|
| `ResilienceError::InvalidConfig` | ``invalid configuration: <setting> <requirement>`` (fixed text, never the rejected value) |
| `RetryError::Exhausted` | ``gave up after <n> attempts: <last error>`` |
| `RetryError::Stopped` | ``stopped after <n> attempts: <last error>`` |
| `CircuitError::Open` | ``circuit breaker is open`` |
| `CircuitError::Inner` | the inner error's message |

`Display` of `RetryError<E>` and `CircuitError<E>` requires `E: Display`; their `std::error::Error` impl requires `E: Error + 'static`. `RetryError::source()` returns `last_error` (which is also in the message). `CircuitError::Inner` is transparent: its `source()` is the inner error's own `source()`, and `Open` has none. None of the errors carry code strings.

## Invariants

- No async runtime, no I/O, no spawned tasks; time enters only through the caller's sleep function, a `Timer`, the `*_at_nanos` arguments, the `Clock` given to `with_clock` and, natively, `Instant`.
- Library code does not panic and uses no `unsafe`.
- No lock is held across an `await` or while user code runs.

## Design notes

- Durations are read as whole milliseconds because `as_millis() as f64` is exact, whereas multiplying `as_secs_f64()` by 1000 can floor to the wrong millisecond.
- A breaker with no time source treats the reset timeout as elapsed, so an externally timed circuit is never stuck open.
