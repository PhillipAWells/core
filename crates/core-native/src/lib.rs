//! Operating-system adapters for [`pawells_core`].
//!
//! Each module sits behind a Cargo feature of the same name and is compiled only when that
//! feature is enabled. No feature is on by default.
//!
//! | Feature | Module | Purpose |
//! |---|---|---|
//! | `clock` | `pawells_core_native::clock` | `SystemClock`, the operating-system `Clock`. |
//! | `scratch` | `pawells_core_native::scratch` | `ScratchDir`, a self-cleaning scratch directory. |
//! | `testing` | `pawells_core_native::testing` | Golden files and `TempDir`. |

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)
)]
#![warn(missing_docs)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

#[cfg(feature = "clock")]
pub mod clock;
#[cfg(feature = "scratch")]
pub mod scratch;
#[cfg(feature = "testing")]
pub mod testing;

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
