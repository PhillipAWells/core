//! Shared constants for the secret-detection engine.
//!
//! This module depends on nothing else in the crate, so every other module may import it.

/// Default maximum input length, in bytes of UTF-8, that scanning and redaction accept.
///
/// A call may change it with `ScanOptions::with_max_input_length`, up to
/// [`MAX_SCAN_INPUT_LENGTH_HARD`]. Input longer than the effective limit is never scanned: `scan` returns an empty result with `oversized` set,
/// `is_safe_to_store` reports it as not safe, and the redaction functions replace the whole string
/// with `OVERSIZED_INPUT_MARKER` (fail closed). The engine never truncates the matches it finds, so
/// redaction of in-bound input is complete.
pub const MAX_SCAN_INPUT_LENGTH: usize = 1_048_576;

/// Hard cap, in bytes of UTF-8, on the per-call scan length limit (16 MiB).
///
/// `ScanOptions::with_max_input_length` is clamped to this value, so input longer than it is
/// `oversized` (fail closed) whatever the request. The engine is linear in the input length, so the
/// cap bounds the work of one call.
pub const MAX_SCAN_INPUT_LENGTH_HARD: usize = 16_777_216;

/// Number of bytes (not characters) of surrounding content kept on each side of a match in
/// `SecretMatch::context`. The window is widened outward to the nearest character boundary.
pub(crate) const SECRET_CONTEXT_BYTES: usize = 10;

/// Regex source (not a compiled regex) matching compound, snake_case secret-shaped names such as
/// `client_secret`, `auth_token`, `secret_key` and `private_key`.
///
/// It is an optional `<word>_` prefix, one of `secret`/`token`/`key`/`password`/`credential`, and up
/// to three `_<word>` suffixes, all between word boundaries. A bare keyword matches too; at most one
/// prefix word is consumed (`my_big_key` does not match), while a multi-word suffix is
/// (`aws_secret_access_key`). The fragment is meant
/// to be embedded in larger patterns and must be compiled case-insensitively. It is the source of
/// the `generic-compound-secret-keyword` pattern; `is_sensitive_key_name` tokenizes key names
/// instead and does not embed it.
pub(crate) const COMPOUND_SECRET_KEYWORD_FRAGMENT: &str =
    r"\b(?:[a-z]+_)?(?:secret|token|key|password|credential)(?:_[a-z]+){0,3}\b";

#[cfg(test)]
mod tests {
    use regex::Regex;

    use super::*;
    use crate::secrets::types::Confidence;

    #[test]
    fn hard_cap_is_sixteen_mebibytes() {
        assert_eq!(MAX_SCAN_INPUT_LENGTH_HARD, 16 * 1_048_576);
    }

    #[test]
    fn max_scan_input_length_is_one_mebibyte() {
        assert_eq!(MAX_SCAN_INPUT_LENGTH, 1_048_576);
    }

    #[test]
    fn confidence_ranks_high_above_medium_above_low() {
        assert!(Confidence::High > Confidence::Medium);
        assert!(Confidence::Medium > Confidence::Low);
    }

    #[test]
    fn secret_context_bytes_is_ten() {
        assert_eq!(SECRET_CONTEXT_BYTES, 10);
    }

    #[test]
    fn fragment_is_valid_regex_source() {
        assert!(Regex::new(COMPOUND_SECRET_KEYWORD_FRAGMENT).is_ok());
    }

    #[test]
    fn fragment_matches_compound_names() {
        let regex = Regex::new(&format!("(?i){COMPOUND_SECRET_KEYWORD_FRAGMENT}")).unwrap();
        for candidate in [
            "client_secret",
            "auth_token",
            "secret_key",
            "api_secret",
            "oauth_token",
            "access_token",
            "refresh_token",
            "aws_secret_access_key",
            "secret_access_key_id",
        ] {
            assert!(regex.is_match(candidate), "{candidate}");
        }
    }

    #[test]
    fn fragment_matches_bare_keywords() {
        let regex = Regex::new(&format!("(?i){COMPOUND_SECRET_KEYWORD_FRAGMENT}")).unwrap();
        for candidate in ["secret", "token", "key", "password", "credential"] {
            assert!(regex.is_match(candidate), "{candidate}");
        }
    }

    #[test]
    fn fragment_is_embeddable_in_a_larger_pattern() {
        let embedded = Regex::new(&format!(
            r#"(?i)["']?({COMPOUND_SECRET_KEYWORD_FRAGMENT})["']?\s*[:=]\s*["']?[a-zA-Z0-9_-]{{8,}}["']?"#
        ))
        .unwrap();
        assert!(embedded.is_match(r#""client_secret": "abc123def456""#));
    }

    #[test]
    fn fragment_does_not_match_an_unrelated_word() {
        let regex = Regex::new(&format!("(?i)^{COMPOUND_SECRET_KEYWORD_FRAGMENT}$")).unwrap();
        assert!(!regex.is_match("username"));
    }
}
