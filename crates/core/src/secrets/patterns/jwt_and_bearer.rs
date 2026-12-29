//! JWT and `Bearer` HTTP-authorization-header token detection: `jwt-token` and `bearer-token`, both
//! high confidence.
//!
//! `jwt-token` is a hand-written scanner rather than a regex. A JWT is
//! `eyJ[a-zA-Z0-9_-]+\.eyJ[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+` where the header segment may not contain
//! another `eyJ`. That restriction (a lookahead, which the `regex` crate lacks) stops a start from
//! rescanning the text of every later start in a run like `eyJeyJeyJ...`: the header scan of a
//! start ends at the next `eyJ`, so header scans never overlap. A payload or signature run is
//! scanned by at most the start whose header precedes it and by the header scans of the `eyJ`s
//! inside it, which are disjoint, so the total cost stays linear. No segment is length-bounded, so
//! a long token is redacted whole.
//!
//! Two more JOSE shapes count as `jwt-token`: an unsigned JWT (`alg: none`), whose signature
//! segment is empty (`header.payload.`), and a JWE in compact form, five segments
//! `header.key.iv.ciphertext.tag` where the header starts with `eyJ`, the encrypted key may be
//! empty (direct encryption) and the other three are not. A JWE attempt scans at most four
//! segments after its header, so each run is scanned a bounded number of times and the scan stays
//! linear.
//!
//! `bearer-token` is covered by the earlier `generic-bearer-token` (`Bearer` plus any
//! non-whitespace run) and so is never the reported id while both are active; it exists so that
//! excluding `generic-bearer-token` by id still leaves `Bearer` values detected. Both carry the
//! plausibility validator `looks_like_bearer_token`, so prose such as `the bearer token is`
//! is not a match.

use std::ops::Range;

use super::{SEP, bearer_match_is_plausible, regex_pattern};
use crate::secrets::types::{Confidence, Matcher, SecretPattern, SecretPatternClass};

/// Start token of the header and payload segments: base64url for `{"`.
const START: &[u8] = b"eyJ";

/// `Bearer` followed by [`SEP`] whitespace and an RFC 6750 `b64token`: alphanumerics, `-`, `.`,
/// `_`, `~`, `+` and `/`, then any `=` padding. The unbounded quantifiers are disjoint and nothing
/// follows the padding, so matching is linear.
fn bearer_source() -> String {
    format!(r"Bearer(?:{SEP})+[a-zA-Z0-9._~+/-]+=*")
}

fn is_base64url(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'
}

fn starts_with_at(bytes: &[u8], at: usize, needle: &[u8]) -> bool {
    bytes.get(at..).is_some_and(|rest| rest.starts_with(needle))
}

/// End of the base64url run beginning at `from`. With `exclude_start`, the run also stops before
/// any `eyJ`.
fn segment_end(bytes: &[u8], from: usize, exclude_start: bool) -> usize {
    let mut end = from;
    loop {
        match bytes.get(end) {
            Some(&byte)
                if is_base64url(byte) && !(exclude_start && starts_with_at(bytes, end, START)) =>
            {
                end += 1;
            }
            _ => break,
        }
    }
    end
}

/// Matches a JWT or JWE beginning with the `eyJ` at `start`; returns the end of the match.
///
/// A greedy run is the only candidate for each segment: a shorter run would be followed by another
/// token byte rather than the required `.`, and the last segment has no terminator.
fn match_jwt_at(bytes: &[u8], start: usize) -> Option<usize> {
    let header_start = start + START.len();
    let header_end = segment_end(bytes, header_start, true);
    if header_end == header_start || bytes.get(header_end) != Some(&b'.') {
        return None;
    }
    let after_header = header_end + 1;
    match_jws_after_header(bytes, after_header)
        .or_else(|| match_jwe_after_header(bytes, after_header))
}

/// The payload and signature of a JWS: `eyJ...` payload, `.`, then a signature that is empty only
/// for an unsigned token (`alg: none`, `header.payload.`).
fn match_jws_after_header(bytes: &[u8], payload_marker: usize) -> Option<usize> {
    if !starts_with_at(bytes, payload_marker, START) {
        return None;
    }
    let payload_start = payload_marker + START.len();
    let payload_end = segment_end(bytes, payload_start, false);
    if payload_end == payload_start || bytes.get(payload_end) != Some(&b'.') {
        return None;
    }
    let signature_start = payload_end + 1;
    Some(segment_end(bytes, signature_start, false))
}

/// The four segments of a compact JWE after its header: encrypted key (may be empty), IV,
/// ciphertext and tag (each non-empty), separated by `.`.
fn match_jwe_after_header(bytes: &[u8], key_start: usize) -> Option<usize> {
    let key_end = segment_end(bytes, key_start, false);
    let mut end = key_end;
    for _ in 0..3 {
        if bytes.get(end) != Some(&b'.') {
            return None;
        }
        let segment_start = end + 1;
        end = segment_end(bytes, segment_start, false);
        if end == segment_start {
            return None;
        }
    }
    Some(end)
}

fn find_jwts(text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut from = 0;

    while let Some(offset) = text.get(from..).and_then(|rest| rest.find("eyJ")) {
        let start = from + offset;
        match match_jwt_at(bytes, start) {
            Some(end) => {
                found.push(start..end);
                from = end;
            }
            None => from = start + 1,
        }
    }
    found
}

/// The JWT and Bearer catalog entries, in catalog order: `jwt-token`, then `bearer-token`.
pub(crate) fn patterns() -> Vec<SecretPattern> {
    let jwt = SecretPattern::new(
        "jwt-token",
        SecretPatternClass::GenericSecret,
        "JWT token",
        Confidence::High,
        Matcher::custom(find_jwts),
    )
    .with_prefilter("eyj");
    let bearer = regex_pattern(
        "bearer-token",
        SecretPatternClass::Credential,
        "Bearer token",
        Confidence::High,
        &bearer_source(),
        true,
    )
    .map(|p| {
        p.with_prefilter("bearer")
            .with_validator(bearer_match_is_plausible)
    });

    std::iter::once(jwt).chain(bearer).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::super::test_support::{assert_within_budget, is_match, matched_texts, validates};
    use super::*;

    static PATTERNS: LazyLock<Vec<SecretPattern>> = LazyLock::new(patterns);

    const FAKE_JWT: &str = concat!(
        "eyJh",
        "bGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U"
    );

    fn jwt() -> &'static SecretPattern {
        &PATTERNS[0]
    }

    fn bearer() -> &'static SecretPattern {
        &PATTERNS[1]
    }

    /// Whether `bearer-token` reports `text`: a match its validator accepts.
    fn bearer_detects(text: &str) -> bool {
        matched_texts(bearer(), text)
            .into_iter()
            .any(|matched| validates(bearer(), matched))
    }

    #[test]
    fn exports_jwt_then_bearer() {
        let ids: Vec<&str> = PATTERNS.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["jwt-token", "bearer-token"]);
    }

    #[test]
    fn jwt_has_the_expected_metadata() {
        assert_eq!(jwt().class, SecretPatternClass::GenericSecret);
        assert_eq!(jwt().confidence, Confidence::High);
        assert_eq!(jwt().description, "JWT token");
    }

    #[test]
    fn jwt_matches_a_realistic_fake_token() {
        assert!(is_match(jwt(), FAKE_JWT));
        assert_eq!(matched_texts(jwt(), FAKE_JWT), [FAKE_JWT]);
    }

    #[test]
    fn jwt_does_not_match_a_dotted_string_that_is_not_jwt_shaped() {
        assert!(!is_match(jwt(), "not.a.jwt"));
    }

    #[test]
    fn jwt_requires_non_empty_header_and_payload() {
        assert!(!is_match(jwt(), "eyJ.eyJa.b"));
        assert!(!is_match(jwt(), "eyJa.eyJ.b"));
        assert!(!is_match(jwt(), "eyJa.xyz.b"));
        assert!(!is_match(jwt(), "eyJa.eyJb"));
        assert!(is_match(jwt(), "eyJa.eyJb.c"));
    }

    #[test]
    fn jwt_detects_an_unsigned_token_with_an_empty_signature() {
        let unsigned = "eyJhbGciOiJub25lIn0.eyJzdWIiOiIxMjM0In0.";
        assert_eq!(matched_texts(jwt(), &format!("t={unsigned} x")), [unsigned]);
        assert_eq!(matched_texts(jwt(), "eyJa.eyJb."), ["eyJa.eyJb."]);
    }

    #[test]
    fn jwt_detects_a_compact_jwe() {
        let jwe = "eyJhbGciOiJSU0EtT0FFUCJ9.OKOawDo13gRp2ojaHV7LFpZcgV7T6DVZKTyKOMTYUmKoTCVJRgckCL9kiMT03JGeipsEdY3mx_etLbbWSrFr05kLzcSr4qKAq7YN7e9jwQRb23nfa6c9d-StnImGyFDbSv04uVuxIp5Zms1gNxKKK2Da14B8S4rzVRltdYwam_lDp5XnZAYpQdb76FdIKLaVmqgfwX7XWRxv2322i-vDxRfqNzo_tETKzpVLzfiwQyeyPGLBIO56YJ7eObdv0je81860ppamavo35UgoRdbYaBcoh9QcfylQr66oc6vFWXRcZ_ZT2LawVCWTIy3brGPi6UklfCpIMfIjf7iGdXKHzg.48V1_ALb6US04U3b.5eym8TW_c8SuK0ltJ3rpYIzOeDQz7TALvtu6UG9oMo4vpzs9tX_EFShS8iB7j6jiSdiwkIr3ajwQzaBtQD_A.XFBoMYUZodetZdvTiFvSkQ";
        assert_eq!(matched_texts(jwt(), &format!("x {jwe} y")), [jwe]);
        // Direct encryption: an empty encrypted-key segment.
        assert_eq!(matched_texts(jwt(), "eyJa..iv.ct.tag"), ["eyJa..iv.ct.tag"]);
        // Too few segments, or an empty IV, ciphertext or tag, is not a JWE.
        for text in [
            "eyJa.k.iv.ct",
            "eyJa.k..ct.tag",
            "eyJa.k.iv..tag",
            "eyJa.k.iv.ct.",
        ] {
            assert!(!is_match(jwt(), text), "{text}");
        }
    }

    #[test]
    fn jwe_attempts_stay_linear() {
        let input = "eyJa.b.c.d!".repeat(50_000);
        let dotted = format!("eyJa.{}", "b.".repeat(200_000));
        assert_within_budget("jwe attempts", || {
            assert!(!is_match(jwt(), &input));
            let _ = jwt().matcher.find_all(&dotted);
        });
    }

    #[test]
    fn jwt_header_containing_a_start_token_is_matched_from_the_inner_occurrence() {
        assert_eq!(matched_texts(jwt(), "eyJeyJa.eyJb.c"), ["eyJa.eyJb.c"]);
        assert_eq!(matched_texts(jwt(), "eyJxeyJa.eyJb.c"), ["eyJa.eyJb.c"]);
    }

    #[test]
    fn jwt_segments_are_not_length_bounded() {
        for length in [16_384, 16_385, 100_000] {
            let long = "a".repeat(length);
            for token in [
                format!("eyJ{long}.eyJb.c"),
                format!("eyJa.eyJ{long}.c"),
                format!("eyJa.eyJb.{long}"),
            ] {
                let text = format!("x {token} y");
                assert_eq!(matched_texts(jwt(), &text), [token.as_str()], "{length}");
            }
        }
    }

    #[test]
    fn jwt_stays_linear_on_long_failing_payloads() {
        let input = format!("eyJa.eyJ{}", "b".repeat(1 << 20));
        let repeated = format!("eyJa.eyJ{}!", "b".repeat(1000)).repeat(1000);
        assert_within_budget("jwt long payload", || {
            assert!(!is_match(jwt(), &input));
            assert!(!is_match(jwt(), &repeated));
        });
    }

    #[test]
    fn jwt_stays_within_budget_on_a_non_terminating_run() {
        let input = format!("eyJ{}", "a".repeat(100_000));
        assert_within_budget("jwt run", || {
            assert!(!is_match(jwt(), &input));
        });
    }

    #[test]
    fn jwt_stays_linear_on_a_repeated_start_token() {
        let input = "eyJ".repeat(20_000);
        assert_within_budget("jwt repeated start", || {
            assert!(!is_match(jwt(), &input));
        });
    }

    #[test]
    fn jwt_stays_linear_on_a_repeated_start_token_after_a_dotted_prefix() {
        let input = format!("{}{}", "eyJa.".repeat(10_000), "eyJ".repeat(10_000));
        assert_within_budget("jwt dotted prefix", || {
            let _ = jwt().matcher.find_all(&input);
        });
    }

    #[test]
    fn jwt_detects_every_token_in_a_text_with_several() {
        let text = format!("a {FAKE_JWT} b {FAKE_JWT} c");
        assert_eq!(matched_texts(jwt(), &text), [FAKE_JWT, FAKE_JWT]);
    }

    #[test]
    fn jwt_handles_non_ascii_neighbours() {
        let text = format!("\u{e9}{FAKE_JWT}\u{e9}");
        assert_eq!(matched_texts(jwt(), &text), [FAKE_JWT]);
    }

    #[test]
    fn bearer_has_the_expected_metadata() {
        assert_eq!(bearer().class, SecretPatternClass::Credential);
        assert_eq!(bearer().confidence, Confidence::High);
        assert_eq!(bearer().description, "Bearer token");
    }

    #[test]
    fn bearer_matches_a_realistic_header_value() {
        assert!(is_match(
            bearer(),
            "Authorization: Bearer abc123.def456-ghi_JKL="
        ));
    }

    #[test]
    fn bearer_keyword_is_case_insensitive() {
        assert!(is_match(bearer(), "bearer sometoken123"));
    }

    #[test]
    fn bearer_rejects_prose_and_keeps_plausible_tokens() {
        for prose in [
            "the bearer token is required",
            "Bearer authentication is used",
            "use a bearer token.",
            "bearer scheme here",
        ] {
            assert!(!bearer_detects(prose), "{prose}");
        }
        for token in [
            "Bearer abc.def.ghi",
            "Bearer a1b2c3d4e5f6",
            "Bearer AbcdefGhijk",
        ] {
            assert!(bearer_detects(token), "{token}");
        }
    }

    #[test]
    fn bearer_token_class_is_the_rfc_6750_b64token() {
        let token = "Bearer mF_9.B5f-4.1JqM~ab+cd/ef==";
        assert_eq!(matched_texts(bearer(), token), [token]);
        assert!(bearer_detects(token));
        // Padding ends the token; `=` is not allowed inside it.
        assert_eq!(
            matched_texts(bearer(), "Bearer abc+def/ghi==jkl"),
            ["Bearer abc+def/ghi=="]
        );
    }

    #[test]
    fn bearer_does_not_match_the_bare_keyword() {
        assert!(!is_match(bearer(), "Bearer"));
    }

    #[test]
    fn bearer_stays_within_budget_on_many_short_candidates() {
        let input = "Bearer x ".repeat(1 << 17);
        assert_within_budget("bearer short repeats", || {
            assert!(!bearer_detects(&input));
        });
    }

    #[test]
    fn bearer_stays_within_budget_on_a_long_token() {
        let input = format!("Bearer {}", "a".repeat(200_000));
        assert_within_budget("bearer long token", || {
            assert!(is_match(bearer(), &input));
        });
    }
}
