//! Test support that needs the operating system: golden files and scratch directories.
//!
//! - [`golden`]: compare output with a stored file; `PAWELLS_UPDATE_GOLDEN` rewrites it.
//! - [`TempDir`] and [`TempDirOptions`]: a unique scratch directory removed on drop.
//!
//! This module is for tests: its helpers panic on failure by design. The portable helpers are in
//! the `testing` module of `pawells-core`.

pub mod golden;
mod temp_dir;

pub use temp_dir::{TempDir, TempDirOptions};
