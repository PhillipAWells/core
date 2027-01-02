//! Small, dependency-light building blocks that run on every target, `wasm32-unknown-unknown`
//! included. Code that needs the operating system is in `pawells-core-native`.
//!
//! Each module sits behind a Cargo feature of the same name (`-` becomes `_`) and is compiled only when that
//! feature is enabled:
//!
//! | Feature | Module | Purpose |
//! |---|---|---|
//! | `bson` | `pawells_core::bson` | A strict BSON codec; `bson-serde` adds `serde` support. |
//! | `canonical-json` | `pawells_core::canonical_json` | Canonical JSON (RFC 8785) for hashing and signing. |
//! | `clock` | `pawells_core::clock` | Injected time: `Clock`, `ManualClock`. |
//! | `digest` | `pawells_core::digest` | SHA-256, HMAC-SHA-256 and a constant-time comparison. |
//! | `encoding` | `pawells_core::encoding` | Strict hex and base64 encoding and decoding. |
//! | `http` | `pawells_core::http` | A sans-io HTTP/1.1 codec. |
//! | `ids` | `pawells_core::ids` | `Id128`, `Uuid`, `TimeOrderedId`, `Entropy` and the token grammar. |
//! | `resilience` | `pawells_core::resilience` | Retry backoff, a retry runner and a circuit breaker. |
//! | `secrets` | `pawells_core::secrets` | Secret and PII detection, store gating and redaction. |
//! | `sync` | `pawells_core::sync` | Poison-tolerant `lock`, `read` and `write` over `Mutex` and `RwLock`. |
//! | `testing` | `pawells_core::testing` | `block_on`, seeded generator, golden files, sentinel assertions and `ContractReport`; with `clock` and `resilience` also `ManualTimer`. |
//! | `uri` | `pawells_core::uri` | Policy-checked URI and URL parsing. |
//! | `version` | `pawells_core::version` | Semantic version and requirement parsing, matching and precedence. |
//! | `yaml` | `pawells_core::yaml` | A strict YAML 1.2 parser with a lossless syntax tree, and an emitter; `yaml-serde` adds `serde` support. |
//!
//! No feature is on by default. Apart from `resilience` on `clock`, the modules do not depend on one another; `digest` and `encoding` share two hex helpers only when both
//! are enabled, `resilience` enables `clock` (its circuit breaker reads a `Clock`), and `testing` adds
//! `ManualTimer` when `clock` and `resilience` are also enabled.

#![forbid(unsafe_code)]
// The deny list of `clippy.toml` keeps platform calls out of the library; unit tests may use them.
#![cfg_attr(test, allow(clippy::disallowed_methods, clippy::disallowed_types))]
#![cfg_attr(
    not(test),
    deny(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)
)]
#![warn(missing_docs)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)
)]

#[cfg(feature = "bson")]
pub mod bson;
#[cfg(feature = "canonical-json")]
pub mod canonical_json;
#[cfg(feature = "clock")]
pub mod clock;
#[cfg(feature = "digest")]
pub mod digest;
#[cfg(feature = "encoding")]
pub mod encoding;
#[cfg(feature = "http")]
pub mod http;
#[cfg(feature = "ids")]
pub mod ids;
#[cfg(feature = "resilience")]
pub mod resilience;
#[cfg(feature = "secrets")]
pub mod secrets;
#[cfg(feature = "sync")]
pub mod sync;
// `resilience` uses the lock helper privately, so it builds alone without exporting the module.
#[cfg(all(feature = "resilience", not(feature = "sync")))]
// Only `lock` is used here; `read` and `write` are public API of the exported `sync` module.
#[allow(dead_code)]
mod sync;
#[cfg(feature = "testing")]
pub mod testing;
#[cfg(feature = "uri")]
pub mod uri;
#[cfg(feature = "version")]
pub mod version;
#[cfg(feature = "yaml")]
pub mod yaml;

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
