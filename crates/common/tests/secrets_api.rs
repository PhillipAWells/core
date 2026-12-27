#![cfg(feature = "secrets")]
//! Integration tests of the `secrets` module through its public `pawells_common::secrets` paths only.

use pawells_common::secrets::{
    Confidence, MAX_SCAN_INPUT_LENGTH, OVERSIZED_INPUT_MARKER, REDACTED_MARKER, ScanOptions,
    SecretPattern, SecretPatternClass, SecretScanner, StorePolicy, apply_store_policy,
    built_in_patterns, contains_secret, contains_secret_with, create_secret_scanner,
    is_safe_to_store, is_safe_to_store_with, is_sensitive_key_name, missing_built_in_patterns,
    redact_object, redact_object_with, redact_string, redact_string_with, scan, scan_with,
};
use serde_json::json;

// Vendor-shaped fixtures (API keys, tokens, PEM headers, JWTs) are written as `concat!` of split
// literals, so no contiguous token sits in the source for external secret scanners to flag. The
// value under test is unchanged.

/// A fake OpenAI-shaped key.
const OPENAI_KEY: &str = concat!("sk", "-abcdefghijklmnopqrstuvwx");

#[test]
fn scan_reports_offsets_and_a_redacted_context_only() {
    let content = concat!("key sk", "-abcdefghijklmnopqrstuvwx end");
    let result = scan(content);
    assert!(result.found);
    assert!(!result.oversized);
    let found = &result.matches[0];
    assert_eq!(found.pattern_id, "openai-key");
    assert_eq!(found.confidence, Confidence::High);
    assert_eq!(&content[found.location.clone()], OPENAI_KEY);
    assert!(!found.context.contains(concat!("sk", "-abc")));
    assert!(contains_secret(content));
}

#[test]
fn options_and_policies_are_built_with_their_builders() {
    let options = ScanOptions::default().with_excluded_pattern("email-address");
    assert!(!scan_with("mail jane@example.com", &options).found);

    let ticket = SecretPattern::new(
        "secrets-api-ticket",
        SecretPatternClass::GenericSecret,
        "Ticket id",
        Confidence::Low,
        regex::Regex::new(r"TICKET-\d{4}").unwrap(),
    );
    let options = ScanOptions::default().with_additional_pattern(ticket);
    assert!(scan_with("see TICKET-1234", &options).found);
    assert_eq!(
        redact_string_with("see TICKET-1234", &options),
        "see [REDACTED_SECRETS_API_TICKET]"
    );

    let strict = StorePolicy::default().with_block_confidence_at_or_above(Confidence::Low);
    assert!(!is_safe_to_store("mail jane@example.com", &strict).safe);
    assert!(is_safe_to_store("mail jane@example.com", &StorePolicy::default()).safe);

    let counting = StorePolicy::default().with_block_on_medium_confidence_count(1);
    assert!(!is_safe_to_store("ssn 123-45-6789", &counting).safe);
    assert!(!is_safe_to_store_with("ssn 123-45-6789", &counting, &ScanOptions::default()).safe);
}

#[test]
fn a_real_secret_never_appears_in_a_store_decision_reason() {
    let secret = OPENAI_KEY;
    let content = format!("token is {secret}");
    let gate = is_safe_to_store(&content, &StorePolicy::default());
    let direct = apply_store_policy(&scan(&content), &StorePolicy::default());
    for result in [gate, direct] {
        assert!(!result.safe);
        let reason = result.reason.unwrap();
        assert!(!reason.contains(secret), "{reason}");
        assert!(!reason.contains("abcdefghij"), "{reason}");
    }
}

#[test]
fn numbers_holding_a_card_are_redacted_while_timestamps_stay_numbers() {
    let redacted = redact_object(&json!({
        "card": 4_111_111_111_111_111_u64,
        "ts": 1_700_000_000_u64,
        "count": 42,
        "ok": true,
    }));
    assert_eq!(redacted["card"], "[REDACTED_CREDIT_CARD_NUMBER]");
    assert_eq!(redacted["ts"], 1_700_000_000_u64);
    assert_eq!(redacted["count"], 42);
    assert_eq!(redacted["ok"], true);
}

#[test]
fn session_cookie_and_dsn_keys_are_redacted() {
    let redacted = redact_object(&json!({
        "sessionId": "abc",
        "Set-Cookie": "id=1",
        "dsn": "https://key@sentry.example/1",
        "user": "alice",
    }));
    assert_eq!(redacted["sessionId"], REDACTED_MARKER);
    assert_eq!(redacted["Set-Cookie"], REDACTED_MARKER);
    assert_eq!(redacted["dsn"], REDACTED_MARKER);
    assert_eq!(redacted["user"], "alice");
    assert!(is_sensitive_key_name("connection_string"));
    assert!(!is_sensitive_key_name("signal"));
}

#[test]
fn one_word_key_names_and_pass_forms_are_redacted_in_any_case() {
    // A raw hex key with no vendor prefix: only the key name can trigger its redaction.
    let raw = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";
    for key in [
        "privatekey",
        "accesskey",
        "signingkey",
        "masterkey",
        "encryptionkey",
        "privkey",
        "sessionkey",
        "passcode",
        "pass",
        "pw",
    ] {
        for name in [key.to_owned(), key.to_uppercase()] {
            assert!(is_sensitive_key_name(&name), "{name}");
            let redacted = redact_object(&json!({ name.clone(): raw, "user": "alice" }));
            assert_eq!(redacted[name.as_str()], REDACTED_MARKER, "{name}");
            assert_eq!(redacted["user"], "alice");
        }
    }
    for key in ["monkey", "keyboard", "compass", "bypass", "passenger"] {
        for name in [key.to_owned(), key.to_uppercase()] {
            assert!(!is_sensitive_key_name(&name), "{name}");
            let redacted = redact_object(&json!({ name.clone(): "plain value" }));
            assert_eq!(redacted[name.as_str()], "plain value", "{name}");
        }
    }
}

#[test]
fn url_credentials_are_redacted_whatever_their_length() {
    for content in [
        format!("postgres://{}:{}@db/x", "u".repeat(300), "p".repeat(300)),
        format!("https://user:pass@{}", "h".repeat(3000)),
        concat!(
            "https://gh",
            "p_abcdefghijklmnopqrstuvwxyz0123456789@github.com/o/r"
        )
        .to_owned(),
        "https://me@corp.example:hunter2@host/x".to_owned(),
    ] {
        let redacted = redact_string(&content);
        assert!(redacted.starts_with("[REDACTED_"), "{redacted}");
        assert!(!redacted.contains("pass"), "{redacted}");
        assert!(!redacted.contains("hunter2"), "{redacted}");
    }
}

#[test]
fn aws_secret_keys_in_json_and_yaml_are_redacted() {
    let secret = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
    for content in [
        format!("{{\"aws_secret_access_key\": \"{secret}\"}}"),
        format!("aws_secret_access_key: {secret}"),
    ] {
        assert!(!redact_string(&content).contains(secret), "{content}");
    }
}

#[test]
fn new_vendor_tokens_are_detected() {
    for content in [
        concat!("glp", "at-abcdefghijklmnopqrstu"),
        concat!("npm_", "abcdefghijklmnopqrstuvwxyz0123456789"),
        concat!("hf_a", "bcdefghijklmnopqrstuvwxyzABCDEFGH"),
        concat!(
            "SG.a",
            "bcdefghijklmnopqrstuv.abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQ"
        ),
        concat!("SKab", "cdef0123456789abcdef0123456789"),
        concat!(
            "https://hook",
            "s.slack.com/services/T00000000/B00000000/XXXXXXXXXXXXXXXX"
        ),
        concat!(
            "-----BEGIN PGP PRI",
            "VATE KEY BLOCK-----\nbody\n-----END PGP PRI",
            "VATE KEY BLOCK-----"
        ),
    ] {
        assert!(scan(content).found, "{content}");
        assert!(
            !is_safe_to_store(content, &StorePolicy::default()).safe,
            "{content}"
        );
    }
}

#[test]
fn an_unterminated_private_key_is_redacted() {
    let content = concat!(
        "data\n-----BEGIN RSA PRI",
        "VATE KEY-----\nMIIEpAIBAAKCAQEAtruncated"
    );
    assert_eq!(redact_string(content), "data\n[REDACTED_PEM_PRIVATE_KEY]");
}

#[test]
fn a_long_jwt_is_redacted_whole() {
    let content = format!(
        concat!("jwt eyJhbG", "ciOiJIUzI1NiJ9.eyJ{}.sig end"),
        "a".repeat(20_000)
    );
    assert_eq!(redact_string(&content), "jwt [REDACTED_JWT_TOKEN] end");
}

#[test]
fn no_break_spaces_do_not_break_an_assignment() {
    assert_eq!(
        redact_string("token\u{a0}=\u{a0}abc123"),
        "[REDACTED_GENERIC_TOKEN]"
    );
}

#[test]
fn ten_digit_numbers_are_accepted_phone_false_positives() {
    let result = scan("order 1700000000");
    assert!(
        result
            .matches
            .iter()
            .all(|m| m.pattern_id == "phone-number")
    );
    assert!(result.found);
    assert!(is_safe_to_store("order 1700000000", &StorePolicy::default()).safe);
}

#[test]
fn a_single_high_signal_key_assignment_is_unsafe_under_the_default_policy() {
    let policy = StorePolicy::default();
    for content in [
        r#"private_key: "abcd1234efgh5678""#,
        "signing_key=abcd1234efgh5678",
        "access_key=abcd1234efgh5678",
        "credential=abcd1234efgh5678",
    ] {
        let result = is_safe_to_store(content, &policy);
        assert!(!result.safe, "{content}");
        assert_eq!(result.matches.len(), 1, "{content}");
        assert_eq!(
            result.matches[0].pattern_id, "generic-secret-key-assignment",
            "{content}"
        );
        assert_eq!(result.matches[0].confidence, Confidence::High, "{content}");
    }
}

#[test]
fn benign_key_names_and_placeholders_stay_safe_under_the_default_policy() {
    let policy = StorePolicy::default();
    for content in [
        "private_key=<your-private-key>",
        "signing_key=${SIGNING_KEY}",
        "fetch(url, { credentials: 'include' })",
        "fetch(url, { credentials: 'same-origin' })",
        "access_key = config.access_key",
        "public_key=abcd1234efgh5678",
        "session_key=abcd1234efgh5678",
    ] {
        assert!(is_safe_to_store(content, &policy).safe, "{content}");
    }
}

#[test]
fn oversized_input_fails_closed_everywhere() {
    let oversized = "a".repeat(MAX_SCAN_INPUT_LENGTH + 1);
    assert!(scan(&oversized).oversized);
    assert!(!scan(&oversized).is_clean());
    assert!(contains_secret(&oversized));
    assert!(!is_safe_to_store(&oversized, &StorePolicy::default()).safe);
    assert_eq!(redact_string(&oversized), OVERSIZED_INPUT_MARKER);
    assert_eq!(
        redact_object_with(&json!([oversized]), &ScanOptions::default()),
        json!([OVERSIZED_INPUT_MARKER])
    );
}

#[test]
fn isolated_scanners_and_the_catalog_are_reachable() {
    assert!(built_in_patterns().iter().any(|p| p.id == "gitlab-token"));
    let scanner = create_secret_scanner([]).unwrap();
    assert!(scanner.contains_secret(concat!("AK", "IAABCDEFGHIJKLMNOP")));
    assert_eq!(
        scanner.redact_object(&json!({ "password": "x" })),
        json!({ "password": REDACTED_MARKER })
    );
}

/// A deterministic xorshift64 generator.
struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn arbitrary_unicode_never_panics() {
    let mut rng = XorShift(0x2545_F491_4F6C_DD1D);
    for _ in 0..2000 {
        let length = rng.next() % 64;
        let text: String = (0..length)
            .filter_map(|_| {
                // Bias towards ASCII but cover every plane, including combining marks.
                let raw = rng.next();
                let code = match raw % 4 {
                    0 => raw % 0x80,
                    1 => 0x80 + raw % 0x780,
                    2 => 0x300 + raw % 0x70,
                    _ => raw % 0x11_0000,
                };
                char::from_u32(u32::try_from(code).ok()?)
            })
            .collect();
        let _ = scan(&text);
        let _ = redact_string(&text);
        let _ = redact_object(&json!({ text.clone(): text.clone() }));
        let _ = is_sensitive_key_name(&text);
        let _ = contains_secret(&text);
    }
}

#[test]
fn contains_secret_with_honours_options_on_both_surfaces() {
    let scanner = SecretScanner::new();
    let mail = "mail jane@example.com";
    let no_mail = ScanOptions::default().with_excluded_pattern("email-address");
    assert!(contains_secret(mail));
    assert!(!contains_secret_with(mail, &no_mail));
    assert!(scanner.contains_secret(mail));
    assert!(!scanner.contains_secret_with(mail, &no_mail));

    // Fails closed on input over the per-call limit.
    let tiny = ScanOptions::default().with_max_input_length(3);
    assert!(contains_secret_with("plain text", &tiny));
    assert!(scanner.contains_secret_with("plain text", &tiny));

    // The assignment-value minimum applies (the compound-keyword pattern has none, so it is
    // excluded here).
    let long_values = ScanOptions::default()
        .with_min_assignment_value_length(8)
        .with_excluded_pattern("generic-compound-secret-keyword");
    assert!(contains_secret_with(
        "password=hunter2",
        &ScanOptions::default()
    ));
    assert!(!contains_secret_with("password=short", &long_values));

    // Additional patterns apply.
    let ticket = SecretPattern::new(
        "secrets-api-ticket-contains",
        SecretPatternClass::GenericSecret,
        "Ticket id",
        Confidence::Low,
        regex::Regex::new(r"TICKET-\d{4}").unwrap(),
    );
    let with_ticket = ScanOptions::default().with_additional_pattern(ticket);
    assert!(!contains_secret("see TICKET-1234"));
    assert!(contains_secret_with("see TICKET-1234", &with_ticket));
}

#[test]
fn omit_context_leaves_every_context_empty_and_keeps_locations() {
    let content = concat!("pre hunter2X sk", "-abcdefghijklmnopqrstuvwx post");
    let full = scan(content);
    let bare = scan_with(content, &ScanOptions::default().with_omit_context(true));
    assert!(!full.matches.is_empty());
    assert!(full.matches.iter().all(|m| !m.context.is_empty()));
    assert!(bare.matches.iter().all(|m| m.context.is_empty()));
    let locations = |r: &pawells_common::secrets::ScanResult| {
        r.matches
            .iter()
            .map(|m| m.location.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(locations(&full), locations(&bare));
    // The undetected neighbour `hunter2X` reaches the context only when it is kept.
    assert!(full.matches[0].context.contains("hunter2X"));
}

#[test]
fn the_built_in_catalog_is_healthy() {
    assert!(missing_built_in_patterns().is_empty());
}
