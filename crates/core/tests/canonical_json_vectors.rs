#![cfg(feature = "canonical-json")]
// Test code may use files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod vectors;

use pawells_core::canonical_json::{CanonicalJsonError, canonicalize};
use vectors::{list, text};

#[test]
fn shared_cases() {
    for case in list("canonical-json.json", "cases") {
        let name = text(&case, "name");
        let expected = if case["error"].is_null() {
            Ok(text(&case, "expected").to_owned())
        } else {
            Err(match text(&case, "error") {
                "syntax" => CanonicalJsonError::Syntax,
                "duplicate-key" => CanonicalJsonError::DuplicateKey,
                "lone-surrogate" => CanonicalJsonError::LoneSurrogate,
                "integer-out-of-range" => CanonicalJsonError::IntegerOutOfRange,
                "number-out-of-range" => CanonicalJsonError::NumberOutOfRange,
                other => panic!("unknown error {other}"),
            })
        };
        assert_eq!(canonicalize(text(&case, "input")), expected, "{name}");
    }
}
