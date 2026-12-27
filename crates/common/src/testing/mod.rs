//! Shared test support: a minimal executor, deterministic randomness, golden
//! files, secret-leak assertions and a contract-suite report.
//!
//! - [`block_on`] and [`poll_interleaved`] (and their `_bounded` forms): run futures with a no-op
//!   waker, no runtime needed; a future still pending after [`MAX_POLLS`] polls panics.
//! - [`poll_once`]: one poll of a pinned future with a no-op waker.
//! - `TempDir` and `TempDirOptions` (not on wasm32): a unique scratch directory removed on drop.
//! - [`XorShift`] and [`property::check`]: fixed-seed generators and property loops.
//! - [`golden`]: compare output with a stored file; `PAWELLS_UPDATE_GOLDEN` rewrites it.
//! - [`assert_no_sentinel`] and friends (also the `_sentinels` forms taking several needles): prove that a secret never reaches text, `Debug` or errors.
//! - [`ContractReport`]: a pass/fail list for contract suites.
//! - `ManualTimer` (needs `clock` and `resilience` too): a `Timer` whose sleeps complete when a
//!   `ManualClock` advances.
//!
//! This module is for tests: its helpers panic on failure by design.
//!
//! ```
//! use pawells_common::testing::{XorShift, block_on};
//!
//! let mut rng = XorShift::new(7);
//! let n = block_on(async { rng.below(10) });
//! assert!(n < 10);
//! ```

mod block_on;
pub mod golden;
#[cfg(all(feature = "clock", feature = "resilience"))]
mod manual_timer;
pub mod property;
mod report;
mod rng;
mod sentinel;
#[cfg(not(target_arch = "wasm32"))]
mod temp_dir;

pub use block_on::{
    MAX_POLLS, block_on, block_on_bounded, poll_interleaved, poll_interleaved_bounded, poll_once,
};
#[cfg(all(feature = "clock", feature = "resilience"))]
pub use manual_timer::ManualTimer;
pub use report::{ContractOutcome, ContractReport};
pub use rng::XorShift;
pub use sentinel::{
    assert_debug_no_sentinel, assert_error_no_sentinel, assert_error_no_sentinels,
    assert_no_sentinel, assert_no_sentinels, debug_text, error_text,
};
#[cfg(not(target_arch = "wasm32"))]
pub use temp_dir::{TempDir, TempDirOptions};

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/testing/README.md")]
struct ReadmeDoctests;
