# pawells-common: clock module Specification

Public-API specification and invariants for `pawells_common::clock`. See `README.md` for usage.

## Purpose

Injected time for code that must be testable and must build for `wasm32-unknown-unknown`. The module has no dependencies and performs no I/O except `SystemClock` reading the operating-system clock.

## Public API

```rust
pub trait Clock {
    fn now_unix_nanos(&self) -> i64;
    fn monotonic_nanos(&self) -> u64;
    fn now_millis(&self) -> i64 { self.now_unix_nanos() / 1_000_000 }
}
pub struct ManualClock { /* one Mutex over both timelines */ }   // Debug, Default
impl ManualClock { pub fn new(unix_nanos: i64) -> Self; pub fn advance(&self, by: Duration); pub fn set_unix_nanos(&self, unix_nanos: i64); pub fn snapshot(&self) -> (i64, u64); }
#[cfg(not(target_arch = "wasm32"))] pub struct SystemClock;   // Debug, Clone, Copy, Default
pub fn format_iso8601_millis(unix_millis: i64) -> String;    // in src/clock/iso.rs
```

- `format_iso8601_millis` formats Unix milliseconds as ISO-8601 UTC with millisecond precision: `YYYY-MM-DDTHH:mm:ss.sssZ` for years 0 to 9999, otherwise a sign and at least six digits (`+010000-01-01T00:00:00.000Z`, `-000001-12-31T23:59:59.999Z`). Pre-epoch values use floor division (`-1` is `1969-12-31T23:59:59.999Z`), the calendar is proleptic Gregorian and every `i64` is accepted without panic. It is pure and dependency-free.

- `Clock` is object safe and has no `Send + Sync` supertraits, matching `Entropy`. `Clock` is implemented for `&C`, `Box<C>` and `Arc<C>` where `C: Clock + ?Sized`.
- `pub trait SharedClock: Clock + Send + Sync {}` with `impl<T: Clock + Send + Sync + ?Sized> SharedClock for T {}` is the thread-safe form for native boundaries (`Arc<dyn SharedClock>`). It is declared on every target, wasm32 included, and adds no dependency. `SystemClock`, `ManualClock`, `Arc<ManualClock>` and `Box<dyn SharedClock>` satisfy it; a clock that is not `Send + Sync` does not, and passing it where `SharedClock` is required is a compile error. `Arc<dyn SharedClock>` coerces to `Arc<dyn Clock>` and `Arc<dyn Clock + Send + Sync>` (trait upcasting). There is no `ArcClock` alias.
- `now_unix_nanos` is wall time since the Unix epoch and may move in either direction. An `i64` of nanoseconds is good to the year 2262.
- `monotonic_nanos` never decreases between calls on one clock. Its origin is arbitrary; only differences are meaningful.
- `now_millis` truncates toward zero.
- Persisted instants are Unix epoch milliseconds (`i64`) and API durations are `std::time::Duration`; the module defines no millisecond or duration newtypes.
- `ManualClock::advance` adds the duration to both timelines with saturation at `i64::MAX` and `u64::MAX`; a `Duration` is never negative so time never runs backwards. `set_unix_nanos` changes only the wall clock. Both timelines sit behind one lock, so `advance` is atomic: no reader sees one timeline advanced without the other, and `snapshot()` returns `(now_unix_nanos, monotonic_nanos)` read together. A poisoned lock is recovered. `ManualClock` is `Send + Sync`.
- `SystemClock` wall time saturates at the `i64` bounds. Its monotonic timeline counts from the first use of any `SystemClock` in the process. It is not compiled on wasm32; a browser clock is a `Clock` implementation owned by the browser host.

## Out of scope

`CircuitBreaker::with_clock` lives in the `resilience` module (features `resilience` and `clock`); see `docs/resilience/SPEC.md`.
