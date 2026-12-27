#![cfg(feature = "secrets")]
//! The plausibility rule of the two `Bearer` patterns.

mod common;

use pawells_common::secrets::{
    ScanOptions, built_in_patterns, contains_secret, redact_string, scan, scan_with,
};

/// A JWT, split so no contiguous token sits in the source for secret scanners.
const JWT: &str = concat!(
    "eyJhbG",
    "ciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
);

fn ids(text: &str) -> Vec<String> {
    scan(text)
        .matches
        .into_iter()
        .map(|m| m.pattern_id)
        .collect()
}

#[test]
fn prose_is_not_a_bearer_token() {
    for text in [
        "the bearer token is required",
        "Bearer authentication is used",
        "use a bearer token.",
        "send the Bearer scheme with each request",
    ] {
        assert!(!contains_secret(text), "{text}");
        assert_eq!(redact_string(text), text);
    }
}

#[test]
fn plausible_tokens_are_detected_by_generic_bearer_token() {
    for token in [
        "abc.def.ghi",
        "a1b2c3d4e5f6",
        "AbcdefGhijk",
        "abcdefghijklmnopqrstuvwxyz",
        JWT,
    ] {
        let text = format!("Bearer {token}");
        assert_eq!(ids(&text), ["generic-bearer-token"], "{text}");
        assert_eq!(
            redact_string(&text),
            "[REDACTED_GENERIC_BEARER_TOKEN]",
            "{text}"
        );
    }
}

#[test]
fn the_rule_applies_when_generic_bearer_token_is_excluded() {
    let options = ScanOptions::default().with_excluded_pattern("generic-bearer-token");
    let found = |text: &str| -> Vec<String> {
        scan_with(text, &options)
            .matches
            .into_iter()
            .map(|m| m.pattern_id)
            .collect()
    };
    assert_eq!(found("Bearer a1b2c3d4e5f6"), ["bearer-token"]);
    assert!(found("the bearer token is required").is_empty());
}

#[test]
fn authorization_headers_are_unchanged() {
    assert!(contains_secret("Authorization: Basic dXNlcjpwYXNz"));
    assert!(contains_secret("Authorization: Bearer token"));
    assert_eq!(
        redact_string("Authorization: Bearer abcdefghijklmnopqrstuvwxyz012345"),
        "[REDACTED_GENERIC_BASIC_AUTH_HEADER]"
    );
    assert!(ids(&format!("Authorization: Bearer {JWT}")).len() == 1);
    assert!(contains_secret(JWT));
}

#[test]
fn catalog_order_is_unchanged() {
    let catalog = built_in_patterns();
    let position = |id: &str| catalog.iter().position(|p| p.id == id).unwrap();
    assert!(position("generic-bearer-token") < position("bearer-token"));
    assert!(position("jwt-token") < position("bearer-token"));
    assert_eq!(catalog.len(), 38);
}

#[test]
fn many_short_candidates_stay_linear() {
    let input = "Bearer x ".repeat(1 << 17);
    let options = ScanOptions::default().with_max_input_length(2 << 20);
    let result = common::within_budget("many short Bearer candidates", || {
        scan_with(&input, &options)
    });
    assert!(!result.found);
}
