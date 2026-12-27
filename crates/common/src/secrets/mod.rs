//! Secret and sensitive-content detection.
//!
//! One extensible pattern registry backs three surfaces: scanning ([`scan`]), a block/allow storage
//! gate ([`is_safe_to_store`]) and redaction of strings ([`redact_string`]) and JSON values
//! ([`redact_object`]). It is the single definition of what a secret looks like.
//!
//! The module is pure, synchronous and in-memory, and depends on no other `pawells-common` module. It
//! is a best-effort scanner, not a compliance-grade DLP product: its false-negative rate is not
//! zero.
//!
//! ```
//! use pawells_common::secrets::{StorePolicy, is_safe_to_store, redact_string, scan};
//!
//! assert!(scan(concat!("My OpenAI key is sk-a", "bcdefghijklmnopqrstuvwx")).found);
//! assert!(!is_safe_to_store("postgres://user:pass@host/db", &StorePolicy::default()).safe);
//! assert_eq!(redact_string("password=hunter2"), "[REDACTED_GENERIC_PASSWORD]");
//! ```
//!
//! Input longer than the scan limit ([`MAX_SCAN_INPUT_LENGTH`] by default, raised per call up to
//! [`MAX_SCAN_INPUT_LENGTH_HARD`] with [`ScanOptions::with_max_input_length`]) is never scanned and fails closed: gate a scan on
//! [`ScanResult::is_clean`] (never on [`ScanResult::found`] alone, which is `false` for an
//! oversized input), or use the redaction and gate functions, which already fail closed.

mod constants;
mod engine;
mod errors;
mod patterns;
mod policy;
mod redact;
mod types;

pub use constants::{MAX_SCAN_INPUT_LENGTH, MAX_SCAN_INPUT_LENGTH_HARD};
pub use engine::{
    SecretScanner, built_in_patterns, contains_secret, contains_secret_with, create_secret_scanner,
    is_safe_to_store, is_safe_to_store_with, missing_built_in_patterns, redact_object,
    redact_object_with, redact_string, redact_string_with, register_pattern, registry_generation,
    scan, scan_with, warm_up,
};
pub use errors::SecretsError;
pub use policy::apply_store_policy;
pub use redact::{
    MAX_DEPTH_MARKER, MAX_REDACTION_DEPTH, OVERSIZED_INPUT_MARKER, REDACTED_MARKER,
    is_sensitive_key_name,
};
pub use types::{
    Confidence, Matcher, ScanOptions, ScanResult, SecretMatch, SecretPattern, SecretPatternClass,
    StorePolicy, StoreSafetyResult, Validator,
};

/// Compiles every fenced `rust` block of the module README as a doctest.
#[cfg(doctest)]
#[doc = include_str!("../../docs/secrets/README.md")]
struct ReadmeDoctests;
