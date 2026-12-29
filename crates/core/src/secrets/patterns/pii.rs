//! PII detection patterns: US Social Security Numbers, email addresses, phone numbers and credit
//! card numbers. Every pattern has `SecretPatternClass::Pii`.
//!
//! The `credit-card-number` regex finds 13 to 19 contiguous digits, a 4-4-4-4 grouping or the Amex
//! and Diners 4-6-5 / 4-6-4 grouping (one optional space or dash between groups). The validator then
//! checks the issuer prefix and length (Visa, Mastercard including 2221-2720, Amex, Diners,
//! Discover including 644-649 and 622126-622925, JCB, Maestro, UnionPay) and the Luhn checksum.
//! Grouped 19-digit numbers (4-4-4-4-3) are not matched: a trailing group would also swallow a
//! separate short number after a 16-digit card and then fail validation, hiding the card.
//!
//! Accepted false positives and gaps, chosen on purpose:
//!
//! - `us-ssn` matches only the dashed `NNN-NN-NNNN` form. A bare nine-digit run is not matched:
//!   order numbers, ids and amounts of nine digits are far more common in logs than undashed SSNs.
//! - `phone-number` (low confidence) matches any bare ten-digit run, so a ten-digit Unix timestamp
//!   (`1700000000`) or order id is reported and redacted as a phone number. Low-confidence matches
//!   never block storage under the default policy, and redacting such a value is the fail-closed
//!   side of the trade.

use super::regex_pattern;
use crate::secrets::types::{Confidence, SecretPattern, SecretPatternClass};

/// Fewer digits than this cannot be a credit card number regardless of the checksum.
const LUHN_MIN_DIGITS: usize = 13;

const SSN_SOURCE: &str = r"\b[0-9]{3}-[0-9]{2}-[0-9]{4}\b";

const EMAIL_SOURCE: &str = r"\b[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,}\b";

/// Phone number: optional `+` country code, then 3-3-4 digits with optional `-`/space separators
/// and optional parentheses around the area code.
const PHONE_SOURCE: &str = r"\b(?:\+[0-9]{1,3}[- ]?)?\(?[0-9]{3}\)?[- ]?[0-9]{3}[- ]?[0-9]{4}\b";

/// Card-shaped digit runs starting with 2-6: 13 to 19 contiguous digits, 4-4-4-4 groups, or 4-6-5 /
/// 4-6-4 groups (Amex, Diners), each group separated by at most one space or dash. The issuer and
/// length are checked by [`is_card_number`], not here.
const CREDIT_CARD_SOURCE: &str = r"\b(?:[2-6][0-9]{12,18}|[2-6][0-9]{3}(?:[ -]?[0-9]{4}){3}|3[0-9]{3}[ -]?[0-9]{6}[ -]?[0-9]{4,5})\b";

/// Maestro issuer prefixes (four digits).
const MAESTRO_PREFIXES: [u32; 9] = [5018, 5020, 5038, 5893, 6304, 6759, 6761, 6762, 6763];

/// The most digits a card number has (every network tops out at 19).
const CARD_MAX_DIGITS: usize = 19;

/// The number formed by the first `count` digits, or 0 if there are fewer.
fn prefix(digits: &[u8], count: usize) -> u32 {
    digits.get(..count).map_or(0, |head| {
        head.iter()
            .fold(0, |acc, &digit| acc * 10 + u32::from(digit))
    })
}

/// Whether `digits` have the issuer prefix and length of a known card network.
fn is_known_network(digits: &[u8]) -> bool {
    let length = digits.len();
    let (p2, p3, p4, p6) = (
        prefix(digits, 2),
        prefix(digits, 3),
        prefix(digits, 4),
        prefix(digits, 6),
    );
    let long = (16..=19).contains(&length);
    let visa = digits.first() == Some(&4) && matches!(length, 13 | 16 | 19);
    let mastercard = ((51..=55).contains(&p2) || (2221..=2720).contains(&p4)) && length == 16;
    let amex = matches!(p2, 34 | 37) && length == 15;
    let diners =
        ((300..=305).contains(&p3) || matches!(p2, 36 | 38 | 39)) && (14..=19).contains(&length);
    let discover =
        (p4 == 6011 || (644..=649).contains(&p3) || p2 == 65 || (622_126..=622_925).contains(&p6))
            && long;
    let jcb = (3528..=3589).contains(&p4) && long;
    let maestro = MAESTRO_PREFIXES.contains(&p4) && (13..=19).contains(&length);
    let union_pay = p2 == 62 && long;
    visa || mastercard || amex || diners || discover || jcb || maestro || union_pay
}

/// Collects the ASCII digits of `text` (as values 0-9), ignoring every other character, into a
/// stack buffer; returns the buffer and the digit count, or `None` when there are more than
/// [`CARD_MAX_DIGITS`], which no card number has.
fn card_digits(text: &str) -> Option<([u8; CARD_MAX_DIGITS], usize)> {
    let mut buffer = [0u8; CARD_MAX_DIGITS];
    let mut count = 0;
    for byte in text.bytes().filter(u8::is_ascii_digit) {
        *buffer.get_mut(count)? = byte - b'0';
        count += 1;
    }
    Some((buffer, count))
}

/// Validator for `credit-card-number`: a known issuer prefix and length, and a valid Luhn checksum.
/// The digits are collected once, so both the contiguous and the space/dash-grouped forms are
/// accepted.
fn is_card_number(matched_text: &str) -> bool {
    card_digits(matched_text).is_some_and(|(buffer, count)| {
        let digits = buffer.get(..count).unwrap_or_default();
        is_known_network(digits) && luhn_valid(digits)
    })
}

/// Luhn checksum over `digits` (values 0-9). Fewer than 13 digits is invalid.
fn luhn_valid(digits: &[u8]) -> bool {
    if digits.len() < LUHN_MIN_DIGITS {
        return false;
    }

    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, &digit)| {
            let digit = u32::from(digit);
            if index % 2 == 1 {
                let doubled = digit * 2;
                if doubled > 9 { doubled - 9 } else { doubled }
            } else {
                digit
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// PII catalog entries, in order: `us-ssn`, `email-address`, `phone-number`, `credit-card-number`.
pub(crate) fn patterns() -> Vec<SecretPattern> {
    [
        regex_pattern(
            "us-ssn",
            SecretPatternClass::Pii,
            "Social Security Number",
            Confidence::Medium,
            SSN_SOURCE,
            false,
        )
        .map(|p| p.with_prefilter("[0-9]-[0-9]")),
        regex_pattern(
            "email-address",
            SecretPatternClass::Pii,
            "Email address",
            Confidence::Low,
            EMAIL_SOURCE,
            false,
        )
        .map(|p| p.with_prefilter("@")),
        regex_pattern(
            "phone-number",
            SecretPatternClass::Pii,
            "Phone number",
            Confidence::Low,
            PHONE_SOURCE,
            false,
        )
        .map(|p| p.with_prefilter("[0-9]{3}")),
        regex_pattern(
            "credit-card-number",
            SecretPatternClass::Pii,
            "Credit card number",
            Confidence::Medium,
            CREDIT_CARD_SOURCE,
            false,
        )
        .map(|pattern| {
            pattern
                .with_validator(is_card_number)
                .with_prefilter("[0-9]{4}")
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::super::test_support::{
        assert_within_budget, find, is_match, matched_texts, validates,
    };
    use super::*;

    static PATTERNS: LazyLock<Vec<SecretPattern>> = LazyLock::new(patterns);

    fn pattern(id: &str) -> &'static SecretPattern {
        find(&PATTERNS, id)
    }

    #[test]
    fn has_exactly_four_entries_in_order() {
        let ids: Vec<&str> = PATTERNS.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "us-ssn",
                "email-address",
                "phone-number",
                "credit-card-number"
            ]
        );
    }

    #[test]
    fn every_entry_is_pii_with_a_description() {
        for pattern in PATTERNS.iter() {
            assert_eq!(pattern.class, SecretPatternClass::Pii);
            assert!(!pattern.description.is_empty());
        }
    }

    #[test]
    fn confidences_match_the_catalog() {
        assert_eq!(pattern("us-ssn").confidence, Confidence::Medium);
        assert_eq!(pattern("email-address").confidence, Confidence::Low);
        assert_eq!(pattern("phone-number").confidence, Confidence::Low);
        assert_eq!(pattern("credit-card-number").confidence, Confidence::Medium);
    }

    #[test]
    fn only_the_credit_card_entry_has_a_validator() {
        for pattern in PATTERNS.iter() {
            assert_eq!(
                pattern.validate.is_some(),
                pattern.id == "credit-card-number"
            );
        }
    }

    #[test]
    fn ssn_matches_a_fake_ssn() {
        assert!(is_match(
            pattern("us-ssn"),
            "My SSN is 123-45-6789 for the form."
        ));
    }

    #[test]
    fn ssn_rejects_a_plain_nine_digit_run() {
        assert!(!is_match(pattern("us-ssn"), "123456789"));
    }

    #[test]
    fn ssn_rejects_a_malformed_grouping() {
        assert!(!is_match(pattern("us-ssn"), "12-345-6789"));
    }

    #[test]
    fn ssn_stays_within_budget_on_a_long_dash_separated_run() {
        let input = format!("{}1", "1-".repeat(50_000));
        assert_within_budget("us-ssn", || {
            assert!(!is_match(pattern("us-ssn"), &input));
        });
    }

    #[test]
    fn email_matches_realistic_addresses() {
        let email = pattern("email-address");
        assert!(is_match(
            email,
            "Contact me at jane.doe+test@example.co.uk please."
        ));
        assert!(is_match(email, "user@example.com"));
    }

    #[test]
    fn email_rejects_text_without_an_at_sign_or_tld() {
        let email = pattern("email-address");
        assert!(!is_match(email, "not-an-email-address"));
        assert!(!is_match(email, "missing-tld@example"));
    }

    #[test]
    fn email_stays_within_budget_on_a_long_local_part_run() {
        let input = "a".repeat(5_000);
        assert_within_budget("email-address", || {
            assert!(!is_match(pattern("email-address"), &input));
        });
    }

    #[test]
    fn phone_matches_international_parenthesized_and_bare_forms() {
        let phone = pattern("phone-number");
        assert!(is_match(phone, "Call +1 555-123-4567 tomorrow."));
        assert!(is_match(phone, "(555) 123-4567"));
        assert!(is_match(phone, "5551234567"));
    }

    #[test]
    fn phone_rejects_a_too_short_digit_run() {
        assert!(!is_match(pattern("phone-number"), "12345"));
    }

    #[test]
    fn phone_stays_within_budget_on_a_long_digit_run() {
        let input = "1".repeat(50_000);
        assert_within_budget("phone-number", || {
            assert!(!is_match(pattern("phone-number"), &input));
        });
    }

    const VALID_CONTIGUOUS: &str = "4532015112830366";
    const VALID_SPACE_SEPARATED: &str = "4532 0151 1283 0366";
    const VALID_DASH_SEPARATED: &str = "4532-0151-1283-0366";
    const INVALID_DASH_SEPARATED: &str = "4532-0151-1283-0367";
    const INVALID_SPACE_SEPARATED: &str = "4532 0151 1283 0367";

    fn first_match(content: &str) -> &str {
        matched_texts(pattern("credit-card-number"), content)
            .first()
            .copied()
            .unwrap_or_else(|| panic!("expected {content:?} to match"))
    }

    #[test]
    fn credit_card_has_a_validator() {
        assert!(pattern("credit-card-number").validate.is_some());
    }

    #[test]
    fn luhn_valid_numbers_match_and_validate() {
        for content in [
            VALID_CONTIGUOUS,
            VALID_SPACE_SEPARATED,
            VALID_DASH_SEPARATED,
        ] {
            let matched = first_match(content);
            assert_eq!(matched, content);
            assert!(
                validates(pattern("credit-card-number"), matched),
                "{content}"
            );
        }
    }

    #[test]
    fn luhn_invalid_numbers_match_but_fail_validation() {
        for content in [INVALID_DASH_SEPARATED, INVALID_SPACE_SEPARATED] {
            let matched = first_match(content);
            assert_eq!(matched, content);
            assert!(
                !validates(pattern("credit-card-number"), matched),
                "{content}"
            );
        }
    }

    #[test]
    fn other_networks_match_with_their_conventional_grouping() {
        let card = pattern("credit-card-number");
        assert!(is_match(card, "5500-0000-0000-0004"));
        assert!(is_match(card, "3400 000000 00009"));
        assert!(is_match(card, "3000 000000 0004"));
        assert!(is_match(card, "6011-0000-0000-0004"));
    }

    #[test]
    fn jcb_cards_match_and_validate() {
        let card = pattern("credit-card-number");
        for content in [
            "3530111333300000",
            "3530 1113 3330 0000",
            "3530-1113-3330-0000",
        ] {
            let matched = first_match(content);
            assert_eq!(matched, content);
            assert!(validates(card, matched), "{content}");
        }
        assert!(!validates(card, first_match("3530 1113 3330 0001")));
    }

    #[test]
    fn jcb_prefix_range_is_bounded() {
        assert!(is_known_network(&digits("3528000000000000")));
        assert!(is_known_network(&digits("3589000000000000")));
        assert!(!is_known_network(&digits("3527000000000000")));
        assert!(!is_known_network(&digits("3590000000000000")));
    }

    fn digits(text: &str) -> Vec<u8> {
        text.bytes().map(|b| b - b'0').collect()
    }

    fn luhn_check(text: &str) -> bool {
        card_digits(text).is_some_and(|(buffer, count)| luhn_valid(&buffer[..count]))
    }

    #[test]
    fn card_digits_ignore_separators_and_reject_more_than_nineteen() {
        let (buffer, count) = card_digits("4532-0151 1283x0366").unwrap();
        assert_eq!(&buffer[..count], digits("4532015112830366").as_slice());
        assert!(card_digits(&"4".repeat(19)).is_some());
        assert!(card_digits(&"4".repeat(20)).is_none());
        assert!(!is_card_number(&format!(
            "{}0",
            with_check_digit("411111111111111111")
        )));
        assert!(!luhn_valid(&digits("4111111111111")[..12]));
    }

    /// Appends the Luhn check digit to `body`.
    fn with_check_digit(body: &str) -> String {
        (0..10)
            .map(|digit| format!("{body}{digit}"))
            .find(|candidate| luhn_check(candidate))
            .unwrap()
    }

    #[test]
    fn newer_ranges_and_networks_are_detected() {
        let card = pattern("credit-card-number");
        for body in [
            "222100000000000",    // Mastercard 2221
            "272099999999999",    // Mastercard 2720
            "644000000000000",    // Discover 644
            "649999999999999",    // Discover 649
            "622126000000000",    // Discover 622126
            "622925999999999",    // Discover 622925
            "620000000000000",    // UnionPay 16
            "620000000000000000", // UnionPay 19
            "501800000000",       // Maestro 13
            "676300000000000000", // Maestro 19
            "411111111111111111", // Visa 19
        ] {
            let number = with_check_digit(body);
            assert_eq!(matched_texts(card, &number), [number.as_str()], "{number}");
            assert!(validates(card, &number), "{number}");
        }
    }

    #[test]
    fn unknown_prefixes_and_lengths_fail_validation() {
        let card = pattern("credit-card-number");
        for body in [
            "222000000000000", // below the Mastercard 2-series
            "272100000000000", // above it
            "643000000000000", // not Discover
            "41111111111111",  // Visa of 15 digits
            "3700000000000",   // Amex of 14 digits
        ] {
            let number = with_check_digit(body);
            assert!(!validates(card, &number), "{number}");
        }
        assert!(validates(card, &with_check_digit("37000000000000")));
    }

    #[test]
    fn a_card_followed_by_a_short_number_is_still_found() {
        let text = "card 4532 0151 1283 0366 123 exp";
        assert_eq!(
            matched_texts(pattern("credit-card-number"), text),
            [VALID_SPACE_SEPARATED]
        );
    }

    #[test]
    fn a_bare_nine_digit_run_is_not_an_ssn() {
        // Dashless SSNs are deliberately not detected (too many false positives).
        assert!(!is_match(pattern("us-ssn"), "ssn 123456789"));
    }

    #[test]
    fn ten_digit_timestamps_and_order_ids_are_accepted_phone_false_positives() {
        let phone = pattern("phone-number");
        assert_eq!(matched_texts(phone, "ts=1700000000"), ["1700000000"]);
        assert_eq!(
            matched_texts(phone, "order 4000123456 shipped"),
            ["4000123456"]
        );
        // Thirteen-digit millisecond timestamps are not phone-shaped.
        assert!(!is_match(phone, "ts=1700000000000"));
    }

    #[test]
    fn too_few_digits_do_not_match() {
        assert!(!is_match(pattern("credit-card-number"), "4532-0151-1283"));
    }

    #[test]
    fn fewer_than_the_luhn_minimum_digits_fail_validation() {
        assert!(!validates(pattern("credit-card-number"), "4532-015"));
    }

    #[test]
    fn credit_card_stays_within_budget_on_a_long_digit_run() {
        let input = format!("4{}", "0".repeat(50_000));
        assert_within_budget("credit-card-number", || {
            assert!(!is_match(pattern("credit-card-number"), &input));
        });
    }
}
