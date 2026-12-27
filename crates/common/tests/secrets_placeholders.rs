#![cfg(feature = "secrets")]
//! Placeholder skipping (always on) and the opt-in minimum value length of the four generic
//! keyword-assignment patterns.

mod common;

use pawells_common::secrets::{
    Confidence, ScanOptions, StorePolicy, built_in_patterns, contains_secret, is_safe_to_store,
    redact_string, redact_string_with, scan, scan_with,
};

const FOUR: [(&str, &str); 4] = [
    ("generic-token", "token"),
    ("generic-api-key", "api_key"),
    ("generic-password", "password"),
    ("generic-secret", "secret"),
];

const PLACEHOLDERS: [&str; 14] = [
    "***",
    "********",
    "xxx",
    "xxxxxxxx",
    "XXXXXXXX",
    "<your-password>",
    "[PASSWORD]",
    "...",
    "${DB_PASSWORD}",
    "{{password}}",
    "changeme",
    "ChangeMe",
    "your-api-key-here",
    "YOUR_SECRET_HERE",
];

fn high_ids(text: &str) -> Vec<String> {
    scan(text)
        .matches
        .into_iter()
        .filter(|m| m.confidence == Confidence::High)
        .map(|m| m.pattern_id)
        .collect()
}

fn ids_with(text: &str, options: &ScanOptions) -> Vec<String> {
    scan_with(text, options)
        .matches
        .into_iter()
        .map(|m| m.pattern_id)
        .collect()
}

#[test]
fn placeholder_values_are_not_reported_by_any_high_pattern() {
    for (_, keyword) in FOUR {
        for placeholder in PLACEHOLDERS {
            for text in [
                format!("{keyword}={placeholder}"),
                format!("{keyword}: {placeholder}"),
                format!("{keyword}=\"{placeholder}\""),
                format!("{{\"{keyword}\": \"{placeholder}\"}}"),
            ] {
                assert!(high_ids(&text).is_empty(), "{text}: {:?}", high_ids(&text));
            }
        }
    }
}

#[test]
fn the_documented_placeholder_examples_are_not_reported() {
    for text in [
        "password=<your-password>",
        "password=[PASSWORD]",
        "password=xxxxxxxx",
        "password=********",
        "OPENAI_API_KEY=...",
    ] {
        assert!(high_ids(text).is_empty(), "{text}");
    }
}

#[test]
fn only_the_named_patterns_skip_placeholders_not_other_matches_in_the_text() {
    let text = "password=<x> token=abcdef12";
    assert_eq!(high_ids(text), ["generic-token"]);
}

#[test]
fn a_value_that_merely_starts_with_a_placeholder_is_reported() {
    for (id, keyword) in FOUR {
        for value in [
            "***abc12345",
            "xxxSecret1",
            "<a>bcdefgh",
            "changeme1",
            "...abc",
            "${A}b",
        ] {
            let text = format!("{keyword}={value}");
            assert!(high_ids(&text).contains(&id.to_string()), "{text}");
        }
    }
}

#[test]
fn a_template_span_is_a_placeholder_only_when_it_is_a_template_expression() {
    for (_, keyword) in FOUR {
        for value in [
            "{{password}}",
            "{{ secret }}",
            "{{ .Values.db.password }}",
            "{{ vault.token | trim }}",
            "{{env.API_KEY|default|upper}}",
        ] {
            // Quoted, because an unquoted value ends at the first space.
            let text = format!("{keyword}=\"{value}\"");
            assert!(high_ids(&text).is_empty(), "{text}: {:?}", high_ids(&text));
        }
    }
    for (id, keyword) in FOUR {
        for value in [
            "{{hunter2!x}}",
            "{{ a b }}",
            "{{p@ss}}",
            "{{x|}}",
            "{{.}}",
            "{{a..b}}",
        ] {
            let text = format!("{keyword}=\"{value}\"");
            assert!(high_ids(&text).contains(&id.to_string()), "{text}");
        }
    }
    assert!(!is_safe_to_store("password={{hunter2!x}}", &StorePolicy::default()).safe);
}

#[test]
fn credential_prose_and_code_values_are_not_high_signal() {
    for text in [
        "Failed to load credentials: Permission denied",
        "Invalid credentials: username or password incorrect",
        r#"access_key = settings["k"]"#,
        "credentials: abcd1234efgh",
        "private_key = Unavailable",
    ] {
        assert!(high_ids(text).is_empty(), "{text}: {:?}", high_ids(text));
        assert!(
            is_safe_to_store(text, &StorePolicy::default()).safe,
            "{text}"
        );
    }
    assert_eq!(
        redact_string("Failed to load credentials: Permission denied"),
        "Failed to load credentials: Permission denied"
    );
    for text in [
        "credentials=abcd1234efgh",
        r#"credentials: "abcd1234efgh""#,
        "access_key: abcd1234efgh",
    ] {
        assert!(
            high_ids(text).contains(&"generic-secret-key-assignment".to_string()),
            "{text}"
        );
    }
}

#[test]
fn short_real_values_are_still_detected_by_default() {
    assert_eq!(
        redact_string("password=hunter2"),
        "[REDACTED_GENERIC_PASSWORD]"
    );
    for (id, keyword) in FOUR {
        for value in ["hunter2", "abcdefgh", "a", "ab"] {
            let text = format!("{keyword}={value}");
            assert!(high_ids(&text).contains(&id.to_string()), "{text}");
            assert!(contains_secret(&text), "{text}");
        }
    }
}

#[test]
fn the_default_minimum_is_zero() {
    assert_eq!(ScanOptions::default().min_assignment_value_length, 0);
}

#[test]
fn the_minimum_applies_to_the_four_patterns_for_7_and_8_byte_values() {
    let options = ScanOptions::default().with_min_assignment_value_length(8);
    for (id, keyword) in FOUR {
        for text in [
            format!("{keyword}=hunter2"),
            format!("{keyword}: \"hunter2\""),
            format!("{keyword}='hunter2'"),
        ] {
            assert!(
                !ids_with(&text, &options).contains(&id.to_string()),
                "{text}"
            );
            assert!(
                ids_with(&text, &ScanOptions::default()).contains(&id.to_string()),
                "{text}"
            );
        }
        for text in [
            format!("{keyword}=hunter22"),
            format!("{keyword}: \"hunter22\""),
            format!("{keyword}='hunter22'"),
        ] {
            assert!(
                ids_with(&text, &options).contains(&id.to_string()),
                "{text}"
            );
        }
    }
}

#[test]
fn the_minimum_is_the_option_value_and_quotes_are_not_counted() {
    let options = ScanOptions::default().with_min_assignment_value_length(5);
    let high = |text: &str| -> Vec<String> {
        scan_with(text, &options)
            .matches
            .into_iter()
            .filter(|m| m.confidence == Confidence::High)
            .map(|m| m.pattern_id)
            .collect()
    };
    assert!(high("password=1234").is_empty());
    assert!(high("password=\"1234\"").is_empty());
    assert_eq!(high("password=12345"), ["generic-password"]);
    assert_eq!(high("password=\"12345\""), ["generic-password"]);
    assert_eq!(high("password=hunter2"), ["generic-password"]);
}

#[test]
fn the_minimum_does_not_touch_other_patterns() {
    let options = ScanOptions::default().with_min_assignment_value_length(64);
    assert!(
        !ids_with(
            concat!("gh", "p_abcdefghijklmnopqrstuvwxyz0123456789"),
            &options
        )
        .is_empty()
    );
    assert!(!ids_with("Authorization: Basic dXNlcjpwYXNzd29yZA==", &options).is_empty());
    assert!(!ids_with("Bearer abc.def.ghi", &options).is_empty());
    assert!(!ids_with("postgres://user:pw@db/x", &options).is_empty());
}

#[test]
fn the_minimum_reaches_redaction_and_the_medium_compound_pattern_honours_it() {
    let options = ScanOptions::default().with_min_assignment_value_length(8);
    // Below the minimum no pattern matches, so the value stays; the default still masks it.
    assert_eq!(
        redact_string_with("password=short", &options),
        "password=short"
    );
    assert_eq!(
        redact_string_with("password=hunter22", &options),
        "[REDACTED_GENERIC_PASSWORD]"
    );
}

#[test]
fn the_compound_pattern_honours_the_minimum_at_n_minus_1_and_n_bytes() {
    let compound = "generic-compound-secret-keyword".to_string();
    let options = ScanOptions::default().with_min_assignment_value_length(8);
    for template in ["session_key={}", "session_key: \"{}\"", "session_key='{}'"] {
        let short = template.replace("{}", "1234567");
        let exact = template.replace("{}", "12345678");
        assert!(!ids_with(&short, &options).contains(&compound), "{short}");
        assert!(
            ids_with(&short, &ScanOptions::default()).contains(&compound),
            "{short}"
        );
        // At n bytes the High key-assignment pattern may win the overlap, so only require a match.
        assert!(!ids_with(&exact, &options).is_empty(), "{exact}");
    }
}

#[test]
fn the_catalog_ids_and_order_are_unchanged() {
    let ids: Vec<String> = built_in_patterns().iter().map(|p| p.id.clone()).collect();
    let position = |id: &str| ids.iter().position(|i| i == id);
    let order: Vec<Option<usize>> = [
        "generic-token",
        "generic-api-key",
        "generic-password",
        "generic-secret",
        "generic-authorization",
        "generic-bearer-token",
        "generic-basic-auth-header",
        "generic-secret-key-assignment",
        "generic-compound-secret-keyword",
    ]
    .map(position)
    .to_vec();
    assert!(order.iter().all(Option::is_some));
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(order, sorted);
}

#[test]
fn a_mebibyte_of_placeholders_stays_within_budget() {
    let text = "password=*** token=xxx secret=<a> api_key=... ".repeat(20_000);
    let text = &text[..text.len().min(1_000_000)];
    for options in [
        ScanOptions::default(),
        ScanOptions::default().with_min_assignment_value_length(8),
    ] {
        let ids = common::within_budget("a mebibyte of placeholders", || ids_with(text, &options));
        assert!(
            ids.iter().all(|id| !id.starts_with("generic-pass")),
            "{ids:?}"
        );
    }
}
