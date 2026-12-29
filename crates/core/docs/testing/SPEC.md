# pawells-core: testing module Specification

Public-API specification and invariants for `pawells_core::testing`. See `README.md` for usage.

## Purpose

One implementation of the helpers that tests would otherwise copy locally: a `block_on` and `poll_once`, a seeded generator, sentinel assertions and a contract report. The module has no dependencies, except that `ManualTimer` needs `clock` and `resilience`. It supplies a `block_on` to use instead of local copies.

## Public API

```rust
pub const MAX_POLLS: u64 = 10_000_000;
pub fn block_on<F: Future>(future: F) -> F::Output;
pub fn block_on_bounded<F: Future>(future: F, max_polls: u64) -> F::Output;
pub fn poll_interleaved<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output);
pub fn poll_interleaved_bounded<A: Future, B: Future>(a: A, b: B, max_rounds: u64) -> (A::Output, B::Output);

pub struct XorShift { .. }   // Debug, Clone
impl XorShift { pub fn new(seed: u64) -> Self; next_u64(&mut self) -> u64; next_u32; below(bound: u64) -> u64; next_f64; next_bool; fill_bytes(&mut [u8]); bytes(len) -> Vec<u8> }
pub mod property { pub fn check<F: FnMut(&mut XorShift) -> Result<(), String>>(seed: u64, cases: usize, property: F); }

pub fn assert_no_sentinel(haystack: &str, sentinel: &str);
pub fn debug_text<T: Debug + ?Sized>(value: &T) -> String;
pub fn assert_debug_no_sentinel<T: Debug + ?Sized>(value: &T, sentinel: &str);
pub fn error_text<E: Error + ?Sized>(error: &E) -> String;
pub fn assert_error_no_sentinel<E: Error + ?Sized>(error: &E, sentinel: &str);
pub fn assert_no_sentinels(haystack: &str, sentinels: &[&str]);
pub fn assert_error_no_sentinels<E: Error + ?Sized>(error: &E, sentinels: &[&str]);

pub fn poll_once<F: Future>(future: Pin<&mut F>) -> Poll<F::Output>;

// Only with features `clock` and `resilience`:
pub struct ManualTimer { .. }   // Debug, Clone; implements resilience::Timer
impl ManualTimer { pub fn new(clock: Arc<ManualClock>) -> Self; clock(&self) -> &ManualClock; advance(&self, by: Duration); wake_due(&self) -> usize; pending(&self) -> usize }

pub struct ContractOutcome { pub name: String, pub failure: Option<String> }
pub struct ContractReport { .. }   // new, suite, pass, fail, check, outcomes, failures, passed, failed, is_success, len, is_empty, assert_success; Display

```

## Behaviour

- `block_on` and `poll_interleaved` use `Waker::noop()` and spin between polls; a future that waits for a real wake-up never completes. They poll at most `MAX_POLLS` times (rounds for `poll_interleaved`) and then panic with `future did not complete after {N} polls`, so a stuck future fails the test instead of hanging it; the `_bounded` forms take the budget as an argument. `poll_interleaved` polls `a` then `b` each round, never repolls a finished future and keeps the early output until both are done.
- `XorShift` is xorshift64 (13, 7, 17). Seed 1 yields `0x40822041`, `0x100041060c011441`, `0x9b1e842f6e862629`, `0xf554f503555d8025`; seed 0 is replaced by `0x9E3779B97F4A7C15`. `below(bound)` uses rejection sampling and returns 0 for a zero bound. `next_u32` is the high half of a step.
- `property::check` panics with `property failed (seed {seed:#x}, case {n}): {reason}`; there is no shrinking.
- `assert_no_sentinel` panics when the sentinel is found (message: byte offset and haystack length only, never either string) or when the sentinel is empty. `debug_text` is `{:?}` then `{:#?}`; `error_text` is `Display` then `Debug` of the error and of each `source`.
- `ContractReport` keeps outcomes in recorded order. An empty report is a success; guard with `len()` when a suite must run something. `Display` is `contract suite {suite}: {p} passed, {f} failed` followed by one `  FAIL {name}: {reason}` line per failure.
- `ManualTimer` (features `testing`, `resilience`, `clock`) implements `pawells_core::resilience::Timer` (`SleepFuture` is not `Send`). A sleep's deadline is the clock's monotonic time at the `sleep` call plus the duration (saturating) and it completes when a poll sees the clock at or past it. `advance(by)` advances the clock and wakes due sleepers in deadline order, ties in creation order; `wake_due()` does the same after the clock was advanced elsewhere; `pending()` counts sleeps neither completed nor dropped. A dropped sleeper is deregistered and never wakes. Contract: `docs/resilience/SPEC.md`, Timer.
- `poll_once` polls a pinned future once with `Waker::noop()` and returns the `Poll`.
- `assert_no_sentinels` and `assert_error_no_sentinels` check each needle in order (error form over `error_text`); the message names the needle's index, the byte offset and the haystack length, never a string. An empty needle panics; an empty list passes.
- Panicking helpers carry `# Panics` sections and `#[track_caller]`.
