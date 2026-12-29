//! Operating-system adapters for [`pawells_core`].
//!
//! Each module sits behind a Cargo feature of the same name and is compiled only when that
//! feature is enabled. No feature is on by default.
//!
//! | Feature | Module | Purpose |
//! |---|---|---|
//! | `clock` | `pawells_core_native::clock` | `SystemClock`, the operating-system `Clock`. |
//! | `entropy` | `pawells_core_native::entropy` | Operating-system randomness (not implemented yet). |
//! | `http-client` | `pawells_core_native::http_client` | A blocking HTTP client (not implemented yet). |
//! | `scratch` | `pawells_core_native::scratch` | `ScratchDir`, a self-cleaning scratch directory. |
//! | `testing` | `pawells_core_native::testing` | Golden files and `TempDir`. |
//! | `tls` | `pawells_core_native::tls` | `rustls` configuration builders (not implemented yet). |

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
#[cfg(feature = "entropy")]
pub mod entropy;
#[cfg(feature = "http-client")]
pub mod http_client;
#[cfg(feature = "scratch")]
pub mod scratch;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(feature = "tls")]
pub mod tls;

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
