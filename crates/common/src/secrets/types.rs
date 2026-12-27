//! Data types shared across the crate: pattern definitions, matches, scan results and store policy.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use regex::Regex;
use regex::bytes::Regex as BytesRegex;

use crate::secrets::constants::{MAX_SCAN_INPUT_LENGTH, MAX_SCAN_INPUT_LENGTH_HARD};

/// Coarse classification of a detection pattern, used for policy differentiation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SecretPatternClass {
    /// A login or auth secret: `user:pass@host`, an auth header, a generic password.
    Credential,
    /// A specific third-party API key or token format (OpenAI, AWS, GitHub, ...).
    VendorKey,
    /// A secret-shaped value not tied to a vendor: an env-var assignment, a JWT, a PEM key.
    GenericSecret,
    /// Personally identifiable information that is not itself a credential.
    Pii,
}

impl SecretPatternClass {
    /// The kebab-case name of the class (`credential`, `vendor-key`, ...).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Credential => "credential",
            Self::VendorKey => "vendor-key",
            Self::GenericSecret => "generic-secret",
            Self::Pii => "pii",
        }
    }
}

/// How confident a bare match is a true positive. Ordered `Low < Medium < High`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Confidence {
    /// Likely noisy; informational only under the default policy.
    Low,
    /// Plausible secret; blocks storage only in numbers under the default policy.
    Medium,
    /// Strongly secret-shaped; blocks storage under the default policy.
    High,
}

impl Confidence {
    /// The lowercase name of the level (`low`, `medium`, `high`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Optional post-match verification: receives the matched text, returns `false` to discard it.
pub type Validator = Arc<dyn Fn(&str) -> bool + Send + Sync>;

type CustomMatcherFn = dyn Fn(&str) -> Vec<Range<usize>> + Send + Sync;

/// How a pattern finds candidate spans in text.
///
/// Every variant yields non-overlapping, left-to-right byte ranges. The engine snaps each range
/// outward to UTF-8 character boundaries and drops empty or out-of-range ranges, so a matcher
/// built on `regex::bytes` cannot make scanning panic.
#[derive(Clone)]
#[non_exhaustive]
pub enum Matcher {
    /// A `regex::Regex` over the `str`.
    Text(Regex),
    /// A `regex::bytes::Regex` over the UTF-8 bytes (allows ASCII-only classes such as `(?-u:\w)`).
    Bytes(BytesRegex),
    /// A hand-written scanner, for shapes a regex cannot express in linear time.
    Custom(Arc<CustomMatcherFn>),
}

impl Matcher {
    /// Wraps a function returning the non-overlapping byte ranges of every match in the text.
    #[must_use]
    pub fn custom<F>(find_all: F) -> Self
    where
        F: Fn(&str) -> Vec<Range<usize>> + Send + Sync + 'static,
    {
        Self::Custom(Arc::new(find_all))
    }

    /// Returns the byte range of every match in `text`, in ascending order.
    #[must_use]
    pub fn find_all(&self, text: &str) -> Vec<Range<usize>> {
        self.ranges(text).collect()
    }

    /// The byte range of every match in `text`, in ascending order, found lazily: the regex
    /// variants search for the next match only when asked, so a caller that stops early does no
    /// further work and nothing is collected. A [`Matcher::Custom`] function still returns its
    /// whole list at once.
    pub(crate) fn ranges<'t>(&'t self, text: &'t str) -> MatchRanges<'t> {
        match self {
            Self::Text(regex) => MatchRanges::Text(regex.find_iter(text)),
            Self::Bytes(regex) => MatchRanges::Bytes(regex.find_iter(text.as_bytes())),
            Self::Custom(find_all) => MatchRanges::Custom(find_all(text).into_iter()),
        }
    }
}

/// The lazy match iterator of [`Matcher::ranges`].
pub(crate) enum MatchRanges<'t> {
    Text(regex::Matches<'t, 't>),
    Bytes(regex::bytes::Matches<'t, 't>),
    Custom(std::vec::IntoIter<Range<usize>>),
}

impl Iterator for MatchRanges<'_> {
    type Item = Range<usize>;

    fn next(&mut self) -> Option<Range<usize>> {
        match self {
            Self::Text(matches) => matches.next().map(|m| m.range()),
            Self::Bytes(matches) => matches.next().map(|m| m.range()),
            Self::Custom(ranges) => ranges.next(),
        }
    }
}

impl fmt::Debug for Matcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(regex) => f.debug_tuple("Text").field(&regex.as_str()).finish(),
            Self::Bytes(regex) => f.debug_tuple("Bytes").field(&regex.as_str()).finish(),
            Self::Custom(_) => f.write_str("Custom(..)"),
        }
    }
}

impl Matcher {
    /// Whether `self` and `other` are the same matcher: the same regex source for the regex
    /// variants, the same function for [`Matcher::Custom`].
    pub(crate) fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => a.as_str() == b.as_str(),
            (Self::Bytes(a), Self::Bytes(b)) => a.as_str() == b.as_str(),
            (Self::Custom(a), Self::Custom(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// A cheap necessary condition for a built-in pattern: the pattern can only match content in which
/// entry `index` of the catalog's prefilter set matches.
///
/// It keeps a clone of the matcher it was written for. When the pattern's public `matcher` field is
/// replaced, [`Prefilter::applies_to`] is false and the pattern always runs (fail closed).
#[derive(Clone)]
pub(crate) struct Prefilter {
    /// Regex source of the condition, compiled into the catalog's `RegexSet`.
    pub(crate) source: &'static str,
    /// Index of `source` in the catalog's `RegexSet`.
    pub(crate) index: usize,
    /// The matcher the condition was written for.
    matcher: Matcher,
}

impl Prefilter {
    /// Whether this prefilter still describes `pattern`'s matcher.
    pub(crate) fn applies_to(&self, pattern: &SecretPattern) -> bool {
        self.matcher.same_as(&pattern.matcher)
    }
}

impl From<Regex> for Matcher {
    fn from(regex: Regex) -> Self {
        Self::Text(regex)
    }
}

impl From<BytesRegex> for Matcher {
    fn from(regex: BytesRegex) -> Self {
        Self::Bytes(regex)
    }
}

/// One registrable secret-detection rule: a matcher plus the metadata a scan result and a policy
/// decision need.
///
/// Ids are plain kebab-case strings, unique across a registry; they are the collision key for
/// registration and the key used by [`ScanOptions::exclude_pattern_ids`].
#[derive(Clone)]
#[non_exhaustive]
pub struct SecretPattern {
    /// Stable identifier for this pattern.
    pub id: String,
    /// Coarse policy-facing classification.
    pub class: SecretPatternClass,
    /// Human-readable description, surfaced in matches and block reasons.
    pub description: String,
    /// Confidence of a bare match, absent any validator.
    pub confidence: Confidence,
    /// Finds candidate spans.
    pub matcher: Matcher,
    /// Optional false-positive filter applied to each candidate's text.
    pub validate: Option<Validator>,
    /// Built-in patterns only: a necessary condition checked once per scan for the whole catalog.
    pub(crate) prefilter: Option<Prefilter>,
    /// Built-in keyword-assignment patterns only: extracts the value of a matched assignment, so
    /// the placeholder rule and `ScanOptions::min_assignment_value_length` can measure it.
    pub(crate) assignment_value: Option<fn(&str) -> &str>,
}

impl SecretPattern {
    /// Creates a pattern without a validator.
    pub fn new(
        id: impl Into<String>,
        class: SecretPatternClass,
        description: impl Into<String>,
        confidence: Confidence,
        matcher: impl Into<Matcher>,
    ) -> Self {
        Self {
            id: id.into(),
            class,
            description: description.into(),
            confidence,
            matcher: matcher.into(),
            validate: None,
            prefilter: None,
            assignment_value: None,
        }
    }

    /// Attaches a prefilter condition (a regex source that must match wherever the pattern can).
    /// The index into the catalog's set is assigned by `patterns::built_in`.
    pub(crate) fn with_prefilter(mut self, source: &'static str) -> Self {
        self.prefilter = Some(Prefilter {
            source,
            index: usize::MAX,
            matcher: self.matcher.clone(),
        });
        self
    }

    /// Marks the pattern as a keyword assignment whose value `extract` returns from a match.
    pub(crate) fn with_assignment_value(mut self, extract: fn(&str) -> &str) -> Self {
        self.assignment_value = Some(extract);
        self
    }

    /// Attaches a validator; a candidate for which it returns `false` is discarded.
    #[must_use]
    pub fn with_validator<F>(mut self, validate: F) -> Self
    where
        F: Fn(&str) -> bool + Send + Sync + 'static,
    {
        self.validate = Some(Arc::new(validate));
        self
    }
}

impl fmt::Debug for SecretPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretPattern")
            .field("id", &self.id)
            .field("class", &self.class)
            .field("description", &self.description)
            .field("confidence", &self.confidence)
            .field("matcher", &self.matcher)
            .field("validate", &self.validate.is_some())
            .finish()
    }
}

/// One located, redacted match produced by a scan.
///
/// The matched text is never stored: only offsets and a redacted excerpt are exposed, so logging a
/// match cannot leak the secret it describes. The offsets do reveal where the secret is and how
/// many bytes long it is (`location.len()`); treat a match as sensitive metadata if the length of a
/// secret matters.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SecretMatch {
    /// The id of the pattern that produced this match.
    pub pattern_id: String,
    /// Copied from the pattern.
    pub class: SecretPatternClass,
    /// Copied from the pattern.
    pub description: String,
    /// Copied from the pattern.
    pub confidence: Confidence,
    /// Byte offsets of the match in the scanned content (`end` exclusive). The range length is the
    /// exact length of the matched secret in bytes.
    pub location: Range<usize>,
    /// Excerpt formatted `...<before>[REDACTED]<after>...`; every detected span inside the excerpt
    /// window is masked, so the excerpt never carries a neighbouring secret that was detected.
    ///
    /// Treat it as sensitive: text next to a secret that no pattern detected (a password split by
    /// a space, an unknown key format) is copied verbatim. Set
    /// [`ScanOptions::with_omit_context`] to leave it empty when matches are logged or stored.
    pub context: String,
}

/// Per-call tuning for scanning, applied on top of the active registry for that call only.
///
/// Build it from `ScanOptions::default()` with the `with_*` methods or by assigning the fields.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ScanOptions {
    /// Pattern ids to skip for this call. Applied after `additional_patterns`.
    pub exclude_pattern_ids: Vec<String>,
    /// Extra patterns to layer on for this call, without registering them.
    pub additional_patterns: Vec<SecretPattern>,
    /// Per-call confidence overrides as `(pattern id, confidence)`, in insertion order with at most
    /// one entry per id. The engine applies an override to the matched pattern's confidence before
    /// overlap resolution and before any [`StorePolicy`] threshold; an id that names no active
    /// pattern is ignored. Prefer [`ScanOptions::with_confidence`].
    pub confidence_overrides: Vec<(String, Confidence)>,
    /// Per-call scan length limit in bytes; `None` means the default
    /// [`MAX_SCAN_INPUT_LENGTH`]. Input longer than the effective limit (see
    /// [`ScanOptions::effective_max_input_length`]) is not scanned and fails closed. Prefer
    /// [`ScanOptions::with_max_input_length`].
    pub max_input_length: Option<usize>,
    /// Fewest bytes the value of a generic keyword assignment (`generic-token`, `generic-api-key`,
    /// `generic-password`, `generic-secret`, `generic-secret-key-assignment`) must have to be
    /// reported; the quotes of a quoted value
    /// are not counted. Default 0: no minimum. Prefer
    /// [`ScanOptions::with_min_assignment_value_length`].
    pub min_assignment_value_length: usize,
    /// Leave [`SecretMatch::context`] empty for this call, so no surrounding content is copied
    /// into the result. Default `false`. Prefer [`ScanOptions::with_omit_context`].
    pub omit_context: bool,
}

/// The result of a scan: every non-overlapping match, highest confidence kept per overlap.
///
/// Gate on [`ScanResult::is_clean`], not on `found` alone: an oversized input is not scanned, so
/// it has `found: false` yet is never clean.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScanResult {
    /// `true` if and only if `matches` is non-empty. `false` for an oversized input, which was not
    /// scanned; use [`ScanResult::is_clean`] to decide whether the input is free of secrets.
    pub found: bool,
    /// Matches sorted by ascending `location.start`.
    pub matches: Vec<SecretMatch>,
    /// `true` only when the input exceeded the effective scan limit (by default
    /// `MAX_SCAN_INPUT_LENGTH`) and was not scanned: "unscanned, unsafe".
    /// [`ScanResult::is_clean`] is `false` for such a result.
    pub oversized: bool,
}

impl ScanResult {
    /// Whether the scanned input is free of secrets: no match was found and the input was not
    /// oversized (`!found && !oversized`, which also means `matches` is empty). This is the gate
    /// to use before storing, logging or forwarding the input; an oversized input is never clean,
    /// because it was not scanned (fail closed).
    ///
    /// `ScanResult::default()` is clean: it describes an empty scan of an in-bound input.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_common::secrets::{ScanOptions, scan, scan_with};
    ///
    /// assert!(scan("hello world").is_clean());
    /// assert!(!scan("password=hunter2").is_clean());
    ///
    /// // An oversized input is not scanned: nothing is found, yet it is not clean.
    /// let oversized = scan_with("hello world", &ScanOptions::default().with_max_input_length(4));
    /// assert!(!oversized.found);
    /// assert!(oversized.oversized);
    /// assert!(!oversized.is_clean());
    /// ```
    #[must_use]
    pub const fn is_clean(&self) -> bool {
        !self.found && !self.oversized
    }
}

/// Thresholds for the block/allow decision. A caller decision, not a property of the patterns.
///
/// Build it from `StorePolicy::default()` with the `with_*` methods or by assigning the fields.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct StorePolicy {
    /// Any match at or above this confidence blocks storage. Default: `Confidence::High`.
    pub block_confidence_at_or_above: Option<Confidence>,
    /// This many medium-confidence matches also block storage. Default: 3. A value of 0 is treated
    /// as 1 (fail closed); it never disables the check.
    pub block_on_medium_confidence_count: Option<usize>,
}

/// The outcome of a store-safety decision.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct StoreSafetyResult {
    /// Whether the content is safe to store under the applied policy.
    pub safe: bool,
    /// Explanation built from match descriptions only; never contains context or raw content.
    /// `None` when there were no matches.
    pub reason: Option<String>,
    /// The matches that caused `safe` to be `false`; empty when safe. A subset of `scan.matches`.
    pub matches: Vec<SecretMatch>,
    /// The scan the decision was computed from.
    pub scan: ScanResult,
}

impl ScanOptions {
    /// Adds `pattern_id` to [`ScanOptions::exclude_pattern_ids`].
    #[must_use]
    pub fn with_excluded_pattern(mut self, pattern_id: impl Into<String>) -> Self {
        self.exclude_pattern_ids.push(pattern_id.into());
        self
    }

    /// Adds `pattern` to [`ScanOptions::additional_patterns`].
    #[must_use]
    pub fn with_additional_pattern(mut self, pattern: SecretPattern) -> Self {
        self.additional_patterns.push(pattern);
        self
    }

    /// Overrides the confidence of the pattern `pattern_id` for this call only.
    ///
    /// The override replaces the pattern's own confidence before overlap resolution and before a
    /// [`StorePolicy`] threshold is applied, in `scan_with`, `is_safe_to_store_with`,
    /// `redact_string_with`, `redact_object_with` and the matching [`SecretScanner`] methods. A
    /// second override of the same id replaces the first. An id that names no pattern is ignored;
    /// `SecretScanner::check_options` reports it.
    ///
    /// [`SecretScanner`]: crate::secrets::SecretScanner
    #[must_use]
    pub fn with_confidence(
        mut self,
        pattern_id: impl Into<String>,
        confidence: Confidence,
    ) -> Self {
        let pattern_id = pattern_id.into();
        match self
            .confidence_overrides
            .iter_mut()
            .find(|(id, _)| *id == pattern_id)
        {
            Some(entry) => entry.1 = confidence,
            None => self.confidence_overrides.push((pattern_id, confidence)),
        }
        self
    }

    /// Sets the scan length limit of this call to `limit` bytes, capped at
    /// [`MAX_SCAN_INPUT_LENGTH_HARD`] (16 MiB).
    ///
    /// The default is [`MAX_SCAN_INPUT_LENGTH`] (1 MiB). A caller may raise the limit to scan
    /// larger input, or lower it (0 included, which makes every non-empty input oversized).
    /// Input longer than the effective limit is not scanned and fails closed (`oversized`), in
    /// every scan, store-safety and redaction function that takes options.
    #[must_use]
    pub const fn with_max_input_length(mut self, limit: usize) -> Self {
        self.max_input_length = Some(limit);
        self
    }

    /// Sets [`ScanOptions::min_assignment_value_length`]: the generic keyword-assignment patterns
    /// (`generic-token`, `generic-api-key`, `generic-password`, `generic-secret`,
    /// `generic-secret-key-assignment`) ignore a value shorter than `length` bytes (quotes not counted) for this call only.
    ///
    /// The default is 0, so `password=hunter2` is detected. Callers that prefer fewer false
    /// positives on short values (for example `password=short`) opt in, typically with 8. Other
    /// patterns, including `generic-password-unquoted` (own minimum of 8) and custom patterns, are
    /// not affected.
    #[must_use]
    pub const fn with_min_assignment_value_length(mut self, length: usize) -> Self {
        self.min_assignment_value_length = length;
        self
    }

    /// Sets [`ScanOptions::omit_context`]: with `true`, every [`SecretMatch::context`] of this
    /// call is empty. Use it when matches are logged or persisted, since the excerpt can carry
    /// undetected sensitive text next to a match.
    #[must_use]
    pub const fn with_omit_context(mut self, omit: bool) -> Self {
        self.omit_context = omit;
        self
    }

    /// The scan length limit in effect: the requested limit capped at
    /// [`MAX_SCAN_INPUT_LENGTH_HARD`], or [`MAX_SCAN_INPUT_LENGTH`] when none was requested.
    #[must_use]
    pub const fn effective_max_input_length(&self) -> usize {
        match self.max_input_length {
            Some(limit) if limit < MAX_SCAN_INPUT_LENGTH_HARD => limit,
            Some(_) => MAX_SCAN_INPUT_LENGTH_HARD,
            None => MAX_SCAN_INPUT_LENGTH,
        }
    }
}

impl StorePolicy {
    /// Sets [`StorePolicy::block_confidence_at_or_above`].
    #[must_use]
    pub const fn with_block_confidence_at_or_above(mut self, confidence: Confidence) -> Self {
        self.block_confidence_at_or_above = Some(confidence);
        self
    }

    /// Sets [`StorePolicy::block_on_medium_confidence_count`] (0 is treated as 1).
    #[must_use]
    pub const fn with_block_on_medium_confidence_count(mut self, count: usize) -> Self {
        self.block_on_medium_confidence_count = Some(count);
        self
    }
}
