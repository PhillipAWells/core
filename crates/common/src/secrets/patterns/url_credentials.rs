//! URL-embedded credential detection (`scheme://user:pass@host` and `scheme://<token>@host`).
//!
//! The single pattern is scheme-agnostic, so it also covers `postgres://`, `mysql://`,
//! `mongodb://` and `redis://` URLs. The scheme is a letter plus at most 20 more bytes (21 in
//! all); a longer scheme is not matched. The userinfo is either:
//!
//! - `user:password`, where the user may itself contain `@` (`me@corp.com:pw@host`; the match
//!   starts at the scheme whatever `@` the user holds) and the password runs to the last `@`
//!   before the next whitespace, or
//! - a userinfo with no `:` of at least 20 bytes (a token used as the user, as in
//!   `https://ghp_...@github.com`). A shorter colon-free userinfo (`ssh://git@github.com`) is an
//!   ordinary user name and is not matched.
//!
//! The match runs from the scheme through the credentials, host and any path, query or fragment,
//! up to the next whitespace, so the whole URL is redacted. No part is length-bounded: the `regex`
//! crate is linear-time and no quantifier is nested.

use super::regex_pattern;
use crate::secrets::types::{Confidence, SecretPattern, SecretPatternClass};

const URL_CREDENTIALS_SOURCE: &str =
    r"\b[a-z][a-z0-9+.-]{0,20}://(?:[^\s:/]+:[^\s@]+|[^\s:/@?#]{20,})@\S*";

/// The URL-credentials catalog entry (`url-embedded-credentials`).
pub(crate) fn patterns() -> Vec<SecretPattern> {
    [regex_pattern(
        "url-embedded-credentials",
        SecretPatternClass::Credential,
        "URL with embedded Basic-Auth credentials (scheme://user:pass@host)",
        Confidence::High,
        URL_CREDENTIALS_SOURCE,
        true,
    )
    .map(|p| p.with_prefilter("://"))]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::super::test_support::{assert_within_budget, is_match, matched_texts};
    use super::*;

    static PATTERNS: LazyLock<Vec<SecretPattern>> = LazyLock::new(patterns);

    fn pattern() -> &'static SecretPattern {
        &PATTERNS[0]
    }

    #[test]
    fn exports_exactly_one_scheme_agnostic_pattern() {
        assert_eq!(PATTERNS.len(), 1);
    }

    #[test]
    fn has_a_stable_id_and_metadata() {
        assert_eq!(pattern().id, "url-embedded-credentials");
        assert_eq!(pattern().class, SecretPatternClass::Credential);
        assert_eq!(pattern().confidence, Confidence::High);
    }

    #[test]
    fn matches_the_narrow_database_schemes() {
        for url in [
            "postgres://user:pass@host/db",
            "mysql://user:pass@host/db",
            "mongodb://user:pass@host/db",
            "redis://user:pass@host",
        ] {
            assert!(is_match(pattern(), url), "{url}");
        }
    }

    #[test]
    fn matches_schemes_outside_the_database_allowlist() {
        for url in ["https://user:pass@host/path", "ftp://user:pass@host"] {
            assert!(is_match(pattern(), url), "{url}");
        }
    }

    #[test]
    fn the_match_covers_the_whole_url() {
        let text = "see postgres://admin:hunter2@db.internal:5432/app now";
        assert_eq!(
            matched_texts(pattern(), text),
            ["postgres://admin:hunter2@db.internal:5432/app"]
        );
    }

    #[test]
    fn does_not_match_a_url_without_credentials() {
        assert!(!is_match(
            pattern(),
            "https://api.example.com/health?check=true"
        ));
    }

    #[test]
    fn does_not_match_a_bare_host_and_port() {
        assert!(!is_match(pattern(), "localhost:5432"));
    }

    #[test]
    fn user_and_password_lengths_are_not_bounded() {
        for (user, password) in [(256, 256), (257, 1), (1, 257), (4096, 4096)] {
            let url = format!(
                "postgres://{}:{}@host/db",
                "u".repeat(user),
                "p".repeat(password)
            );
            assert_eq!(
                matched_texts(pattern(), &url),
                [url.as_str()],
                "{user}/{password}"
            );
        }
    }

    #[test]
    fn the_tail_after_the_at_sign_is_not_bounded() {
        for tail in [2048, 2049, 10_000] {
            let url = format!("https://user:pass@{}", "h".repeat(tail));
            let text = format!("{url} next");
            assert_eq!(matched_texts(pattern(), &text), [url.as_str()], "{tail}");
        }
    }

    #[test]
    fn the_scheme_is_at_most_twenty_one_bytes() {
        let at_limit = format!("{}://user:pass@host", "s".repeat(21));
        assert_eq!(matched_texts(pattern(), &at_limit), [at_limit.as_str()]);

        let over_limit = format!("{}://user:pass@host", "s".repeat(22));
        assert!(!is_match(pattern(), &over_limit));
    }

    #[test]
    fn a_user_containing_an_at_sign_is_matched_from_the_scheme() {
        let text = "url https://me@corp.example:hunter2@host/x end";
        assert_eq!(
            matched_texts(pattern(), text),
            ["https://me@corp.example:hunter2@host/x"]
        );
    }

    #[test]
    fn a_long_userinfo_token_without_a_password_is_matched() {
        let text = concat!(
            "git clone https://ghp_",
            "abcdefghijklmnopqrstuvwxyz0123456789@github.com/o/r.git"
        );
        assert_eq!(
            matched_texts(pattern(), text),
            [concat!(
                "https://ghp_",
                "abcdefghijklmnopqrstuvwxyz0123456789@github.com/o/r.git"
            )]
        );
    }

    #[test]
    fn a_short_user_name_without_a_password_is_not_matched() {
        for url in [
            "ssh://git@github.com/o/r.git",
            "https://alice@example.com/",
            "https://user@host:8080/path",
        ] {
            assert!(!is_match(pattern(), url), "{url}");
        }
    }

    #[test]
    fn stays_within_budget_on_a_near_matching_prefix() {
        let input = format!("https://{}:{}", "a".repeat(50_000), "b".repeat(50_000));
        assert_within_budget("url-embedded-credentials", || {
            assert!(!is_match(pattern(), &input));
        });
    }
}
