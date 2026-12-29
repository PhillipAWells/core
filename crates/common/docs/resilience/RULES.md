# resilience: maintenance rules

Contract: `SPEC.md`. Files: `src/resilience/backoff.rs`, `breaker.rs`, `retry.rs`, `timer.rs`, `error.rs`; `mod.rs` only documents and re-exports. Locks come from `src/sync.rs`.

Tests: unit tests in `breaker.rs` (epoch API) and `tests/resilience_*.rs`.

## General

- Stay runtime-free: sleeping is a caller-supplied function. `tokio` is a dev-dependency only.
- Add no per-attempt timeouts, deadlines or fallbacks.
- Mark every public struct with public fields and every public enum `#[non_exhaustive]`. A new config field needs a `with_*` builder and a `Default` value.
- Put only `&'static str` text in `ResilienceError::InvalidConfig`, never a rejected value.
- Keep `RetryError::last_error` as `#[source]` and `CircuitError::Inner` as `#[error(transparent)]`.

## Circuit breaker

- The `*_at_nanos` forms are the single code path for time. Keep the `*_at(Instant)` forms as logic-free wrappers.
- Name `Instant` only in `cfg(not(target_arch = "wasm32"))` code. On wasm32 `new` returns `InvalidConfig` and `Default` does not exist.
- When no time is available, treat the reset timeout as elapsed.
- Use `saturating_sub` for elapsed time. Test with `ManualClock` or explicit nanoseconds, never sleeps.
- Reading the state performs the open-to-half-open transition; every `record_*` refreshes first. Ignore failures recorded while open.
- Bump `epoch` on every state transition. `call`/`call_async` ignore outcomes from an older epoch; the public `record_*` methods stay unconditional on epoch.
- A panic in the caller's operation records a failure. Any other drop (a cancelled future) records nothing and releases the probe slot. Do not use `std::thread::panicking()`.
- Never hold the lock across an `await` or while the caller's operation runs.

## Backoff, retry and timer

- `Backoff::delay` does not validate; `validate` is separate. Apply jitter after the cap, then clamp the result to `max_delay` again. Read durations as whole milliseconds.
- Call `random` only when `jitter > 0` and sanitise its value through `unit_interval`.
- `validate` requires a finite exponential `multiplier >= 1.0` and ignores it for `Linear`.
- `Retry::run` must not hold the error across the sleep `await`.
- `default_random` is for jitter only: not cryptographic, and constant-seeded on wasm32.
- Keep `SleepFuture` non-`Send` and `Timer` object safe with no `Send + Sync` supertraits.
