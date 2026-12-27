//! The built-in pattern catalog, one module per category.
//!
//! Built-in regexes are compiled as `regex::bytes::Regex` with Unicode mode off: `\b`, `\s`, `\d`
//! and `(?i)` are ASCII-only, negated classes such as `[^\s]` cover all non-ASCII bytes, and every
//! `{n,m}` bound counts bytes. Counted repetition over single-byte classes keeps the compiled
//! automata small, which a Unicode `[^\s]{1,2048}` would not. The engine snaps match ends to
//! character boundaries. Separator whitespace is written with [`SEP`], which adds U+00A0 and U+3000
//! to the ASCII `\s` set.
//!
//! Shapes a regex cannot scan in linear time (`jwt-token`, `pem-private-key`,
//! `generic-password-unquoted`) use [`Matcher::custom`].
//!
//! Every built-in pattern carries a prefilter: a small regex that must match wherever the pattern
//! can. [`built_in`] numbers them and [`prefilter_set`] compiles them into one `RegexSet`, so a scan
//! makes one pass to learn which patterns can match at all and runs only those.

use regex::bytes::{RegexBuilder, RegexSet, RegexSetBuilder};

use crate::secrets::types::{Confidence, Matcher, SecretPattern, SecretPatternClass};

pub(crate) mod generic_keyword;
pub(crate) mod generic_secret;
pub(crate) mod jwt_and_bearer;
pub(crate) mod pii;
pub(crate) mod private_key;
pub(crate) mod url_credentials;
pub(crate) mod vendor_keys;

/// Compiled-program size limit for the large bounded repetitions in the catalog.
const REGEX_SIZE_LIMIT: usize = 64 * 1024 * 1024;

/// Lazy-DFA cache limit; counted repetitions create many DFA states.
const REGEX_DFA_SIZE_LIMIT: usize = 16 * 1024 * 1024;

/// One separator whitespace character for a built-in regex: the ASCII `\s` set, U+00A0
/// (no-break space) or U+3000 (ideographic space), as raw UTF-8 bytes. Use it as `(?:SEP)` with a
/// bound, as in `format!("(?:{SEP}){{0,20}}")`.
pub(crate) const SEP: &str = r"\s|\xC2\xA0|\xE3\x80\x80";

/// Minimum byte length at which a `Bearer` token is plausible on length alone.
const BEARER_LONG_TOKEN_LEN: usize = 20;

/// Minimum byte length of a `Bearer` token that also has a digit or an interior upper-case letter.
const BEARER_MIXED_TOKEN_LEN: usize = 8;

/// Whether `token` (the run after `Bearer` and its separator) looks like a credential rather than a
/// prose word: at least 20 bytes; or at least 8 bytes with an ASCII digit or an ASCII upper-case
/// letter at any index but the first; or at least two dots and no empty dot-separated segment.
pub(crate) fn looks_like_bearer_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.len() >= BEARER_LONG_TOKEN_LEN {
        return true;
    }
    if bytes.len() >= BEARER_MIXED_TOKEN_LEN
        && (bytes.iter().any(u8::is_ascii_digit)
            || bytes.iter().skip(1).any(u8::is_ascii_uppercase))
    {
        return true;
    }
    token.matches('.').count() >= 2 && token.split('.').all(|segment| !segment.is_empty())
}

/// Validator of the two `Bearer` patterns: `matched` is `Bearer`, separator whitespace and the
/// token; the token is checked with [`looks_like_bearer_token`].
pub(crate) fn bearer_match_is_plausible(matched: &str) -> bool {
    let token = matched.get(BEARER_KEYWORD_LEN..).map(|rest| {
        rest.trim_start_matches(|c: char| {
            c.is_ascii_whitespace() || matches!(c, '\x0B' | '\u{A0}' | '\u{3000}')
        })
    });
    token.is_some_and(looks_like_bearer_token)
}

/// Length of the ASCII keyword `Bearer`.
const BEARER_KEYWORD_LEN: usize = 6;

/// The id of every built-in pattern, in catalog order. A built-in whose regex failed to compile is
/// missing from [`built_in`]; [`missing_built_ins`] compares the two.
pub(crate) const BUILT_IN_IDS: [&str; 38] = [
    "generic-token",
    "generic-api-key",
    "generic-password",
    "generic-secret",
    "generic-authorization",
    "generic-bearer-token",
    "generic-basic-auth-header",
    "generic-secret-key-assignment",
    "generic-compound-secret-keyword",
    "url-embedded-credentials",
    "openai-key",
    "stripe-key",
    "github-token",
    "slack-token",
    "aws-access-key",
    "aws-secret-access-key",
    "gcp-service-account-credentials",
    "azure-connection-string",
    "aws-sts-temporary-key",
    "gcp-firebase-api-key",
    "gitlab-token",
    "npm-token",
    "huggingface-token",
    "sendgrid-key",
    "twilio-key",
    "slack-webhook-url",
    "jwt-token",
    "bearer-token",
    "pem-private-key",
    "us-ssn",
    "email-address",
    "phone-number",
    "credit-card-number",
    "generic-env-var-secret",
    "generic-api-key-quoted",
    "generic-password-quoted",
    "generic-password-unquoted",
    "generic-oauth-token",
];

/// The ids of [`BUILT_IN_IDS`] that are absent from `catalog`, in catalog order.
pub(crate) fn missing_built_ins(catalog: &[SecretPattern]) -> Vec<&'static str> {
    BUILT_IN_IDS
        .iter()
        .copied()
        .filter(|id| !catalog.iter().any(|pattern| pattern.id == *id))
        .collect()
}

/// Compiles a built-in regex as an ASCII-mode byte regex. `None` means the source is invalid: a
/// programmer error that fails `built_in_catalog_is_complete` in the tests. The library never
/// panics on it; the pattern is then absent from the catalog and reported by
/// [`missing_built_in_patterns`](crate::secrets::missing_built_in_patterns).
pub(crate) fn bytes_regex(source: &str, case_insensitive: bool) -> Option<regex::bytes::Regex> {
    let compiled = RegexBuilder::new(source)
        .unicode(false)
        .case_insensitive(case_insensitive)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_DFA_SIZE_LIMIT)
        .build();
    compiled.ok()
}

/// Builds a catalog pattern from regex `source`, or `None` if the source does not compile.
pub(crate) fn regex_pattern(
    id: &str,
    class: SecretPatternClass,
    description: &str,
    confidence: Confidence,
    source: &str,
    case_insensitive: bool,
) -> Option<SecretPattern> {
    let regex = bytes_regex(source, case_insensitive)?;
    Some(SecretPattern::new(
        id,
        class,
        description,
        confidence,
        Matcher::Bytes(regex),
    ))
}

/// The full catalog in category order: generic-keyword, url-credentials, vendor-keys,
/// jwt-and-bearer, private-key, pii, generic-secret. Each pattern's prefilter gets its index in
/// [`prefilter_set`].
pub(crate) fn built_in() -> Vec<SecretPattern> {
    let mut all = Vec::new();
    all.extend(generic_keyword::patterns());
    all.extend(url_credentials::patterns());
    all.extend(vendor_keys::patterns());
    all.extend(jwt_and_bearer::patterns());
    all.extend(private_key::patterns());
    all.extend(pii::patterns());
    all.extend(generic_secret::patterns());

    for (index, prefilter) in all
        .iter_mut()
        .filter_map(|p| p.prefilter.as_mut())
        .enumerate()
    {
        prefilter.index = index;
    }
    all
}

/// Compiles the prefilters of `catalog` (as numbered by [`built_in`]) into one case-insensitive
/// `RegexSet`. `None` if it does not compile, in which case every pattern runs (fail closed).
pub(crate) fn prefilter_set(catalog: &[SecretPattern]) -> Option<RegexSet> {
    let sources: Vec<&str> = catalog
        .iter()
        .filter_map(|pattern| pattern.prefilter.as_ref().map(|p| p.source))
        .collect();
    let compiled = RegexSetBuilder::new(sources)
        .unicode(false)
        .case_insensitive(true)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_DFA_SIZE_LIMIT)
        .build();
    compiled.ok()
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::ops::Range;
    use std::time::{Duration, Instant};

    use crate::secrets::types::SecretPattern;

    // The integration tests mirror this budget and its scaling in `tests/common/mod.rs`; keep the
    // two in step.

    /// Base wall-clock budget for an adversarial-input match. The `regex` crate is linear-time, so
    /// this guards against pathological (quadratic or worse) slowdowns rather than measuring speed:
    /// a quadratic scan of a mebibyte takes hours, so the budget can be generous enough for an
    /// unoptimized build on a loaded machine. Scale it with [`TIME_BUDGET_SCALE_ENV`].
    pub const REDOS_BUDGET: Duration = Duration::from_secs(60);

    /// Environment variable holding a positive integer that multiplies every wall-clock budget in
    /// the tests, for very slow machines (for example under an instrumenting profiler).
    pub const TIME_BUDGET_SCALE_ENV: &str = "PAWELLS_COMMON_TIME_BUDGET_SCALE";

    /// `base` multiplied by the [`TIME_BUDGET_SCALE_ENV`] factor (default 1).
    pub fn scaled_budget(base: Duration) -> Duration {
        let scale = std::env::var(TIME_BUDGET_SCALE_ENV)
            .ok()
            .and_then(|value| value.trim().parse::<u32>().ok())
            .filter(|&scale| scale > 0)
            .unwrap_or(1);
        base.saturating_mul(scale)
    }

    pub fn find<'a>(patterns: &'a [SecretPattern], id: &str) -> &'a SecretPattern {
        patterns
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| panic!("no pattern with id {id:?}"))
    }

    pub fn ranges(pattern: &SecretPattern, text: &str) -> Vec<Range<usize>> {
        pattern.matcher.find_all(text)
    }

    pub fn is_match(pattern: &SecretPattern, text: &str) -> bool {
        !ranges(pattern, text).is_empty()
    }

    pub fn matched_texts<'a>(pattern: &SecretPattern, text: &'a str) -> Vec<&'a str> {
        ranges(pattern, text)
            .into_iter()
            .filter_map(|range| text.get(range))
            .collect()
    }

    pub fn validates(pattern: &SecretPattern, text: &str) -> bool {
        pattern
            .validate
            .as_ref()
            .is_some_and(|validate| validate(text))
    }

    /// Runs `body` and asserts it finished within the scaled [`REDOS_BUDGET`].
    pub fn assert_within_budget(label: &str, body: impl FnOnce()) {
        let budget = scaled_budget(REDOS_BUDGET);
        let started = Instant::now();
        body();
        let elapsed = started.elapsed();
        assert!(
            elapsed < budget,
            "{label} took {elapsed:?}, budget {budget:?}"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn is_kebab_case(id: &str) -> bool {
        !id.is_empty()
            && id.split('-').all(|part| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
    }

    /// Every built-in regex compiles: a source that failed would be absent from the list.
    #[test]
    fn built_in_catalog_is_complete() {
        let catalog = built_in();
        let ids: Vec<&str> = catalog.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, BUILT_IN_IDS);
        assert!(missing_built_ins(&catalog).is_empty());
    }

    #[test]
    fn missing_built_ins_reports_dropped_patterns_in_order() {
        let catalog: Vec<SecretPattern> = built_in()
            .into_iter()
            .filter(|p| p.id != "openai-key" && p.id != "us-ssn")
            .collect();
        assert_eq!(missing_built_ins(&catalog), ["openai-key", "us-ssn"]);
        assert!(bytes_regex("(unclosed", false).is_none());
    }

    /// Every built-in carries a prefilter, numbered in catalog order, and the set compiles.
    #[test]
    fn every_built_in_has_a_numbered_prefilter_and_the_set_compiles() {
        let catalog = built_in();
        for (index, pattern) in catalog.iter().enumerate() {
            let prefilter = pattern
                .prefilter
                .as_ref()
                .unwrap_or_else(|| panic!("{}", pattern.id));
            assert_eq!(prefilter.index, index, "{}", pattern.id);
            assert!(prefilter.applies_to(pattern), "{}", pattern.id);
        }
        let set = prefilter_set(&catalog).unwrap();
        assert_eq!(set.len(), catalog.len());
    }

    #[test]
    fn separators_accept_no_break_and_ideographic_spaces() {
        let catalog = built_in();
        let find = |id: &str| catalog.iter().find(|p| p.id == id).unwrap();
        for text in [
            "token\u{a0}=\u{a0}abc123",
            "token\u{3000}:\u{3000}abc123",
            "Bearer\u{a0}abc123",
            "Authorization:\u{a0}Basic\u{a0}dXNlcjpwYXNz",
            "password\u{3000}=\u{3000}hunter2hunter2",
        ] {
            let matched = catalog
                .iter()
                .any(|pattern| !pattern.matcher.find_all(text).is_empty());
            assert!(matched, "{text:?}");
        }
        assert!(
            !find("generic-token")
                .matcher
                .find_all("token\u{a0}=\u{a0}abc")
                .is_empty()
        );
        assert!(
            !find("generic-password-unquoted")
                .matcher
                .find_all("password\u{3000}=\u{3000}hunter2hunter2")
                .is_empty()
        );
    }

    #[test]
    fn bearer_token_plausibility_rule() {
        for plausible in [
            "abcdefghijklmnopqrst",
            "a1b2c3d4e5f6",
            "AbcdefGhijk",
            "abcdefg1",
            "abc.def.ghi",
            "a.b.c",
        ] {
            assert!(looks_like_bearer_token(plausible), "{plausible}");
        }
        for implausible in [
            "",
            "token",
            "token.",
            "authentication",
            "Authentication",
            "abcdefg",
            "a1b2c3d",
            "a..b",
            "a.b.",
            "a.b",
            ".a.b",
        ] {
            assert!(!looks_like_bearer_token(implausible), "{implausible}");
        }
    }

    #[test]
    fn bearer_match_validator_extracts_the_token_after_the_separator() {
        assert!(bearer_match_is_plausible("Bearer a1b2c3d4e5f6"));
        assert!(bearer_match_is_plausible(
            "bEaReR \u{a0}\u{3000}\t a1b2c3d4"
        ));
        assert!(!bearer_match_is_plausible("Bearer token"));
        assert!(!bearer_match_is_plausible("Bearer"));
    }

    #[test]
    fn built_in_ids_are_unique() {
        let ids: Vec<String> = built_in().into_iter().map(|p| p.id).collect();
        let unique: HashSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
    }

    #[test]
    fn built_in_ids_are_non_empty_kebab_case() {
        for pattern in built_in() {
            assert!(is_kebab_case(&pattern.id), "pattern id {:?}", pattern.id);
        }
    }

    #[test]
    fn every_built_in_pattern_has_a_description() {
        for pattern in built_in() {
            assert!(!pattern.description.is_empty(), "{}", pattern.id);
        }
    }
}
