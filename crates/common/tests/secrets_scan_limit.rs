#![cfg(feature = "secrets")]
//! The per-call scan length limit: raising, lowering and the hard cap.

use pawells_common::secrets::{
    MAX_SCAN_INPUT_LENGTH, MAX_SCAN_INPUT_LENGTH_HARD, OVERSIZED_INPUT_MARKER, ScanOptions,
    SecretScanner, StorePolicy, contains_secret, is_safe_to_store_with, redact_object_with,
    redact_string_with, scan_with,
};
use serde_json::json;

const MIB: usize = 1_048_576;
/// A fake AWS access key id, split so no contiguous key sits in the source for secret scanners.
const KEY: &str = concat!("AK", "IAABCDEFGHIJKLMNOP");

/// A 2 MiB input with a secret at the very end.
fn two_mib_with_trailing_secret() -> String {
    format!("{}{KEY}", "x ".repeat(MIB - KEY.len() / 2))
}

#[test]
fn constants_and_defaults() {
    assert_eq!(MAX_SCAN_INPUT_LENGTH, MIB);
    assert_eq!(MAX_SCAN_INPUT_LENGTH_HARD, 16 * MIB);
    let options = ScanOptions::default();
    assert_eq!(options.max_input_length, None);
    assert_eq!(options.effective_max_input_length(), MAX_SCAN_INPUT_LENGTH);
}

#[test]
fn a_raised_limit_scans_two_mebibytes() {
    let content = two_mib_with_trailing_secret();
    assert!(content.len() > MAX_SCAN_INPUT_LENGTH && content.len() <= 4 * MIB);
    let raised = ScanOptions::default().with_max_input_length(4 * MIB);

    let result = scan_with(&content, &raised);
    assert!(!result.oversized);
    assert!(result.found);
    assert!(!is_safe_to_store_with(&content, &StorePolicy::default(), &raised).safe);
    assert_eq!(
        redact_string_with(&content, &raised).len(),
        content.len() - KEY.len() + "[REDACTED_AWS_ACCESS_KEY]".len()
    );
    assert!(!redact_string_with(&content, &raised).contains(KEY));
    let scanner = SecretScanner::new();
    assert!(scanner.scan_with(&content, &raised).found);
}

#[test]
fn default_options_keep_the_input_oversized() {
    let content = two_mib_with_trailing_secret();
    let defaults = ScanOptions::default();

    let result = scan_with(&content, &defaults);
    assert!(result.oversized && !result.found);
    let safety = is_safe_to_store_with(&content, &StorePolicy::default(), &defaults);
    assert!(!safety.safe && safety.scan.oversized);
    assert!(safety.reason.unwrap().contains(&MIB.to_string()));
    assert_eq!(
        redact_string_with(&content, &defaults),
        OVERSIZED_INPUT_MARKER
    );
    assert!(contains_secret(&content));
}

#[test]
fn the_hard_cap_wins_over_any_request() {
    let options = ScanOptions::default().with_max_input_length(usize::MAX);
    assert_eq!(
        options.effective_max_input_length(),
        MAX_SCAN_INPUT_LENGTH_HARD
    );

    let at_cap = "a".repeat(MAX_SCAN_INPUT_LENGTH_HARD);
    assert!(!scan_with(&at_cap, &options).oversized);

    let over = "a".repeat(MAX_SCAN_INPUT_LENGTH_HARD + 1);
    assert!(scan_with(&over, &options).oversized);
    let safety = is_safe_to_store_with(&over, &StorePolicy::default(), &options);
    assert!(!safety.safe);
    assert!(
        safety
            .reason
            .unwrap()
            .contains(&MAX_SCAN_INPUT_LENGTH_HARD.to_string())
    );
    assert_eq!(redact_string_with(&over, &options), OVERSIZED_INPUT_MARKER);
}

#[test]
fn a_lowered_limit_is_allowed() {
    let content = format!("{KEY} {}", "x".repeat(100));
    let lowered = ScanOptions::default().with_max_input_length(64);
    assert!(scan_with(&content, &lowered).oversized);
    assert_eq!(
        redact_string_with(&content, &lowered),
        OVERSIZED_INPUT_MARKER
    );
    assert_eq!(
        redact_object_with(&json!({ "k": content }), &lowered),
        json!({ "k": OVERSIZED_INPUT_MARKER })
    );

    let short = ScanOptions::default().with_max_input_length(KEY.len());
    assert!(scan_with(KEY, &short).found);
    assert!(scan_with(&format!("{KEY}x"), &short).oversized);
}

#[test]
fn a_limit_of_zero_makes_every_non_empty_input_oversized() {
    let zero = ScanOptions::default().with_max_input_length(0);
    assert_eq!(zero.effective_max_input_length(), 0);
    assert!(scan_with("a", &zero).oversized);
    let empty = scan_with("", &zero);
    assert!(!empty.oversized && !empty.found);
    assert_eq!(redact_string_with("a", &zero), OVERSIZED_INPUT_MARKER);
}
