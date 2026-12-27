#![cfg(feature = "secrets")]
//! Per-call confidence overrides of `ScanOptions`, through the public `pawells_common::secrets` paths.

use pawells_common::secrets::{
    Confidence, ScanOptions, SecretPattern, SecretPatternClass, SecretScanner, SecretsError,
    StorePolicy, built_in_patterns, create_secret_scanner, is_safe_to_store, is_safe_to_store_with,
    redact_object_with, redact_string, redact_string_with, scan, scan_with,
};
use serde_json::json;

const PASSWORD: &str = "password=hunter2";
const EMAIL: &str = "mail me at a.b@example.com";
/// Matched by `generic-token` (high) and, over the same span, by the compound keyword (medium).
const OVERLAP: &str = "token: 4111 1111 1111 1111";

fn low_password() -> ScanOptions {
    ScanOptions::default().with_confidence("generic-password", Confidence::Low)
}

#[test]
fn a_low_override_makes_a_password_safe_for_one_call() {
    let policy = StorePolicy::default();
    assert!(!is_safe_to_store(PASSWORD, &policy).safe);

    let overridden = is_safe_to_store_with(PASSWORD, &policy, &low_password());
    assert!(overridden.safe);
    assert!(overridden.matches.is_empty());
    let reason = overridden.reason.unwrap_or_default();
    assert!(reason.contains("below the block threshold"), "{reason}");
    // The overridden pattern lost to the medium compound keyword over the same span; with both
    // overridden the single match is the Low `generic-password` one.
    assert_eq!(overridden.scan.matches[0].confidence, Confidence::Medium);
    let both = low_password().with_confidence("generic-compound-secret-keyword", Confidence::Low);
    let low = is_safe_to_store_with(PASSWORD, &policy, &both);
    assert!(low.safe);
    assert_eq!(low.scan.matches.len(), 1);
    assert_eq!(low.scan.matches[0].pattern_id, "generic-password");
    assert_eq!(low.scan.matches[0].confidence, Confidence::Low);

    // The override belongs to the options value: a later call with defaults is unchanged.
    assert!(!is_safe_to_store(PASSWORD, &policy).safe);
    assert_eq!(scan(PASSWORD).matches[0].confidence, Confidence::High);
}

#[test]
fn a_high_override_makes_a_low_pattern_block_under_the_default_policy() {
    let policy = StorePolicy::default();
    assert!(is_safe_to_store(EMAIL, &policy).safe);

    let options = ScanOptions::default().with_confidence("email-address", Confidence::High);
    let result = is_safe_to_store_with(EMAIL, &policy, &options);
    assert!(!result.safe);
    assert_eq!(result.matches[0].pattern_id, "email-address");
    assert_eq!(result.matches[0].confidence, Confidence::High);
}

#[test]
fn medium_overrides_count_towards_the_medium_threshold() {
    let options = ScanOptions::default().with_confidence("email-address", Confidence::Medium);
    let policy = StorePolicy::default().with_block_on_medium_confidence_count(1);
    assert!(is_safe_to_store_with(EMAIL, &StorePolicy::default(), &options).safe);
    assert!(!is_safe_to_store_with(EMAIL, &policy, &options).safe);
}

#[test]
fn overlap_resolution_uses_the_overridden_confidence() {
    let default = scan(OVERLAP);
    assert_eq!(default.matches.len(), 1);
    assert_eq!(default.matches[0].pattern_id, "generic-token");

    let options = ScanOptions::default().with_confidence("generic-token", Confidence::Low);
    let overridden = scan_with(OVERLAP, &options);
    assert_eq!(overridden.matches.len(), 1);
    assert_eq!(
        overridden.matches[0].pattern_id,
        "generic-compound-secret-keyword"
    );
    assert_eq!(overridden.matches[0].confidence, Confidence::Medium);
    assert_eq!(overridden.matches[0].location, default.matches[0].location);

    // Redaction resolves overlaps the same way.
    assert_eq!(redact_string(OVERLAP), "[REDACTED_GENERIC_TOKEN]");
    assert_eq!(
        redact_string_with(OVERLAP, &options),
        "[REDACTED_GENERIC_COMPOUND_SECRET_KEYWORD]"
    );
}

#[test]
fn overrides_reach_object_redaction_and_the_scanner_methods() {
    let value = json!({ "note": OVERLAP });
    let options = ScanOptions::default().with_confidence("generic-token", Confidence::Low);
    assert_eq!(
        redact_object_with(&value, &options),
        json!({ "note": "[REDACTED_GENERIC_COMPOUND_SECRET_KEYWORD]" })
    );

    let scanner = SecretScanner::new();
    assert_eq!(
        scanner.scan_with(OVERLAP, &options).matches[0].pattern_id,
        "generic-compound-secret-keyword"
    );
    assert!(
        scanner
            .is_safe_to_store_with(PASSWORD, &StorePolicy::default(), &low_password())
            .safe
    );
    assert!(
        !scanner
            .is_safe_to_store(PASSWORD, &StorePolicy::default())
            .safe
    );
    assert_eq!(
        scanner.redact_string_with(OVERLAP, &options),
        "[REDACTED_GENERIC_COMPOUND_SECRET_KEYWORD]"
    );
    assert_eq!(
        scanner.redact_object_with(&value, &options),
        json!({ "note": "[REDACTED_GENERIC_COMPOUND_SECRET_KEYWORD]" })
    );
}

#[test]
fn unknown_ids_are_ignored_by_the_scan_and_reported_by_check_options() {
    let scanner = SecretScanner::new();
    let options = ScanOptions::default()
        .with_confidence("no-such-pattern", Confidence::Low)
        .with_confidence("also-missing", Confidence::High);
    assert_eq!(
        scanner.scan_with(PASSWORD, &options),
        scanner.scan(PASSWORD)
    );
    let error = scanner.check_options(&options).err();
    assert_eq!(
        error,
        Some(SecretsError::UnknownConfidenceOverride { count: 2 })
    );
    let text = error.map(|e| e.to_string()).unwrap_or_default();
    assert!(!text.contains("no-such-pattern") && !text.contains("also-missing"));

    assert_eq!(scanner.check_options(&ScanOptions::default()), Ok(()));
    assert_eq!(scanner.check_options(&low_password()), Ok(()));
}

#[test]
fn check_options_knows_registered_and_additional_patterns() {
    let custom = |id: &str| {
        SecretPattern::new(
            id,
            SecretPatternClass::GenericSecret,
            "custom",
            Confidence::Low,
            regex::Regex::new("zzz").unwrap_or_else(|_| unreachable!()),
        )
    };
    let scanner = create_secret_scanner([custom("registered-one")]).unwrap_or_default_scanner();
    let options = ScanOptions::default()
        .with_confidence("registered-one", Confidence::High)
        .with_confidence("extra-one", Confidence::High)
        .with_additional_pattern(custom("extra-one"));
    assert_eq!(scanner.check_options(&options), Ok(()));
    let extra_only = ScanOptions::default()
        .with_confidence("extra-one", Confidence::High)
        .with_additional_pattern(custom("extra-one"));
    assert_eq!(
        SecretScanner::new().check_options(&extra_only),
        Ok(()),
        "an additional pattern counts"
    );
    let only_registered = ScanOptions::default().with_confidence("registered-one", Confidence::Low);
    assert_eq!(
        SecretScanner::new().check_options(&only_registered),
        Err(SecretsError::UnknownConfidenceOverride { count: 1 })
    );
}

trait OrDefault {
    fn unwrap_or_default_scanner(self) -> SecretScanner;
}

impl OrDefault for Result<SecretScanner, SecretsError> {
    fn unwrap_or_default_scanner(self) -> SecretScanner {
        self.unwrap_or_default()
    }
}

#[test]
fn an_override_applies_to_a_custom_additional_pattern() {
    let pattern = SecretPattern::new(
        "custom-zzz",
        SecretPatternClass::GenericSecret,
        "custom zzz",
        Confidence::Low,
        regex::Regex::new("zzz[0-9]+").unwrap_or_else(|_| unreachable!()),
    );
    let options = ScanOptions::default()
        .with_additional_pattern(pattern)
        .with_confidence("custom-zzz", Confidence::High);
    let result = is_safe_to_store_with("value zzz123", &StorePolicy::default(), &options);
    assert!(!result.safe);
}

#[test]
fn the_last_override_of_an_id_wins_and_exclusion_still_applies() {
    let options = ScanOptions::default()
        .with_confidence("generic-password", Confidence::High)
        .with_confidence("generic-password", Confidence::Low);
    assert_eq!(options.confidence_overrides.len(), 1);
    assert!(is_safe_to_store_with(PASSWORD, &StorePolicy::default(), &options).safe);

    let excluded = low_password().with_excluded_pattern("generic-password");
    assert!(
        scan_with(PASSWORD, &excluded)
            .matches
            .iter()
            .all(|m| m.pattern_id != "generic-password")
    );
}

#[test]
fn the_catalog_is_unchanged_by_overrides() {
    let before: Vec<(String, Confidence)> = built_in_patterns()
        .iter()
        .map(|p| (p.id.clone(), p.confidence))
        .collect();
    let _ = scan_with(PASSWORD, &low_password());
    let after: Vec<(String, Confidence)> = built_in_patterns()
        .iter()
        .map(|p| (p.id.clone(), p.confidence))
        .collect();
    assert_eq!(before, after);
}

#[test]
fn debug_and_errors_never_carry_scanned_content() {
    const SENTINEL: &str = "sentinel-hunter-7731";
    let content = format!("password={SENTINEL}");
    let options = low_password().with_confidence("missing", Confidence::High);
    let result = is_safe_to_store_with(&content, &StorePolicy::default(), &options);
    let scanner = SecretScanner::new();
    let error = scanner.check_options(&options).err();
    let rendered = format!("{options:?} {result:?} {error:?}");
    assert!(
        !rendered.contains(SENTINEL),
        "a rendering leaked scanned content"
    );
    assert!(!result.reason.unwrap_or_default().contains(SENTINEL));
}
