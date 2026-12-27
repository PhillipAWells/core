//! Generic, delimiter-bound secret-value detection: patterns that require the value to be quoted or
//! to follow an `=` assignment rather than merely follow a recognized keyword.
//!
//! - `generic-env-var-secret`:
//!   `[A-Z_]{3,40}_(SECRET|KEY|TOKEN|PASSWORD|PASSWD|PWD|PASSPHRASE|CREDENTIAL)=<8+ non-space>`.
//! - `generic-api-key-quoted`: quoted `"api_key": "..."`-shaped pairs (also `apikey`, `api_secret`).
//! - `generic-password-quoted`: quoted `"password": "..."`-shaped pairs (also `passwd`, `pwd`,
//!   `passphrase`).
//! - `generic-password-unquoted`: bare `password=...` (also `passwd`, `pwd`, `passphrase`), excluding
//!   values that are wholly a placeholder mask (`***`, `<...>`, `[...]`, `xxx`).
//! - `generic-oauth-token`: quoted `"access_token"` / `"refresh_token"` / `"oauth_token"` pairs.
//!
//! Ids must stay globally unique across pattern files for `ScanOptions::exclude_pattern_ids` to
//! work, which is why the quoted API-key entry is `generic-api-key-quoted` (the bare
//! `generic-api-key` id belongs to `generic_keyword`). Separator whitespace ([`SEP`]) and the quoted
//! values are bounded; the bare value tails are unbounded so a long value is redacted whole.
//!
//! The quoted entries overlap the high-confidence `generic_keyword` assignments
//! (`generic-api-key`, `generic-password`, `generic-token`), which win the overlap, so these medium
//! ids are rarely the reported id. They are kept so that excluding a generic-keyword id still leaves
//! the quoted shapes detected.

use std::ops::Range;

use regex::bytes::Regex;

use super::{SEP, bytes_regex, regex_pattern};
use crate::secrets::types::{Confidence, Matcher, SecretPattern, SecretPatternClass};

const ENV_VAR_SECRET_SOURCE: &str = r"\b[A-Z_]{3,40}_(?:SECRET|KEY|TOKEN|PASSWORD|PASSWD|PWD|PASSPHRASE|PASSCODE|PASS|PW|CREDENTIAL)=\S{8,}";

fn api_key_quoted_source() -> String {
    format!(
        r#"['"](?:api[_-]?key|apikey|api[_-]?secret)['"](?:{SEP}){{0,10}}[:=](?:{SEP}){{0,10}}['"][a-zA-Z0-9_-]{{20,256}}['"]"#
    )
}

fn password_quoted_source() -> String {
    format!(
        r#"['"](?:password|passwd|pwd|passphrase|passcode|pass|pw)['"](?:{SEP}){{0,10}}[:=](?:{SEP}){{0,10}}['"][^'"]{{8,256}}['"]"#
    )
}

/// The `password = ` prefix of an unquoted assignment: the keyword, optional [`SEP`] whitespace,
/// `=`, optional whitespace. The value that follows is measured by [`value_length`] and placeholder
/// values are excluded by [`is_placeholder`], both in [`find_unquoted_passwords`], because the
/// `regex` crate has no lookahead.
fn password_prefix_source() -> String {
    format!(
        r"(?:password|passwd|pwd|passphrase|passcode|\bpass\b|\bpw\b)(?:{SEP}){{0,10}}=(?:{SEP}){{0,10}}"
    )
}

/// Fewest bytes a value needs to be reported as a password.
const PASSWORD_VALUE_MIN: usize = 8;

fn oauth_token_source() -> String {
    format!(
        r#"['"](?:access_token|refresh_token|oauth_token)['"](?:{SEP}){{0,10}}[:=](?:{SEP}){{0,10}}['"][a-zA-Z0-9_.-]{{20,256}}['"]"#
    )
}

/// Longest `[^>]` / `[^\]]` run allowed between the delimiters of a `<...>` / `[...]` placeholder.
const PLACEHOLDER_DELIMITED_MAX: usize = 100;

/// The regex `\s` set: space, tab, line feed, vertical tab, form feed, carriage return.
fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// Length of the value at the start of `rest`: the run of bytes that are neither whitespace nor `&`.
fn value_length(rest: &[u8]) -> usize {
    rest.iter()
        .take_while(|&&byte| !is_space(byte) && byte != b'&')
        .count()
}

/// `value` is `<open>`, then 1 to 100 bytes that are not `<close>`, then `<close>`, and nothing else.
fn is_delimited(value: &[u8], open: u8, close: u8) -> bool {
    let (Some((&first, rest)), Some(&last)) = (value.split_first(), value.last()) else {
        return false;
    };
    let inner = rest.get(..rest.len().saturating_sub(1)).unwrap_or_default();
    first == open
        && last == close
        && value.len() >= 3
        && inner.len() <= PLACEHOLDER_DELIMITED_MAX
        && !inner.contains(&close)
        && is_placeholder_words(inner)
}

/// Whether the text inside `<...>` or `[...]` reads as placeholder words (`your-password`,
/// `REDACTED`, `api key`): ASCII letters with `_`, `-`, `.` or space between them, no digit and
/// a single letter case. A mixed-case or digit-bearing value (`[realSecret]`, `<hunter2>`) looks
/// like a real secret in brackets and is not a placeholder, so it stays detected.
fn is_placeholder_words(inner: &[u8]) -> bool {
    let allowed = inner
        .iter()
        .all(|&byte| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'-' | b'.' | b' '));
    let has_letter = inner.iter().any(u8::is_ascii_alphabetic);
    let lower = inner.iter().any(u8::is_ascii_lowercase);
    let upper = inner.iter().any(u8::is_ascii_uppercase);
    allowed && has_letter && !(lower && upper)
}

/// Whether the whole of `value` is a placeholder rather than a real password: three or more `*`,
/// three or more `x`/`X`, or a single `<...>` or `[...]` span of single-case placeholder words
/// (see [`is_placeholder_words`]). A real password that merely starts with such a mask
/// (`***abc12345`, `xxxSecret1`, `<a>bcdefgh`) or a bracketed value that looks like a secret
/// (`[realSecret]`, `<s3cret-pass>`) is not a placeholder.
pub(super) fn is_placeholder(value: &[u8]) -> bool {
    (value.len() >= 3 && value.iter().all(|&byte| byte == b'*'))
        || (value.len() >= 3 && value.iter().all(|byte| byte.eq_ignore_ascii_case(&b'x')))
        || is_delimited(value, b'<', b'>')
        || is_delimited(value, b'[', b']')
}

/// Finds `password = <value>` assignments whose value is at least 8 bytes and not wholly a
/// placeholder.
///
/// Only the short prefix is found by the regex; the value is then measured and tested directly. A
/// rejected candidate resumes the search at its value start. That is still linear: a rejected value
/// is either shorter than 8 bytes, a run of `*` or `x` (which cannot contain another prefix), or a
/// delimited span of at most 102 bytes, so the search never rescans more than a bounded amount.
fn find_unquoted_passwords(prefix: &Regex, text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut position = 0;

    while let Some(candidate) = prefix.find_at(bytes, position) {
        let value_start = candidate.end();
        let rest = bytes.get(value_start..).unwrap_or_default();
        let length = value_length(rest);
        let value = rest.get(..length).unwrap_or_default();

        if length >= PASSWORD_VALUE_MIN && !is_placeholder(value) {
            let end = value_start + length;
            found.push(candidate.start()..end);
            position = end;
        } else {
            position = value_start;
        }
    }
    found
}

/// Generic secret catalog entries, in order: `generic-env-var-secret`, `generic-api-key-quoted`,
/// `generic-password-quoted`, `generic-password-unquoted`, `generic-oauth-token`.
pub(crate) fn patterns() -> Vec<SecretPattern> {
    let password_unquoted = bytes_regex(&password_prefix_source(), true).map(|regex| {
        SecretPattern::new(
            "generic-password-unquoted",
            SecretPatternClass::Credential,
            "Password in URL or config",
            Confidence::Low,
            Matcher::custom(move |text| find_unquoted_passwords(&regex, text)),
        )
        .with_prefilter("pass|pw")
    });

    [
        regex_pattern(
            "generic-env-var-secret",
            SecretPatternClass::GenericSecret,
            "Generic secret in environment variable format",
            Confidence::Medium,
            ENV_VAR_SECRET_SOURCE,
            false,
        )
        .map(|p| {
            p.with_prefilter(
                "_(?:secret|key|token|password|passwd|pwd|passphrase|passcode|pass|pw|credential)=",
            )
        }),
        regex_pattern(
            "generic-api-key-quoted",
            SecretPatternClass::GenericSecret,
            "Generic API key",
            Confidence::Medium,
            &api_key_quoted_source(),
            true,
        )
        .map(|p| p.with_prefilter("api")),
        regex_pattern(
            "generic-password-quoted",
            SecretPatternClass::Credential,
            "Password in assignment",
            Confidence::Medium,
            &password_quoted_source(),
            true,
        )
        .map(|p| p.with_prefilter("pass|pw")),
        password_unquoted,
        regex_pattern(
            "generic-oauth-token",
            SecretPatternClass::GenericSecret,
            "OAuth token",
            Confidence::Medium,
            &oauth_token_source(),
            true,
        )
        .map(|p| p.with_prefilter("_token")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::super::test_support::{assert_within_budget, find, is_match, matched_texts};
    use super::*;

    static PATTERNS: LazyLock<Vec<SecretPattern>> = LazyLock::new(patterns);

    fn pattern(id: &str) -> &'static SecretPattern {
        find(&PATTERNS, id)
    }

    #[test]
    fn exports_exactly_five_patterns_with_unique_kebab_case_ids() {
        assert_eq!(PATTERNS.len(), 5);
        let ids: Vec<&str> = PATTERNS.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "generic-env-var-secret",
                "generic-api-key-quoted",
                "generic-password-quoted",
                "generic-password-unquoted",
                "generic-oauth-token",
            ]
        );
    }

    #[test]
    fn env_var_secret_has_the_expected_metadata() {
        let p = pattern("generic-env-var-secret");
        assert_eq!(p.class, SecretPatternClass::GenericSecret);
        assert_eq!(p.confidence, Confidence::Medium);
    }

    #[test]
    fn env_var_secret_matches_an_env_var_shaped_assignment() {
        assert!(is_match(
            pattern("generic-env-var-secret"),
            "DATABASE_SECRET=abc12345xyz"
        ));
    }

    #[test]
    fn env_var_secret_rejects_an_assignment_without_a_keyword() {
        assert!(!is_match(
            pattern("generic-env-var-secret"),
            "DATABASE_HOST=localhost"
        ));
    }

    #[test]
    fn env_var_secret_stays_within_budget_on_a_near_matching_prefix() {
        let input = format!("{}SECRET", "A_".repeat(100_000));
        assert_within_budget("generic-env-var-secret", || {
            assert!(!is_match(pattern("generic-env-var-secret"), &input));
        });
    }

    #[test]
    fn api_key_quoted_has_the_expected_metadata() {
        let p = pattern("generic-api-key-quoted");
        assert_eq!(p.class, SecretPatternClass::GenericSecret);
        assert_eq!(p.confidence, Confidence::Medium);
    }

    #[test]
    fn api_key_quoted_matches_a_quoted_json_field() {
        assert!(is_match(
            pattern("generic-api-key-quoted"),
            r#""api_key": "abcdefghij1234567890""#
        ));
    }

    #[test]
    fn api_key_quoted_rejects_a_too_short_value() {
        assert!(!is_match(
            pattern("generic-api-key-quoted"),
            r#""api_key": "short""#
        ));
    }

    #[test]
    fn api_key_quoted_stays_within_budget_on_an_unterminated_value() {
        let input = format!(r#""api_key": "{}"#, "a".repeat(200_000));
        assert_within_budget("generic-api-key-quoted", || {
            assert!(!is_match(pattern("generic-api-key-quoted"), &input));
        });
    }

    #[test]
    fn password_quoted_has_the_expected_metadata() {
        let p = pattern("generic-password-quoted");
        assert_eq!(p.class, SecretPatternClass::Credential);
        assert_eq!(p.confidence, Confidence::Medium);
    }

    #[test]
    fn password_quoted_matches_a_quoted_json_field() {
        assert!(is_match(
            pattern("generic-password-quoted"),
            r#""password": "supersecret123""#
        ));
    }

    #[test]
    fn password_quoted_rejects_a_too_short_value() {
        assert!(!is_match(
            pattern("generic-password-quoted"),
            r#""password": "short1""#
        ));
    }

    #[test]
    fn password_quoted_stays_within_budget_on_an_unterminated_value() {
        let input = format!(r#""password": "{}"#, "a".repeat(200_000));
        assert_within_budget("generic-password-quoted", || {
            assert!(!is_match(pattern("generic-password-quoted"), &input));
        });
    }

    #[test]
    fn password_unquoted_has_the_expected_metadata() {
        let p = pattern("generic-password-unquoted");
        assert_eq!(p.class, SecretPatternClass::Credential);
        assert_eq!(p.confidence, Confidence::Low);
    }

    #[test]
    fn password_unquoted_matches_an_unquoted_assignment() {
        assert_eq!(
            matched_texts(
                pattern("generic-password-unquoted"),
                "password=mySecretPass123"
            ),
            ["password=mySecretPass123"]
        );
    }

    #[test]
    fn password_unquoted_stops_at_whitespace_and_ampersand() {
        let p = pattern("generic-password-unquoted");
        assert_eq!(
            matched_texts(p, "url?password=mySecretPass123&user=a"),
            ["password=mySecretPass123"]
        );
        assert_eq!(
            matched_texts(p, "Password = mySecretPass123 next"),
            ["Password = mySecretPass123"]
        );
    }

    #[test]
    fn password_unquoted_rejects_placeholder_values() {
        let p = pattern("generic-password-unquoted");
        for content in [
            "password=********",
            "password=<your-password-here>",
            "password=[redacted-value]",
            "password=xxxxxxxxxx",
            "password=XxXxXxXxXx",
            "password=<your-password>&user=a",
        ] {
            assert!(!is_match(p, content), "{content}");
        }
    }

    #[test]
    fn password_unquoted_accepts_look_alike_values() {
        let p = pattern("generic-password-unquoted");
        for content in [
            "password=**abcdefghij",
            "password=xxabcdefghij",
            "password=<abcdefghij",
            "password=[abcdefghij",
            "password=***abcdefghij",
            "password=XXXabcdefgh",
            "password=xxxSecret1",
            "password=<a>bcdefghij",
            "password=[a]bcdefghij",
        ] {
            assert!(is_match(p, content), "{content}");
        }
    }

    #[test]
    fn password_unquoted_judges_the_whole_value_not_its_prefix() {
        // The value runs to whitespace or `&`, so it is `***password=realvalue123`: not a placeholder.
        assert_eq!(
            matched_texts(
                pattern("generic-password-unquoted"),
                "password=***password=realvalue123"
            ),
            ["password=***password=realvalue123"]
        );
        assert_eq!(
            matched_texts(
                pattern("generic-password-unquoted"),
                "password=*** password=realvalue123"
            ),
            ["password=realvalue123"]
        );
    }

    #[test]
    fn password_unquoted_stays_within_budget_on_a_long_masked_run() {
        let input = format!("password={}", "*".repeat(200_000));
        assert_within_budget("generic-password-unquoted", || {
            assert!(!is_match(pattern("generic-password-unquoted"), &input));
        });
    }

    #[test]
    fn password_unquoted_stays_within_budget_on_repeated_placeholders() {
        let input = "password=***".repeat(20_000);
        let spaced = "password=*** ".repeat(20_000);
        assert_within_budget("generic-password-unquoted repeated", || {
            // Without whitespace the run is one value, which is not wholly a placeholder.
            assert_eq!(
                matched_texts(pattern("generic-password-unquoted"), &input),
                [input.as_str()]
            );
            assert!(!is_match(pattern("generic-password-unquoted"), &spaced));
        });
    }

    #[test]
    fn password_unquoted_covers_the_password_synonyms() {
        let p = pattern("generic-password-unquoted");
        for content in [
            "passwd=hunter2hunter2",
            "PWD=hunter2hunter2",
            "pwd = hunter2hunter2",
            "passphrase=correct-horse",
            "DB_PASSWD=hunter2hunter2",
        ] {
            assert_eq!(matched_texts(p, content).len(), 1, "{content}");
        }
        assert_eq!(
            matched_texts(p, "UID=svc;PWD=hunter2hunter2;"),
            ["PWD=hunter2hunter2;"]
        );
    }

    #[test]
    fn passcode_pass_and_pw_are_covered_by_the_unquoted_quoted_and_env_patterns() {
        let unquoted = pattern("generic-password-unquoted");
        let quoted = pattern("generic-password-quoted");
        let env = pattern("generic-env-var-secret");
        for content in [
            "passcode=hunter2hunter2",
            "pass=hunter2hunter2",
            "pw = hunter2hunter2",
        ] {
            assert_eq!(matched_texts(unquoted, content).len(), 1, "{content}");
        }
        for content in [
            r#""passcode": "hunter2hunter2""#,
            r#""pass": "hunter2hunter2""#,
            r#""pw": "hunter2hunter2""#,
        ] {
            assert!(is_match(quoted, content), "{content}");
        }
        for content in [
            "APP_DB_PASSCODE=hunter2hunter2",
            "APP_DB_PASS=hunter2hunter2",
            "APP_DB_PW=hunter2hunter2",
        ] {
            assert_eq!(matched_texts(env, content), [content], "{content}");
        }
    }

    #[test]
    fn passcode_pass_and_pw_do_not_match_inside_longer_words() {
        let unquoted = pattern("generic-password-unquoted");
        let quoted = pattern("generic-password-quoted");
        for content in [
            "bypass=hunter2hunter2",
            "compass=hunter2hunter2",
            "pwm=hunter2hunter2",
            "pass_through=hunter2hunter2",
            "passes=hunter2hunter2",
        ] {
            assert!(!is_match(unquoted, content), "{content}");
        }
        assert!(!is_match(quoted, r#""bypass": "hunter2hunter2""#));
        assert!(!is_match(
            pattern("generic-env-var-secret"),
            "APP_DB_PASSES=hunter2hunter2"
        ));
    }

    #[test]
    fn password_unquoted_skips_placeholders_for_every_synonym() {
        let p = pattern("generic-password-unquoted");
        for content in [
            "pwd=********",
            "passwd=<your-password>",
            "passphrase=[redacted-value]",
            "PWD=xxxxxxxxxx",
        ] {
            assert!(!is_match(p, content), "{content}");
        }
    }

    #[test]
    fn password_unquoted_rejects_short_values_and_unrelated_words() {
        let p = pattern("generic-password-unquoted");
        for content in [
            "password=1234567",
            "pwd=short",
            "password_hash=abcdefghij",
            "pwdump=abcdefghijkl",
            "password: abcdefghij",
            "password = ",
        ] {
            assert!(!is_match(p, content), "{content}");
        }
    }

    #[test]
    fn password_unquoted_values_are_not_truncated() {
        let long = "a".repeat(3000);
        let content = format!("password={long}");
        assert_eq!(
            matched_texts(pattern("generic-password-unquoted"), &content),
            [content.as_str()]
        );
    }

    #[test]
    fn password_unquoted_stays_within_budget_on_a_mebibyte_of_placeholders() {
        let p = pattern("generic-password-unquoted");
        for unit in [
            "password=*** ",
            "password=<x> ",
            "password=xxx ",
            "pwd=[x] ",
            "password=******** ",
        ] {
            let input = unit.repeat(1_048_576 / unit.len());
            assert_within_budget(unit, || {
                assert!(!is_match(p, &input), "{unit}");
            });
        }
        for unit in ["password=***", "password=<x>"] {
            let input = unit.repeat(1_048_576 / unit.len());
            assert_within_budget(unit, || {
                assert_eq!(matched_texts(p, &input).len(), 1, "{unit}");
            });
        }
    }

    #[test]
    fn password_unquoted_stays_within_budget_on_a_mebibyte_value() {
        let input = format!("password={}", "a".repeat(1_048_000));
        assert_within_budget("password mebibyte value", || {
            assert_eq!(
                matched_texts(pattern("generic-password-unquoted"), &input),
                [input.as_str()]
            );
        });
    }

    #[test]
    fn password_unquoted_finds_a_real_value_after_many_placeholders() {
        let input = format!("{}password=realvalue123", "password=*** ".repeat(50_000));
        assert_within_budget("placeholders then a real value", || {
            assert_eq!(
                matched_texts(pattern("generic-password-unquoted"), &input),
                ["password=realvalue123"]
            );
        });
    }

    #[test]
    fn env_var_secret_covers_the_password_synonyms() {
        let p = pattern("generic-env-var-secret");
        for content in [
            "APP_DB_PASSWD=hunter2hunter2",
            "MYSQL_PWD=hunter2hunter2",
            "GPG_PASSPHRASE=correct-horse",
            "APP_DB_PASSWORD=hunter2hunter2",
        ] {
            assert_eq!(matched_texts(p, content), [content], "{content}");
        }
        for content in ["APP_DB_PWDS=hunter2hunter2", "APP_PWD=short"] {
            assert!(!is_match(p, content), "{content}");
        }
    }

    #[test]
    fn env_var_secret_values_are_not_truncated() {
        let content = format!("APP_API_KEY={}", "a".repeat(3000));
        assert_eq!(
            matched_texts(pattern("generic-env-var-secret"), &content),
            [content.as_str()]
        );
    }

    #[test]
    fn oauth_token_has_the_expected_metadata() {
        let p = pattern("generic-oauth-token");
        assert_eq!(p.class, SecretPatternClass::GenericSecret);
        assert_eq!(p.confidence, Confidence::Medium);
    }

    #[test]
    fn oauth_token_matches_a_quoted_json_field() {
        assert!(is_match(
            pattern("generic-oauth-token"),
            r#""access_token": "abcdefghij1234567890""#
        ));
    }

    #[test]
    fn oauth_token_rejects_a_too_short_value() {
        assert!(!is_match(
            pattern("generic-oauth-token"),
            r#""access_token": "short""#
        ));
    }

    #[test]
    fn oauth_token_stays_within_budget_on_an_unterminated_value() {
        let input = format!(r#""access_token": "{}"#, "a".repeat(200_000));
        assert_within_budget("generic-oauth-token", || {
            assert!(!is_match(pattern("generic-oauth-token"), &input));
        });
    }
}
