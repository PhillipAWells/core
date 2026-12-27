//! Threshold policy over an already-computed [`ScanResult`].
//!
//! The block/allow decision is a caller policy, not a property of what a secret looks like, so this
//! module never runs a pattern and never sees raw content. It must not depend on `engine`; the
//! engine calls into this module, not the reverse.

use crate::secrets::types::{Confidence, ScanResult, SecretMatch, StorePolicy, StoreSafetyResult};

/// Default for [`StorePolicy::block_confidence_at_or_above`].
const DEFAULT_BLOCK_CONFIDENCE_AT_OR_ABOVE: Confidence = Confidence::High;

/// Default for [`StorePolicy::block_on_medium_confidence_count`].
const DEFAULT_BLOCK_ON_MEDIUM_CONFIDENCE_COUNT: usize = 3;

/// Renders a reason from match descriptions only, never from `context` or raw content.
fn describe_matches(label: &str, matches: &[SecretMatch]) -> String {
    let descriptions: Vec<&str> = matches
        .iter()
        .map(|m| m.description.as_str())
        .filter(|d| !d.is_empty())
        .collect();
    format!(
        "Found {} {label}: {}",
        matches.len(),
        descriptions.join(", ")
    )
}

/// Applies `policy` to an already-computed scan, deciding whether the scanned content may be stored.
///
/// 0. An oversized scan (`scan.oversized`, the input was never scanned): unsafe regardless of
///    `policy`, with empty `matches` and the reason
///    `Input exceeds the maximum scannable length and was not scanned`. The reason names no
///    number: a [`ScanResult`] does not carry the limit its scan used. (`is_safe_to_store_with`
///    and the scanner methods, which know the limit, put the effective limit in the reason.)
/// 1. No matches: safe, no reason.
/// 2. Any match at or above `block_confidence_at_or_above` (default `High`): unsafe, `matches`
///    holds exactly those matches.
/// 3. Otherwise, if the number of `Medium` matches reaches `block_on_medium_confidence_count`
///    (default 3, and a count of 0 is treated as 1): unsafe, `matches` holds those matches.
/// 4. Otherwise safe, with an informational `reason` and empty `matches`.
///
/// `scan.found` is not trusted: the returned `scan.found` and the decision derive from the actual
/// `matches`.
#[must_use]
pub fn apply_store_policy(scan: &ScanResult, policy: &StorePolicy) -> StoreSafetyResult {
    apply_store_policy_owned(scan.clone(), policy)
}

/// [`apply_store_policy`] taking the scan by value, so the engine, which owns a fresh scan, moves
/// it into the result instead of cloning every match. Only the blocking subset is cloned.
pub(crate) fn apply_store_policy_owned(
    scan: ScanResult,
    policy: &StorePolicy,
) -> StoreSafetyResult {
    let normalized = ScanResult {
        found: !scan.matches.is_empty(),
        ..scan
    };
    let scan = &normalized;

    if scan.oversized {
        return StoreSafetyResult {
            safe: false,
            reason: Some(
                "Input exceeds the maximum scannable length and was not scanned".to_owned(),
            ),
            matches: Vec::new(),
            scan: normalized,
        };
    }

    if scan.matches.is_empty() {
        return StoreSafetyResult {
            safe: true,
            reason: None,
            matches: Vec::new(),
            scan: normalized,
        };
    }

    let threshold = policy
        .block_confidence_at_or_above
        .unwrap_or(DEFAULT_BLOCK_CONFIDENCE_AT_OR_ABOVE);
    let medium_count = policy
        .block_on_medium_confidence_count
        .unwrap_or(DEFAULT_BLOCK_ON_MEDIUM_CONFIDENCE_COUNT)
        .max(1);

    let at_or_above: Vec<SecretMatch> = scan
        .matches
        .iter()
        .filter(|m| m.confidence >= threshold)
        .cloned()
        .collect();
    if !at_or_above.is_empty() {
        let label = format!("{}-confidence-or-above secret(s)", threshold.as_str());
        return StoreSafetyResult {
            safe: false,
            reason: Some(describe_matches(&label, &at_or_above)),
            matches: at_or_above,
            scan: normalized,
        };
    }

    let medium: Vec<SecretMatch> = scan
        .matches
        .iter()
        .filter(|m| m.confidence == Confidence::Medium)
        .cloned()
        .collect();
    if medium.len() >= medium_count {
        return StoreSafetyResult {
            safe: false,
            reason: Some(describe_matches("medium-confidence secret(s)", &medium)),
            matches: medium,
            scan: normalized,
        };
    }

    StoreSafetyResult {
        safe: true,
        reason: Some(describe_matches(
            "potential secret(s) below the block threshold",
            &scan.matches,
        )),
        matches: Vec::new(),
        scan: normalized,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::types::SecretPatternClass;

    fn make_match(confidence: Confidence, description: &str) -> SecretMatch {
        SecretMatch {
            pattern_id: "test-pattern".to_owned(),
            class: SecretPatternClass::GenericSecret,
            description: description.to_owned(),
            confidence,
            location: 0..10,
            context: "...[REDACTED]...".to_owned(),
        }
    }

    fn scan_of(matches: Vec<SecretMatch>) -> ScanResult {
        ScanResult {
            found: !matches.is_empty(),
            matches,
            oversized: false,
        }
    }

    fn default_policy() -> StorePolicy {
        StorePolicy::default()
    }

    #[test]
    fn default_policy_is_safe_with_zero_matches() {
        let result = apply_store_policy(&scan_of(vec![]), &default_policy());

        assert!(result.safe);
        assert!(result.matches.is_empty());
        assert_eq!(result.reason, None);
        assert_eq!(result.scan, ScanResult::default());
    }

    #[test]
    fn default_policy_blocks_a_single_high_confidence_match() {
        let high = make_match(Confidence::High, "OpenAI API key");
        let result = apply_store_policy(&scan_of(vec![high.clone()]), &default_policy());

        assert!(!result.safe);
        assert_eq!(result.matches, vec![high]);
        let reason = result.reason.unwrap();
        assert!(reason.contains('1'));
        assert!(reason.contains("OpenAI API key"));
    }

    #[test]
    fn default_policy_blocks_three_medium_matches() {
        let mediums = vec![
            make_match(Confidence::Medium, "Credit card number"),
            make_match(Confidence::Medium, "Phone number"),
            make_match(Confidence::Medium, "Email address"),
        ];
        let result = apply_store_policy(&scan_of(mediums.clone()), &default_policy());

        assert!(!result.safe);
        assert_eq!(result.matches, mediums);
        assert!(result.reason.unwrap().contains('3'));
    }

    #[test]
    fn default_policy_allows_two_medium_matches_with_an_informational_reason() {
        let mediums = vec![
            make_match(Confidence::Medium, "Credit card number"),
            make_match(Confidence::Medium, "Phone number"),
        ];
        let result = apply_store_policy(&scan_of(mediums), &default_policy());

        assert!(result.safe);
        assert!(result.matches.is_empty());
        assert!(result.reason.unwrap().contains('2'));
    }

    #[test]
    fn default_policy_allows_any_number_of_low_matches() {
        let lows = vec![make_match(Confidence::Low, "Low"); 4];
        let result = apply_store_policy(&scan_of(lows), &default_policy());

        assert!(result.safe);
        assert!(result.matches.is_empty());
        assert!(result.reason.is_some());
    }

    #[test]
    fn returns_the_full_underlying_scan() {
        let high = make_match(Confidence::High, "High");
        let scan = scan_of(vec![high]);
        let result = apply_store_policy(&scan, &default_policy());

        assert_eq!(result.scan, scan);
    }

    #[test]
    fn honors_a_lowered_confidence_threshold() {
        let low = make_match(Confidence::Low, "Suspicious token");
        let scan = scan_of(vec![low.clone()]);

        assert!(apply_store_policy(&scan, &default_policy()).safe);

        let result = apply_store_policy(
            &scan,
            &StorePolicy {
                block_confidence_at_or_above: Some(Confidence::Low),
                ..StorePolicy::default()
            },
        );
        assert!(!result.safe);
        assert_eq!(result.matches, vec![low]);
        assert!(result.reason.unwrap().contains("Suspicious token"));
    }

    #[test]
    fn honors_a_lowered_medium_count() {
        let medium = make_match(Confidence::Medium, "Internal ticket id");
        let scan = scan_of(vec![medium.clone()]);

        assert!(apply_store_policy(&scan, &default_policy()).safe);

        let result = apply_store_policy(
            &scan,
            &StorePolicy {
                block_on_medium_confidence_count: Some(1),
                ..StorePolicy::default()
            },
        );
        assert!(!result.safe);
        assert_eq!(result.matches, vec![medium]);
        assert!(result.reason.unwrap().contains("Internal ticket id"));
    }

    #[test]
    fn a_zero_medium_count_keeps_low_only_content_safe() {
        let scan = scan_of(vec![make_match(Confidence::Low, "Low")]);
        let result = apply_store_policy(
            &scan,
            &StorePolicy {
                block_on_medium_confidence_count: Some(0),
                ..StorePolicy::default()
            },
        );

        assert!(result.safe);
        assert!(result.matches.is_empty());
        let reason = result.reason.unwrap();
        assert!(!reason.contains("medium-confidence"));
        assert!(!reason.contains("Found 0"));
    }

    #[test]
    fn a_zero_medium_count_is_treated_as_one_for_a_medium_match() {
        let medium = make_match(Confidence::Medium, "Phone number");
        let result = apply_store_policy(
            &scan_of(vec![medium.clone()]),
            &StorePolicy {
                block_on_medium_confidence_count: Some(0),
                ..StorePolicy::default()
            },
        );

        assert!(!result.safe);
        assert_eq!(result.matches, vec![medium]);
    }

    #[test]
    fn honors_both_overrides_independently_of_the_defaults() {
        let mediums = vec![
            make_match(Confidence::Medium, "A"),
            make_match(Confidence::Medium, "B"),
        ];
        let result = apply_store_policy(
            &scan_of(mediums),
            &StorePolicy {
                block_confidence_at_or_above: Some(Confidence::High),
                block_on_medium_confidence_count: Some(5),
            },
        );

        assert!(result.safe);
        assert!(result.matches.is_empty());
    }

    #[test]
    fn an_omitted_field_falls_back_to_its_own_default() {
        let high = make_match(Confidence::High, "High");
        let result = apply_store_policy(
            &scan_of(vec![high.clone()]),
            &StorePolicy {
                block_on_medium_confidence_count: Some(100),
                ..StorePolicy::default()
            },
        );

        assert!(!result.safe);
        assert_eq!(result.matches, vec![high]);
    }

    #[test]
    fn found_flag_is_recomputed_from_the_matches() {
        let high = make_match(Confidence::High, "High");
        let result = apply_store_policy(
            &ScanResult {
                found: false,
                matches: vec![high],
                oversized: false,
            },
            &default_policy(),
        );

        assert!(!result.safe);
        assert!(result.scan.found);
    }

    #[test]
    fn an_oversized_scan_is_never_safe() {
        let oversized = ScanResult {
            found: false,
            matches: vec![],
            oversized: true,
        };
        for policy in [
            default_policy(),
            StorePolicy {
                block_confidence_at_or_above: Some(Confidence::High),
                block_on_medium_confidence_count: Some(usize::MAX),
            },
        ] {
            let result = apply_store_policy(&oversized, &policy);

            assert!(!result.safe);
            assert!(result.matches.is_empty());
            assert!(result.scan.oversized);
            assert!(!result.scan.found);
            assert!(result.reason.unwrap().contains("maximum scannable length"));
        }
    }

    #[test]
    fn an_oversized_scan_stays_unsafe_even_when_it_carries_low_matches() {
        let result = apply_store_policy(
            &ScanResult {
                found: true,
                matches: vec![make_match(Confidence::Low, "Low")],
                oversized: true,
            },
            &default_policy(),
        );

        assert!(!result.safe);
        assert!(result.matches.is_empty());
        // The reason names no number: a `ScanResult` does not carry the limit its scan used.
        assert_eq!(
            result.reason.as_deref(),
            Some("Input exceeds the maximum scannable length and was not scanned")
        );
    }

    #[test]
    fn an_empty_scan_with_a_stale_found_flag_is_safe() {
        let result = apply_store_policy(
            &ScanResult {
                found: true,
                matches: vec![],
                oversized: false,
            },
            &default_policy(),
        );

        assert!(result.safe);
        assert!(!result.scan.found);
    }
}
