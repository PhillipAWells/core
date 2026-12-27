//! The composition root: the pattern registries and the only code path that runs a pattern.
//!
//! Every module-level function and every [`SecretScanner`] funnels through [`resolve`], so the
//! matching and overlap-deduplication algorithm exists exactly once. The default registry is
//! process-wide and thread-safe; scanners own independent registries.
//!
//! A call first prepares its patterns once ([`Prepared`]): one registry snapshot, the per-call
//! additions, exclusions and confidence overrides, and per pattern the prefilter index and
//! redaction placeholder that were computed when it entered the registry. Before any pattern runs
//! on a text, one pass of the catalog's prefilter `RegexSet` decides which built-in patterns can
//! match it at all ([`Prepared::active`]); only those run. Custom patterns, and built-ins whose
//! matcher was replaced, always run.

use std::borrow::Cow;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use regex::bytes::RegexSet;
use serde_json::Value;

use crate::secrets::constants::SECRET_CONTEXT_BYTES;
use crate::secrets::errors::SecretsError;
use crate::secrets::patterns;
use crate::secrets::policy::apply_store_policy_owned;
use crate::secrets::redact::{
    MAX_REDACTION_DEPTH, REDACTED_MARKER, RedactionScan, RedactionSpan, RedactionSpans,
    placeholder_for, redact_value_deep, redact_with,
};
use crate::secrets::types::{
    Confidence, ScanOptions, ScanResult, SecretMatch, SecretPattern, StorePolicy, StoreSafetyResult,
};

static BUILT_IN: LazyLock<Vec<SecretPattern>> = LazyLock::new(patterns::built_in);

/// The prefilters of [`BUILT_IN`], compiled once. `None` (a compile failure) runs every pattern.
static PREFILTER: LazyLock<Option<RegexSet>> = LazyLock::new(|| patterns::prefilter_set(&BUILT_IN));

static DEFAULT_REGISTRY: LazyLock<Registry> = LazyLock::new(Registry::with_built_ins);

/// The full built-in pattern catalog, flattened in category order: generic-keyword,
/// url-credentials, vendor-keys, jwt-and-bearer, private-key, pii, generic-secret.
///
/// ```
/// let catalog = pawells_common::secrets::built_in_patterns();
/// assert!(catalog.iter().any(|pattern| pattern.id == "openai-key"));
/// ```
#[must_use]
pub fn built_in_patterns() -> &'static [SecretPattern] {
    &BUILT_IN
}

/// The ids of built-in patterns that are missing from [`built_in_patterns`] because their regex
/// failed to compile, in catalog order. Empty for a healthy catalog.
///
/// A built-in that fails to compile is a programmer error caught by the crate's own tests; the
/// library never panics on it, so a caller that must fail closed checks this once at start-up.
/// (A failed prefilter set needs no check: every pattern then runs.)
///
/// ```
/// assert!(pawells_common::secrets::missing_built_in_patterns().is_empty());
/// ```
#[must_use]
pub fn missing_built_in_patterns() -> Vec<&'static str> {
    patterns::missing_built_ins(&BUILT_IN)
}

/// A registered pattern with what every scan of it needs, computed once when the pattern enters a
/// registry instead of on every scan.
#[derive(Debug)]
struct Entry {
    pattern: SecretPattern,
    /// The pattern's index in [`PREFILTER`], when its prefilter still describes its matcher.
    prefilter: Option<usize>,
    /// The redaction placeholder `[REDACTED_<PATTERN_ID>]`.
    placeholder: String,
}

impl Entry {
    fn new(pattern: SecretPattern) -> Self {
        Self {
            prefilter: prefilter_index(&pattern),
            placeholder: placeholder_for(&pattern.id),
            pattern,
        }
    }
}

/// The index of `pattern`'s prefilter in [`PREFILTER`], or `None` when it has none or its
/// matcher differs from the one the prefilter was written for (the pattern then always runs).
fn prefilter_index(pattern: &SecretPattern) -> Option<usize> {
    pattern
        .prefilter
        .as_ref()
        .filter(|prefilter| prefilter.applies_to(pattern))
        .map(|prefilter| prefilter.index)
}

/// The entries of [`BUILT_IN`], shared by the default registry and every new scanner.
static BUILT_IN_ENTRIES: LazyLock<PatternList> = LazyLock::new(|| {
    BUILT_IN
        .iter()
        .cloned()
        .map(|pattern| Arc::new(Entry::new(pattern)))
        .collect()
});

/// Applies `policy` to `scan`; an oversized verdict names the limit that `options` put in effect.
fn store_verdict(
    scan: ScanResult,
    policy: &StorePolicy,
    options: &ScanOptions,
) -> StoreSafetyResult {
    let oversized = scan.oversized;
    let mut result = apply_store_policy_owned(scan, policy);
    if oversized {
        result.reason = Some(format!(
            "Input exceeds the maximum scannable length of {} bytes and was not scanned",
            options.effective_max_input_length()
        ));
    }
    result
}

/// Snaps `range` outward to UTF-8 character boundaries; `None` for an empty or out-of-range span.
fn normalize(content: &str, range: Range<usize>) -> Option<(usize, usize)> {
    if range.start >= range.end || range.end > content.len() {
        return None;
    }
    let mut start = range.start;
    while start > 0 && !content.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = range.end;
    while end < content.len() && !content.is_char_boundary(end) {
        end += 1;
    }
    Some((start, end))
}

/// Whether the candidate `start..end` of `pattern` passes its validator and, for a keyword
/// assignment, the per-call minimum value length.
fn candidate_is_accepted(
    pattern: &SecretPattern,
    content: &str,
    start: usize,
    end: usize,
    min_assignment_value: usize,
) -> bool {
    if pattern.validate.is_none()
        && (min_assignment_value == 0 || pattern.assignment_value.is_none())
    {
        return true;
    }
    let Some(text) = content.get(start..end) else {
        return false;
    };
    if let Some(validate) = &pattern.validate
        && !validate(text)
    {
        return false;
    }
    match pattern.assignment_value {
        Some(extract) if min_assignment_value > 0 => extract(text).len() >= min_assignment_value,
        _ => true,
    }
}

/// One pattern as a call runs it: the pattern, its prefilter index, its redaction placeholder and
/// its confidence after the call's override.
struct Candidate<'a> {
    pattern: &'a SecretPattern,
    prefilter: Option<usize>,
    placeholder: Cow<'a, str>,
    confidence: Confidence,
}

/// A candidate span before overlap resolution.
struct RawMatch<'c> {
    candidate: &'c Candidate<'c>,
    start: usize,
    end: usize,
}

impl RawMatch<'_> {
    /// The pattern's confidence after the per-call override, the only confidence resolution uses.
    fn confidence(&self) -> Confidence {
        self.candidate.confidence
    }
}

/// Runs every pattern over `content` and returns the validated spans.
fn collect_raw<'c>(
    active: &[&'c Candidate<'c>],
    content: &str,
    min_assignment_value: usize,
) -> Vec<RawMatch<'c>> {
    let mut raw = Vec::new();
    for &candidate in active {
        for range in candidate.pattern.matcher.ranges(content) {
            let Some((start, end)) = normalize(content, range) else {
                continue;
            };
            if !candidate_is_accepted(candidate.pattern, content, start, end, min_assignment_value)
            {
                continue;
            }
            raw.push(RawMatch {
                candidate,
                start,
                end,
            });
        }
    }
    raw
}

/// A maximal run of transitively overlapping spans: the span that represents it and the union of all
/// its spans.
#[derive(Clone, Copy)]
struct Group<'r, 'c> {
    winner: &'r RawMatch<'c>,
    start: usize,
    end: usize,
}

impl<'r, 'c> Group<'r, 'c> {
    fn opened_by(span: &'r RawMatch<'c>) -> Self {
        Self {
            winner: span,
            start: span.start,
            end: span.end,
        }
    }
}

/// Groups start-sorted spans into maximal transitively overlapping runs (a half-open
/// merge-overlapping-intervals sweep: a span starting at or after the group's furthest reach opens a
/// new group) and keeps the highest-confidence span per group as its winner, the earliest on a tie.
/// Each group also records the union of its spans, which is what redaction must cover.
///
/// Deciding survival group by group, rather than pairwise against the already-kept list, keeps
/// exactly one span per connected overlap cluster regardless of processing order within it.
fn select_winners<'r, 'c>(raw: &'r [RawMatch<'c>]) -> Vec<Group<'r, 'c>> {
    let mut groups = Vec::new();
    let mut open: Option<Group<'r, 'c>> = None;

    for current in raw {
        open = Some(match open {
            None => Group::opened_by(current),
            Some(group) if current.start >= group.end => {
                groups.push(group);
                Group::opened_by(current)
            }
            Some(group) => Group {
                winner: if current.confidence() > group.winner.confidence() {
                    current
                } else {
                    group.winner
                },
                start: group.start,
                end: group.end.max(current.end),
            },
        });
    }
    if let Some(group) = open {
        groups.push(group);
    }
    groups
}

/// Runs `active` over `content`, sorts the validated spans by start and hands them, with their
/// overlap groups, to `body`. Every scan, report or redaction, resolves overlaps here.
fn resolve<'c, R>(
    active: &[&'c Candidate<'c>],
    content: &str,
    min_assignment_value: usize,
    body: impl for<'r> FnOnce(&'r [RawMatch<'c>], Vec<Group<'r, 'c>>) -> R,
) -> R {
    let mut raw = collect_raw(active, content, min_assignment_value);
    raw.sort_by_key(|span| span.start);
    let groups = select_winners(&raw);
    body(&raw, groups)
}

/// Builds the redacted excerpt for `winner`: [`SECRET_CONTEXT_BYTES`] bytes of content on each side
/// (widened to character boundaries) with every detected span inside the window, including the
/// winner's own, replaced by [`REDACTED_MARKER`]. Overlapping or touching spans collapse into one
/// marker, so the excerpt never carries a neighbouring secret.
///
/// `raw` is sorted by start and `prefix_max_end[i]` is the largest `end` among `raw[..=i]`, which
/// bounds the spans worth visiting by binary search.
fn build_context(
    content: &str,
    winner: &RawMatch<'_>,
    raw: &[RawMatch<'_>],
    prefix_max_end: &[usize],
) -> String {
    let mut window_start = winner.start.saturating_sub(SECRET_CONTEXT_BYTES);
    while window_start > 0 && !content.is_char_boundary(window_start) {
        window_start -= 1;
    }
    let mut window_end = winner
        .end
        .saturating_add(SECRET_CONTEXT_BYTES)
        .min(content.len());
    while window_end < content.len() && !content.is_char_boundary(window_end) {
        window_end += 1;
    }

    let first = prefix_max_end.partition_point(|&end| end <= window_start);
    let last = raw.partition_point(|span| span.start < window_end);

    let mut spans: Vec<(usize, usize)> = Vec::new();
    for other in raw.get(first..last).unwrap_or_default() {
        let span_start = other.start.max(window_start);
        let span_end = other.end.min(window_end);
        if span_start >= span_end {
            continue;
        }
        let merged = match spans.last_mut() {
            Some(previous) if span_start <= previous.1 => {
                previous.1 = previous.1.max(span_end);
                true
            }
            _ => false,
        };
        if !merged {
            spans.push((span_start, span_end));
        }
    }

    let mut excerpt = String::new();
    let mut cursor = window_start;
    for (span_start, span_end) in spans {
        excerpt.push_str(content.get(cursor..span_start).unwrap_or_default());
        excerpt.push_str(REDACTED_MARKER);
        cursor = span_end;
    }
    excerpt.push_str(content.get(cursor..window_end).unwrap_or_default());

    format!("...{excerpt}...")
}

/// Runs `active` over `content` and returns every match with overlaps resolved (highest confidence
/// wins), sorted by ascending start, each with its own span and a redacted context excerpt. The
/// number of matches is never capped.
fn report_matches(
    active: &[&Candidate<'_>],
    content: &str,
    min_assignment_value: usize,
) -> Vec<SecretMatch> {
    if content.is_empty() || active.is_empty() {
        return Vec::new();
    }
    resolve(active, content, min_assignment_value, |raw, groups| {
        let prefix_max_end: Vec<usize> = raw
            .iter()
            .scan(0_usize, |max_end, span| {
                *max_end = (*max_end).max(span.end);
                Some(*max_end)
            })
            .collect();
        // Contexts are built last, from every raw span (not only the winners), so no excerpt can
        // carry a neighbouring secret verbatim, including a partially overlapping
        // lower-confidence one.
        groups
            .into_iter()
            .map(|group| {
                let winner = group.winner;
                let pattern = winner.candidate.pattern;
                SecretMatch {
                    pattern_id: pattern.id.clone(),
                    class: pattern.class,
                    description: pattern.description.clone(),
                    confidence: winner.confidence(),
                    location: winner.start..winner.end,
                    context: build_context(content, winner, raw, &prefix_max_end),
                }
            })
            .collect()
    })
}

/// Runs `active` over `content` and returns the spans a redaction replaces: one per overlap group,
/// spanning the union of the group so no part of a lower-confidence overlapping span stays visible,
/// with the winner's confidence and placeholder. Sorted by ascending start and never capped, so
/// redaction cannot leave a later secret in clear text.
fn redaction_spans<'c>(
    active: &[&'c Candidate<'c>],
    content: &str,
    min_assignment_value: usize,
) -> Vec<RedactionSpan<'c>> {
    if content.is_empty() || active.is_empty() {
        return Vec::new();
    }
    resolve(active, content, min_assignment_value, |_, groups| {
        groups
            .into_iter()
            .map(|group| RedactionSpan {
                location: group.start..group.end,
                confidence: group.winner.confidence(),
                placeholder: Cow::Borrowed(group.winner.candidate.placeholder.as_ref()),
            })
            .collect()
    })
}

/// Whether the prefilter pass is used. Tests turn it off to prove it never changes a result.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prefiltering {
    On,
    #[cfg(test)]
    Off,
}

/// The patterns of one call, prepared once: the registry snapshot plus
/// `options.additional_patterns`, minus `options.exclude_pattern_ids`, each with its prefilter
/// index, placeholder and effective confidence. A redaction that scans many texts (every string,
/// key and number of a JSON value) pays for this once; only the content-dependent prefilter pass
/// runs per text.
struct Prepared<'a> {
    candidates: Vec<Candidate<'a>>,
    /// Whether any candidate has a prefilter, so the prefilter set is worth running.
    prefiltered: bool,
    options: &'a ScanOptions,
}

impl<'a> Prepared<'a> {
    fn new(entries: &'a [Arc<Entry>], options: &'a ScanOptions) -> Self {
        // Exclusions apply after additions, so a pattern cannot be re-introduced by also listing
        // it as additional.
        let registered = entries.iter().map(|entry| (&entry.pattern, Some(&**entry)));
        let additional = options
            .additional_patterns
            .iter()
            .map(|pattern| (pattern, None));
        let candidates: Vec<Candidate<'a>> = registered
            .chain(additional)
            .filter(|(pattern, _)| !options.exclude_pattern_ids.contains(&pattern.id))
            .map(|(pattern, entry)| Candidate {
                pattern,
                prefilter: entry.map_or_else(|| prefilter_index(pattern), |entry| entry.prefilter),
                placeholder: entry.map_or_else(
                    || Cow::Owned(placeholder_for(&pattern.id)),
                    |entry| Cow::Borrowed(entry.placeholder.as_str()),
                ),
                confidence: options
                    .confidence_overrides
                    .iter()
                    .find(|(id, _)| *id == pattern.id)
                    .map_or(pattern.confidence, |&(_, confidence)| confidence),
            })
            .collect();
        let prefiltered = candidates
            .iter()
            .any(|candidate| candidate.prefilter.is_some());
        Self {
            candidates,
            prefiltered,
            options,
        }
    }

    fn is_oversized(&self, content: &str) -> bool {
        content.len() > self.options.effective_max_input_length()
    }

    /// The candidates to run on `content`: all of them minus those whose prefilter proves they
    /// cannot match. A candidate without a prefilter is always kept. The prefilter set is only
    /// evaluated when some candidate has one.
    fn active(&self, content: &str, prefiltering: Prefiltering) -> Vec<&Candidate<'a>> {
        if prefiltering != Prefiltering::On || !self.prefiltered {
            return self.candidates.iter().collect();
        }
        let Some(set) = PREFILTER.as_ref() else {
            return self.candidates.iter().collect();
        };
        let possible = set.matches(content.as_bytes());
        // An index outside the set cannot be ruled out, so its pattern runs (fail closed).
        self.candidates
            .iter()
            .filter(|candidate| {
                candidate
                    .prefilter
                    .is_none_or(|index| index >= possible.len() || possible.matched(index))
            })
            .collect()
    }

    fn scan(&self, content: &str, prefiltering: Prefiltering) -> ScanResult {
        if self.is_oversized(content) {
            return ScanResult {
                found: false,
                matches: Vec::new(),
                oversized: true,
            };
        }
        let mut matches = report_matches(
            &self.active(content, prefiltering),
            content,
            self.options.min_assignment_value_length,
        );
        if self.options.omit_context {
            matches.iter_mut().for_each(|m| m.context.clear());
        }
        ScanResult {
            found: !matches.is_empty(),
            matches,
            oversized: false,
        }
    }

    fn spans(&self, content: &str, prefiltering: Prefiltering) -> RedactionSpans<'_> {
        if self.is_oversized(content) {
            return RedactionSpans::Oversized;
        }
        // Nothing can match empty text: skip the prefilter pass and the candidate list.
        if content.is_empty() {
            return RedactionSpans::Found(Vec::new());
        }
        RedactionSpans::Found(redaction_spans(
            &self.active(content, prefiltering),
            content,
            self.options.min_assignment_value_length,
        ))
    }

    /// Whether any active pattern has a validated match in `content`, stopping at the first one:
    /// matches are found lazily, so no later match of the same pattern is searched for. Overlap
    /// resolution never removes every match, so this equals `scan(..).found` for in-bound input;
    /// oversized input counts as found (fail closed).
    fn contains(&self, content: &str) -> bool {
        if self.is_oversized(content) {
            return true;
        }
        if content.is_empty() {
            return false;
        }
        let min_assignment_value = self.options.min_assignment_value_length;
        self.active(content, Prefiltering::On)
            .into_iter()
            .any(|candidate| {
                candidate.pattern.matcher.ranges(content).any(|range| {
                    normalize(content, range).is_some_and(|(start, end)| {
                        candidate_is_accepted(
                            candidate.pattern,
                            content,
                            start,
                            end,
                            min_assignment_value,
                        )
                    })
                })
            })
    }
}

impl RedactionScan for Prepared<'_> {
    fn spans(&self, text: &str) -> RedactionSpans<'_> {
        Prepared::spans(self, text, Prefiltering::On)
    }
}

/// An immutable list of registered patterns, shared by every scan that snapshots it.
type PatternList = Arc<[Arc<Entry>]>;

/// A pattern registry guarded for concurrent use. The list is copy-on-write behind an `Arc`, so a
/// scan snapshots it with one reference-count increment and releases the lock before running any
/// matcher or validator.
#[derive(Debug)]
struct Registry {
    patterns: RwLock<PatternList>,
    /// Number of successful registrations; bumped under the write lock, so a reader that sees a
    /// new value also sees the pattern list it belongs to.
    generation: AtomicU64,
}

impl Registry {
    fn with_built_ins() -> Self {
        Self {
            patterns: RwLock::new(Arc::clone(&BUILT_IN_ENTRIES)),
            generation: AtomicU64::new(0),
        }
    }

    fn snapshot(&self) -> PatternList {
        Arc::clone(&self.patterns.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Adds `pattern`, failing closed on an id collision. The check completes before mutation, so a
    /// rejected call changes nothing.
    fn register(&self, pattern: SecretPattern) -> Result<(), SecretsError> {
        let mut patterns = self
            .patterns
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if patterns
            .iter()
            .any(|existing| existing.pattern.id == pattern.id)
        {
            return Err(SecretsError::DuplicatePatternId {
                pattern_id: pattern.id,
            });
        }
        let updated: PatternList = patterns
            .iter()
            .cloned()
            .chain(std::iter::once(Arc::new(Entry::new(pattern))))
            .collect();
        *patterns = updated;
        self.generation.fetch_add(1, Ordering::Release);
        Ok(())
    }

    /// Runs `body` with the patterns of a call with `options`, prepared once from one snapshot.
    fn with_prepared<R>(&self, options: &ScanOptions, body: impl FnOnce(&Prepared<'_>) -> R) -> R {
        let snapshot = self.snapshot();
        body(&Prepared::new(&snapshot, options))
    }

    fn contains(&self, content: &str, options: &ScanOptions) -> bool {
        if content.len() > options.effective_max_input_length() {
            return true;
        }
        if content.is_empty() {
            return false;
        }
        self.with_prepared(options, |prepared| prepared.contains(content))
    }

    /// Fails when `options` carry overrides for ids that no pattern of this registry or of
    /// `options.additional_patterns` has.
    fn check_options(&self, options: &ScanOptions) -> Result<(), SecretsError> {
        let snapshot = self.snapshot();
        let count = options
            .confidence_overrides
            .iter()
            .filter(|(id, _)| {
                !snapshot.iter().any(|entry| entry.pattern.id == *id)
                    && !options
                        .additional_patterns
                        .iter()
                        .any(|pattern| pattern.id == *id)
            })
            .count();
        if count == 0 {
            Ok(())
        } else {
            Err(SecretsError::UnknownConfidenceOverride { count })
        }
    }

    fn scan(&self, content: &str, options: &ScanOptions) -> ScanResult {
        self.with_prepared(options, |prepared| prepared.scan(content, Prefiltering::On))
    }

    fn is_safe_to_store(
        &self,
        content: &str,
        policy: &StorePolicy,
        options: &ScanOptions,
    ) -> StoreSafetyResult {
        store_verdict(self.scan(content, options), policy, options)
    }

    /// Redacts with overlap-group spans, so overlapping detections are replaced as a whole.
    fn redact_string(&self, content: &str, options: &ScanOptions) -> String {
        self.with_prepared(options, |prepared| redact_with(content, prepared))
    }

    /// Redacts string leaves, object keys and numbers with overlap-group spans, preparing the
    /// patterns once for the whole value.
    fn redact_object(&self, value: &Value, options: &ScanOptions) -> Value {
        self.with_prepared(options, |prepared| {
            redact_value_deep(value, prepared, MAX_REDACTION_DEPTH)
        })
    }
}

/// Compiles the built-in pattern catalog, its prefilter set and the default registry now, so the
/// first scan does not pay for it.
///
/// Every one of them is otherwise built lazily by the first call that needs it, which then takes
/// the compile cost (tens of milliseconds, more in an unoptimized build). A latency-sensitive
/// service calls this once at start-up. It is idempotent and cheap after the first call, and it
/// changes no result. The regex engines still grow their per-thread search caches on use.
///
/// ```
/// pawells_common::secrets::warm_up();
/// assert!(pawells_common::secrets::scan("password=hunter2").found);
/// ```
pub fn warm_up() {
    LazyLock::force(&DEFAULT_REGISTRY);
    LazyLock::force(&PREFILTER);
}

/// Scans `content` against the default registry (built-ins plus anything added by
/// [`register_pattern`]) and returns every non-overlapping match, highest confidence kept per
/// overlap.
///
/// Never panics. Input longer than the effective scan limit (by default
/// [`MAX_SCAN_INPUT_LENGTH`](crate::secrets::MAX_SCAN_INPUT_LENGTH), see
/// [`ScanOptions::with_max_input_length`]) is not scanned and yields
/// `oversized: true` with `found: false`; gate on [`ScanResult::is_clean`], which is `false` for
/// such a result, not on `found` alone.
///
/// ```
/// let result = pawells_common::secrets::scan(concat!("My OpenAI key is sk-a", "bcdefghijklmnopqrstuvwx"));
/// assert!(result.found);
/// assert!(!result.is_clean());
/// assert_eq!(result.matches[0].pattern_id, "openai-key");
/// ```
#[must_use]
pub fn scan(content: &str) -> ScanResult {
    scan_with(content, &ScanOptions::default())
}

/// [`scan`] with per-call pattern additions and exclusions. Input longer than the effective scan
/// limit of `options` yields `oversized: true` and `found: false`; gate on
/// [`ScanResult::is_clean`].
#[must_use]
pub fn scan_with(content: &str, options: &ScanOptions) -> ScanResult {
    DEFAULT_REGISTRY.scan(content, options)
}

/// Whether `content` contains a secret-shaped substring, failing closed: also `true` when the input
/// is oversized and therefore could not be scanned.
///
/// It stops at the first validated match instead of resolving every overlap.
#[must_use]
pub fn contains_secret(content: &str) -> bool {
    contains_secret_with(content, &ScanOptions::default())
}

/// [`contains_secret`] with per-call options: pattern additions and exclusions, the scan limit and
/// the assignment-value minimum (a confidence override cannot change whether a match exists, and
/// `omit_context` has nothing to omit). Fails closed like
/// [`contains_secret`]: `true` when the input exceeds the effective scan limit.
///
/// ```
/// use pawells_common::secrets::{ScanOptions, contains_secret_with};
///
/// let options = ScanOptions::default().with_excluded_pattern("email-address");
/// assert!(!contains_secret_with("mail jane@example.com", &options));
/// assert!(contains_secret_with("x", &ScanOptions::default().with_max_input_length(0)));
/// ```
#[must_use]
pub fn contains_secret_with(content: &str, options: &ScanOptions) -> bool {
    DEFAULT_REGISTRY.contains(content, options)
}

/// Decides whether `content` is safe to store under `policy`. Oversized input fails closed:
/// `safe: false`, empty `matches`, `scan.oversized` set, regardless of `policy`.
///
/// ```
/// use pawells_common::secrets::{StorePolicy, is_safe_to_store};
///
/// let result = is_safe_to_store("Database URL: postgres://user:pass@host/db", &StorePolicy::default());
/// assert!(!result.safe);
/// ```
#[must_use]
pub fn is_safe_to_store(content: &str, policy: &StorePolicy) -> StoreSafetyResult {
    is_safe_to_store_with(content, policy, &ScanOptions::default())
}

/// [`is_safe_to_store`] with per-call pattern additions and exclusions.
#[must_use]
pub fn is_safe_to_store_with(
    content: &str,
    policy: &StorePolicy,
    options: &ScanOptions,
) -> StoreSafetyResult {
    DEFAULT_REGISTRY.is_safe_to_store(content, policy, options)
}

/// Replaces every match in `content` with `[REDACTED_<PATTERN_ID>]`. Where detections overlap, the
/// union of the overlapping spans is replaced by the marker of the highest-confidence one, so no
/// part of a lower-confidence overlapping detection stays visible. Oversized input becomes
/// `OVERSIZED_INPUT_MARKER`.
///
/// ```
/// assert_eq!(
///     pawells_common::secrets::redact_string(concat!("key is sk-a", "bcdefghijklmnopqrstuvwx")),
///     "key is [REDACTED_OPENAI_KEY]"
/// );
/// ```
#[must_use]
pub fn redact_string(content: &str) -> String {
    redact_string_with(content, &ScanOptions::default())
}

/// [`redact_string`] with per-call pattern additions and exclusions.
#[must_use]
pub fn redact_string_with(content: &str, options: &ScanOptions) -> String {
    DEFAULT_REGISTRY.redact_string(content, options)
}

/// Recursively redacts a JSON value and returns a deep copy; the input is never mutated. Sensitive
/// object keys have their whole value replaced by `[REDACTED]`, string leaves are scanned, object
/// keys are redacted like strings (colliding results get `#2`, `#3`, ... appended), and containers
/// deeper than `MAX_REDACTION_DEPTH` become `MAX_DEPTH_MARKER`.
///
/// ```
/// use serde_json::json;
///
/// let redacted = pawells_common::secrets::redact_object(&json!({ "user": "alice", "password": "hunter2" }));
/// assert_eq!(redacted, json!({ "user": "alice", "password": "[REDACTED]" }));
/// ```
#[must_use]
pub fn redact_object(value: &Value) -> Value {
    redact_object_with(value, &ScanOptions::default())
}

/// [`redact_object`] with per-call pattern additions and exclusions.
#[must_use]
pub fn redact_object_with(value: &Value, options: &ScanOptions) -> Value {
    DEFAULT_REGISTRY.redact_object(value, options)
}

/// Adds a custom pattern to the default registry used by the module-level functions.
///
/// # Errors
///
/// Returns [`SecretsError::DuplicatePatternId`] when the id collides with an existing entry, built-in
/// or custom, so a built-in detection cannot be disabled or overridden by re-registering its id.
/// The check completes before mutation: a rejected call changes nothing.
pub fn register_pattern(pattern: SecretPattern) -> Result<(), SecretsError> {
    DEFAULT_REGISTRY.register(pattern)
}

/// The generation of the default registry: `0` for the built-ins alone, raised by one on every
/// successful [`register_pattern`] (a rejected call leaves it unchanged).
///
/// A caller that memoises the result of a scan or redaction against the default registry stores
/// the generation with it and drops the memo when the value changes, so a pattern registered
/// later applies to inputs seen before. The counter is raised while the registry's write lock is
/// held, after the new pattern list is in place, so a scan that starts after reading a new value
/// sees that pattern. [`SecretScanner`] registries are separate and do not change it.
///
/// ```
/// use pawells_common::secrets::{
///     Confidence, SecretPattern, SecretPatternClass, register_pattern, registry_generation,
/// };
///
/// let before = registry_generation();
/// let pattern = SecretPattern::new(
///     "doc-registry-generation-example",
///     SecretPatternClass::GenericSecret,
///     "doc example",
///     Confidence::High,
///     regex::Regex::new("DOC_GEN_MARKER_[0-9]{4}").expect("valid regex"),
/// );
/// register_pattern(pattern)?;
/// assert!(registry_generation() > before);
/// # Ok::<(), pawells_common::secrets::SecretsError>(())
/// ```
#[must_use]
pub fn registry_generation() -> u64 {
    DEFAULT_REGISTRY.generation.load(Ordering::Acquire)
}

/// Creates an isolated scanner whose registry is the built-ins plus `initial_patterns`, independent
/// of the default registry and of every other scanner.
///
/// # Errors
///
/// Returns [`SecretsError::DuplicatePatternId`] when an initial pattern's id equals a built-in id or
/// an earlier initial pattern's id; no scanner is returned.
pub fn create_secret_scanner(
    initial_patterns: impl IntoIterator<Item = SecretPattern>,
) -> Result<SecretScanner, SecretsError> {
    let scanner = SecretScanner::new();
    for pattern in initial_patterns {
        scanner.register_pattern(pattern)?;
    }
    Ok(scanner)
}

/// A scanner with its own pattern registry, for test isolation and multi-tenant use without
/// global-state bleed from [`register_pattern`]. Its methods mirror the module-level functions,
/// scoped to this registry. It is `Send + Sync`; registration takes `&self`.
#[derive(Debug)]
pub struct SecretScanner {
    registry: Registry,
}

impl SecretScanner {
    /// A scanner seeded with the built-in catalog only.
    #[must_use]
    pub fn new() -> Self {
        Self {
            registry: Registry::with_built_ins(),
        }
    }

    /// Checks that every confidence override of `options` names a pattern of this scanner's registry
    /// or of `options.additional_patterns`. Scanning never fails; it ignores an unknown id, so call
    /// this to validate options built from untrusted or configured ids.
    ///
    /// ```
    /// use pawells_common::secrets::{Confidence, ScanOptions, SecretScanner, SecretsError};
    ///
    /// let scanner = SecretScanner::new();
    /// let good = ScanOptions::default().with_confidence("generic-password", Confidence::Low);
    /// assert!(scanner.check_options(&good).is_ok());
    /// let bad = ScanOptions::default().with_confidence("no-such-pattern", Confidence::Low);
    /// assert_eq!(
    ///     scanner.check_options(&bad),
    ///     Err(SecretsError::UnknownConfidenceOverride { count: 1 })
    /// );
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`SecretsError::UnknownConfidenceOverride`] with the number of unknown ids.
    pub fn check_options(&self, options: &ScanOptions) -> Result<(), SecretsError> {
        self.registry.check_options(options)
    }

    /// Adds `pattern` to this scanner's registry only.
    ///
    /// # Errors
    ///
    /// Returns [`SecretsError::DuplicatePatternId`] on an id collision with a built-in or earlier
    /// pattern of this scanner.
    pub fn register_pattern(&self, pattern: SecretPattern) -> Result<(), SecretsError> {
        self.registry.register(pattern)
    }

    /// Scoped equivalent of [`scan`].
    #[must_use]
    pub fn scan(&self, content: &str) -> ScanResult {
        self.scan_with(content, &ScanOptions::default())
    }

    /// Scoped equivalent of [`scan_with`].
    #[must_use]
    pub fn scan_with(&self, content: &str, options: &ScanOptions) -> ScanResult {
        self.registry.scan(content, options)
    }

    /// Scoped equivalent of [`contains_secret`].
    #[must_use]
    pub fn contains_secret(&self, content: &str) -> bool {
        self.contains_secret_with(content, &ScanOptions::default())
    }

    /// Scoped equivalent of [`contains_secret_with`].
    #[must_use]
    pub fn contains_secret_with(&self, content: &str, options: &ScanOptions) -> bool {
        self.registry.contains(content, options)
    }

    /// Scoped equivalent of [`is_safe_to_store`].
    #[must_use]
    pub fn is_safe_to_store(&self, content: &str, policy: &StorePolicy) -> StoreSafetyResult {
        self.is_safe_to_store_with(content, policy, &ScanOptions::default())
    }

    /// Scoped equivalent of [`is_safe_to_store_with`].
    #[must_use]
    pub fn is_safe_to_store_with(
        &self,
        content: &str,
        policy: &StorePolicy,
        options: &ScanOptions,
    ) -> StoreSafetyResult {
        self.registry.is_safe_to_store(content, policy, options)
    }

    /// Scoped equivalent of [`redact_string`].
    #[must_use]
    pub fn redact_string(&self, content: &str) -> String {
        self.redact_string_with(content, &ScanOptions::default())
    }

    /// Scoped equivalent of [`redact_string_with`].
    #[must_use]
    pub fn redact_string_with(&self, content: &str, options: &ScanOptions) -> String {
        self.registry.redact_string(content, options)
    }

    /// Scoped equivalent of [`redact_object`].
    #[must_use]
    pub fn redact_object(&self, value: &Value) -> Value {
        self.redact_object_with(value, &ScanOptions::default())
    }

    /// Scoped equivalent of [`redact_object_with`].
    #[must_use]
    pub fn redact_object_with(&self, value: &Value, options: &ScanOptions) -> Value {
        self.registry.redact_object(value, options)
    }
}

impl Default for SecretScanner {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use regex::Regex;
    use serde_json::json;

    use super::*;
    use crate::secrets::constants::MAX_SCAN_INPUT_LENGTH;
    use crate::secrets::patterns::test_support::{assert_within_budget, scaled_budget};
    use crate::secrets::policy::apply_store_policy;
    use crate::secrets::redact::{OVERSIZED_INPUT_MARKER, apply_redaction};

    /// Wall-clock budget for a mebibyte-scale scan: linear work finishes in seconds even unoptimized,
    /// a quadratic slip takes hours, so the budget is generous for a loaded machine.
    fn budget() -> std::time::Duration {
        scaled_budget(std::time::Duration::from_secs(120))
    }
    use crate::secrets::types::{Confidence, Matcher, SecretPatternClass};

    fn custom_pattern(id: &str, confidence: Confidence, source: &str) -> SecretPattern {
        SecretPattern::new(
            id,
            SecretPatternClass::GenericSecret,
            format!("{id} description"),
            confidence,
            Regex::new(source).unwrap(),
        )
    }

    /// Scans with every built-in excluded and `patterns` as the only active ones, isolating the
    /// overlap-deduplication algorithm from the real catalog.
    fn scan_isolated(content: &str, patterns: Vec<SecretPattern>) -> ScanResult {
        scan_with(
            content,
            &ScanOptions {
                exclude_pattern_ids: built_in_patterns().iter().map(|p| p.id.clone()).collect(),
                additional_patterns: patterns,
                ..ScanOptions::default()
            },
        )
    }

    fn assert_send_sync<T: Send + Sync>() {}

    /// Redaction spans as plain values, for comparisons.
    type Spans = Option<Vec<(std::ops::Range<usize>, Confidence, String)>>;

    impl Registry {
        /// The report scan and the redaction spans of `content`, with the prefilter on or off.
        fn views_with(
            &self,
            content: &str,
            options: &ScanOptions,
            prefiltering: Prefiltering,
        ) -> (ScanResult, Spans) {
            self.with_prepared(options, |prepared| {
                let spans = match prepared.spans(content, prefiltering) {
                    RedactionSpans::Oversized => None,
                    RedactionSpans::Found(spans) => Some(
                        spans
                            .into_iter()
                            .map(|span| {
                                (
                                    span.location,
                                    span.confidence,
                                    span.placeholder.into_owned(),
                                )
                            })
                            .collect(),
                    ),
                };
                (prepared.scan(content, prefiltering), spans)
            })
        }
    }

    #[test]
    fn registries_and_patterns_are_thread_safe() {
        assert_send_sync::<SecretScanner>();
        assert_send_sync::<SecretPattern>();
        assert_send_sync::<Matcher>();
    }

    #[test]
    fn built_in_catalog_is_flattened_in_category_order() {
        let catalog = built_in_patterns();
        assert_eq!(catalog.len(), 38);
        assert_eq!(
            catalog.first().map(|p| p.id.as_str()),
            Some("generic-token")
        );
        assert_eq!(
            catalog.last().map(|p| p.id.as_str()),
            Some("generic-oauth-token")
        );

        let position = |id: &str| catalog.iter().position(|p| p.id == id).unwrap();
        assert!(position("generic-bearer-token") < position("url-embedded-credentials"));
        assert!(position("url-embedded-credentials") < position("openai-key"));
        assert!(position("gcp-firebase-api-key") < position("jwt-token"));
        assert!(position("bearer-token") < position("pem-private-key"));
        assert!(position("pem-private-key") < position("us-ssn"));
        assert!(position("credit-card-number") < position("generic-env-var-secret"));
    }

    #[test]
    fn scanning_is_deterministic() {
        let content = "token=abc123XYZ and reach me at test@example.com or +1 555-123-4567";
        let first = scan(content);
        let second = scan(content);

        assert_eq!(first, second);
        assert!(!first.matches.is_empty());
    }

    #[test]
    fn scanning_clean_content_finds_nothing() {
        let content = "nothing interesting here, just plain prose.";
        assert_eq!(scan(content), scan(content));
        assert_eq!(scan(content), ScanResult::default());
    }

    #[test]
    fn registering_a_built_in_id_fails_with_a_duplicate_error() {
        let result = register_pattern(custom_pattern(
            "openai-key",
            Confidence::Low,
            "never-matches-anything-real",
        ));

        assert!(matches!(
            result,
            Err(SecretsError::DuplicatePatternId { ref pattern_id }) if pattern_id == "openai-key"
        ));
    }

    #[test]
    fn a_rejected_registration_does_not_mutate_the_default_registry() {
        let content = concat!("key: sk-a", "bcdefghijklmnopqrstuvwxyz123456");
        let before = scan(content);

        assert!(
            register_pattern(custom_pattern(
                "openai-key",
                Confidence::Low,
                "never-matches-anything-real",
            ))
            .is_err()
        );

        assert_eq!(scan(content), before);
    }

    #[test]
    fn a_valid_registration_succeeds_after_a_rejected_collision() {
        let unique_id = "engine-spec-test-pattern-registration-still-works";
        let marker = "ENGINE_SPEC_UNIQUE_MARKER_ABC123";

        assert!(
            register_pattern(custom_pattern(
                "aws-access-key",
                Confidence::Low,
                "never-matches-anything-real-either",
            ))
            .is_err()
        );
        assert!(register_pattern(custom_pattern(unique_id, Confidence::High, marker)).is_ok());

        let result = scan(&format!("content containing {marker} inline"));
        assert!(result.found);
        assert!(result.matches.iter().any(|m| m.pattern_id == unique_id));

        assert!(register_pattern(custom_pattern(unique_id, Confidence::High, marker)).is_err());
    }

    #[test]
    fn generation_counts_successful_registrations_only() {
        let registry = Registry::with_built_ins();
        assert_eq!(registry.generation.load(Ordering::Acquire), 0);
        assert!(
            registry
                .register(custom_pattern("aws-access-key", Confidence::Low, "x"))
                .is_err()
        );
        assert_eq!(registry.generation.load(Ordering::Acquire), 0);
        assert!(
            registry
                .register(custom_pattern("generation-test", Confidence::High, "GEN_X"))
                .is_ok()
        );
        assert_eq!(registry.generation.load(Ordering::Acquire), 1);

        let before = registry_generation();
        assert!(
            register_pattern(custom_pattern(
                "engine-generation-default-registry",
                Confidence::High,
                "ENGINE_GENERATION_MARKER_Q7",
            ))
            .is_ok()
        );
        assert!(registry_generation() > before);
    }

    #[test]
    fn scanners_do_not_leak_patterns_between_each_other_or_into_the_default_registry() {
        let scanner_a = create_secret_scanner([custom_pattern(
            "engine-spec-scanner-a-only-pattern",
            Confidence::High,
            "SCANNER_A_ONLY_SECRET",
        )])
        .unwrap();
        let scanner_b = SecretScanner::new();
        scanner_b
            .register_pattern(custom_pattern(
                "engine-spec-scanner-b-only-pattern",
                Confidence::High,
                "SCANNER_B_ONLY_SECRET",
            ))
            .unwrap();

        assert!(scanner_a.scan("contains SCANNER_A_ONLY_SECRET here").found);
        assert!(!scanner_a.scan("contains SCANNER_B_ONLY_SECRET here").found);
        assert!(scanner_b.scan("contains SCANNER_B_ONLY_SECRET here").found);
        assert!(!scanner_b.scan("contains SCANNER_A_ONLY_SECRET here").found);

        assert!(!scan("contains SCANNER_A_ONLY_SECRET here").found);
        assert!(!scan("contains SCANNER_B_ONLY_SECRET here").found);
    }

    #[test]
    fn a_scanner_still_detects_every_built_in() {
        let result =
            SecretScanner::new().scan(concat!("AWS_ACCESS_KEY_ID=AKIA", "ABCDEFGHIJKLMNOP"));

        assert!(result.found);
        assert!(
            result
                .matches
                .iter()
                .any(|m| m.pattern_id == "aws-access-key")
        );
    }

    #[test]
    fn a_scanner_registration_fails_closed_on_collision() {
        let scanner = SecretScanner::default();

        assert!(
            scanner
                .register_pattern(custom_pattern(
                    "openai-key",
                    Confidence::Low,
                    "never-matches-anything-real",
                ))
                .is_err()
        );
    }

    #[test]
    fn an_initial_pattern_with_a_built_in_id_is_rejected() {
        let built_in = built_in_patterns()
            .iter()
            .find(|p| p.id == "openai-key")
            .unwrap()
            .clone();

        let error = create_secret_scanner([built_in]).unwrap_err();
        assert_eq!(
            error,
            SecretsError::DuplicatePatternId {
                pattern_id: "openai-key".to_owned()
            }
        );
    }

    #[test]
    fn two_initial_patterns_sharing_an_id_are_rejected() {
        let result = create_secret_scanner([
            custom_pattern("engine-spec-duplicate-initial", Confidence::Low, "AAA_ONE"),
            custom_pattern("engine-spec-duplicate-initial", Confidence::Low, "BBB_TWO"),
        ]);

        assert!(result.is_err());
    }

    #[test]
    fn initial_patterns_with_unique_ids_are_accepted() {
        let scanner = create_secret_scanner([
            custom_pattern(
                "engine-spec-unique-one",
                Confidence::High,
                "UNIQUE_ONE_SECRET",
            ),
            custom_pattern(
                "engine-spec-unique-two",
                Confidence::High,
                "UNIQUE_TWO_SECRET",
            ),
        ])
        .unwrap();

        assert_eq!(
            scanner
                .scan("has UNIQUE_ONE_SECRET and UNIQUE_TWO_SECRET")
                .matches
                .len(),
            2
        );
    }

    #[test]
    fn the_scanner_with_no_initial_patterns_is_accepted() {
        assert!(create_secret_scanner(Vec::new()).is_ok());
    }

    #[test]
    fn exclusions_apply_after_additions() {
        let extra = custom_pattern("engine-spec-extra", Confidence::High, "EXTRA_SECRET_VALUE");
        let result = scan_with(
            "has EXTRA_SECRET_VALUE here",
            &ScanOptions {
                exclude_pattern_ids: vec!["engine-spec-extra".to_owned()],
                additional_patterns: vec![extra],
                ..ScanOptions::default()
            },
        );

        assert!(!result.found);
    }

    #[test]
    fn exclude_pattern_ids_skip_a_built_in() {
        let content = "mail jane@example.com now";
        assert!(
            scan(content)
                .matches
                .iter()
                .any(|m| m.pattern_id == "email-address")
        );

        let result = scan_with(
            content,
            &ScanOptions {
                exclude_pattern_ids: vec!["email-address".to_owned()],
                ..ScanOptions::default()
            },
        );
        assert!(
            !result
                .matches
                .iter()
                .any(|m| m.pattern_id == "email-address")
        );
    }

    #[test]
    fn context_masks_every_neighbouring_secret() {
        let first = concat!("sk-a", "bcdefghijklmnopqrstuvwx");
        let second = concat!("AKIA", "ABCDEFGHIJKLMNOP");
        let content = format!("a {first} b {second} c");

        let matches = scan(&content).matches;

        assert!(matches.len() >= 2);
        for found in &matches {
            assert!(!found.context.contains(first));
            assert!(!found.context.contains(second));
            assert!(!found.context.contains("abcdefghijklmnopqrstuvwx"));
            assert!(!found.context.contains("ABCDEFGHIJKLMNOP"));
        }

        let open_ai = matches
            .iter()
            .find(|m| m.pattern_id == "openai-key")
            .unwrap();
        assert_eq!(open_ai.location, 2..2 + first.len());
        assert_eq!(open_ai.context, "...a [REDACTED] b [REDACTED]...");
    }

    #[test]
    fn context_masks_a_partially_overlapping_lower_confidence_span() {
        let scanner = create_secret_scanner([
            custom_pattern("engine-spec-wide-low", Confidence::Low, "WIDELEFTSECRETxyz"),
            custom_pattern("engine-spec-narrow-high", Confidence::High, "WIDELEFT"),
        ])
        .unwrap();

        let matches = scanner.scan("q WIDELEFTSECRETxyz r").matches;

        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].pattern_id, "engine-spec-narrow-high");
        assert!(!matches[0].context.contains("SECRETxyz"));
        assert_eq!(matches[0].context, "...q [REDACTED] ...");
    }

    #[test]
    fn context_windows_are_widened_to_character_boundaries() {
        let content = concat!(
            "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9} AKIA",
            "ABCDEFGHIJKLMNOP \u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"
        );
        let matches = scan(content).matches;

        let found = matches
            .iter()
            .find(|m| m.pattern_id == "aws-access-key")
            .unwrap();
        assert!(found.context.starts_with("...\u{e9}"));
        assert!(found.context.contains("[REDACTED]"));
        assert!(!found.context.contains("AKIA"));
    }

    #[test]
    fn detects_a_fake_aws_access_key_end_to_end() {
        let result = scan(concat!("AWS_ACCESS_KEY_ID=AKIA", "ABCDEFGHIJKLMNOP"));

        assert!(result.found);
        assert!(
            result
                .matches
                .iter()
                .any(|m| m.pattern_id == "aws-access-key" && m.confidence == Confidence::High)
        );
        for found in &result.matches {
            assert!(!found.context.contains(concat!("AKIA", "ABCDEFGHIJKLMNOP")));
        }
    }

    #[test]
    fn blocks_storage_of_a_fake_aws_access_key() {
        let result = is_safe_to_store(
            concat!(
                "Here is my AWS_ACCESS_KEY_ID=AKIA",
                "ABCDEFGHIJKLMNOP for the demo"
            ),
            &StorePolicy::default(),
        );

        assert!(!result.safe);
        assert!(!result.matches.is_empty());
        assert!(result.reason.is_some());
    }

    #[test]
    fn detects_a_compound_secret_shaped_json_field() {
        // `session_key` is a prefix-form compound name that no bare-keyword or high-signal key
        // pattern matches, so this exercises `generic-compound-secret-keyword` without a
        // higher-confidence overlap.
        let result = scan(r#"{"session_key": "abcdefghijklmnop1234567890"}"#);

        assert!(result.found);
        assert!(
            result
                .matches
                .iter()
                .any(|m| m.pattern_id == "generic-compound-secret-keyword")
        );
    }

    #[test]
    fn redacts_a_fake_aws_access_key() {
        let redacted = redact_string(concat!("AWS_ACCESS_KEY_ID=AKIA", "ABCDEFGHIJKLMNOP"));

        assert!(!redacted.contains(concat!("AKIA", "ABCDEFGHIJKLMNOP")));
        assert!(redacted.contains("[REDACTED_AWS_ACCESS_KEY]"));
    }

    #[test]
    fn redacts_password_assignments_and_openai_keys() {
        assert_eq!(
            redact_string("password=hunter2"),
            "[REDACTED_GENERIC_PASSWORD]"
        );
        assert_eq!(
            redact_string(concat!("key is sk-a", "bcdefghijklmnopqrstuvwx")),
            "key is [REDACTED_OPENAI_KEY]"
        );
    }

    #[test]
    fn redact_object_redacts_keys_and_string_leaves() {
        let redacted = redact_object(&json!({
            "username": "alice",
            "password": "hunter2",
            "nested": { "apiKey": "sk-abc123", "note": concat!("key is sk-a", "bcdefghijklmnopqrstuvwx") }
        }));

        assert_eq!(
            redacted,
            json!({
                "username": "alice",
                "password": "[REDACTED]",
                "nested": { "apiKey": "[REDACTED]", "note": "key is [REDACTED_OPENAI_KEY]" }
            })
        );
    }

    #[test]
    fn empty_input_is_handled_on_every_surface() {
        assert_eq!(scan(""), ScanResult::default());
        assert!(is_safe_to_store("", &StorePolicy::default()).safe);
        assert_eq!(redact_string(""), "");
        assert_eq!(redact_object(&json!("")), json!(""));
        assert!(!contains_secret(""));
    }

    #[test]
    fn a_very_long_non_matching_string_is_handled_on_every_surface() {
        let content =
            "lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod. ".repeat(1600);
        assert!(content.len() >= 100_000);

        let started = std::time::Instant::now();
        assert!(!scan(&content).found);
        assert!(is_safe_to_store(&content, &StorePolicy::default()).safe);
        assert_eq!(redact_string(&content), content);
        assert_eq!(redact_object(&json!(content)), json!(content));
        assert!(started.elapsed() < budget());
    }

    #[test]
    fn a_deeply_nested_value_is_handled() {
        let mut deeply_nested = json!({ "leaf": "password=hunter2" });
        for _ in 0..MAX_REDACTION_DEPTH + 5 {
            deeply_nested = json!({ "nested": deeply_nested });
        }

        let redacted = redact_object(&deeply_nested);
        assert!(redacted.is_object());
    }

    #[test]
    fn primitive_values_pass_through_redact_object() {
        for value in [json!(null), json!(42), json!(true)] {
            assert_eq!(redact_object(&value), value);
        }
    }

    #[test]
    fn non_ascii_content_around_a_match_is_preserved() {
        assert_eq!(
            redact_string(concat!(
                "caf\u{e9} AKIA",
                "ABCDEFGHIJKLMNOP \u{4f60}\u{597d}"
            )),
            "caf\u{e9} [REDACTED_AWS_ACCESS_KEY] \u{4f60}\u{597d}"
        );
    }

    #[test]
    fn a_value_ending_in_a_multibyte_character_is_redacted_whole() {
        let content = format!("token={}\u{e9}\u{e9}", "a".repeat(2047));
        let redacted = redact_string(&content);

        assert!(redacted.starts_with("[REDACTED_GENERIC_TOKEN]"));
        assert!(!redacted.contains('\u{fffd}'));
    }

    #[test]
    fn every_match_of_a_single_pattern_is_returned() {
        let secrets: Vec<String> = (0..600).map(|i| format!("AKIA{i:016}")).collect();
        let content = secrets.join(" ");

        let matches = scan(&content)
            .matches
            .into_iter()
            .filter(|m| m.pattern_id == "aws-access-key")
            .count();
        assert_eq!(matches, 600);

        let redacted = redact_string(&content);
        assert!(!redacted.contains("AKIA"));
        assert_eq!(redacted.matches("[REDACTED_AWS_ACCESS_KEY]").count(), 600);

        let via_value = redact_object(&json!({ "text": content }));
        assert!(!via_value["text"].as_str().unwrap().contains("AKIA"));
        assert!(
            !SecretScanner::new()
                .redact_string(&content)
                .contains("AKIA")
        );
    }

    fn oversized_input() -> String {
        format!(
            concat!("AKIA", "ABCDEFGHIJKLMNOP {}"),
            "x".repeat(MAX_SCAN_INPUT_LENGTH)
        )
    }

    #[test]
    fn oversized_input_is_reported_without_being_scanned() {
        let oversized = oversized_input();

        assert_eq!(
            scan(&oversized),
            ScanResult {
                found: false,
                matches: Vec::new(),
                oversized: true
            }
        );
        assert!(SecretScanner::new().scan(&oversized).oversized);
        assert!(contains_secret(&oversized));
    }

    #[test]
    fn an_oversized_scan_is_never_clean() {
        let result = scan(&oversized_input());

        assert!(!result.found);
        assert!(result.oversized);
        assert!(!result.is_clean());
    }

    #[test]
    fn a_scan_with_a_match_is_not_clean() {
        let result = scan(concat!("My OpenAI key is sk-a", "bcdefghijklmnopqrstuvwx"));

        assert!(result.found);
        assert!(!result.oversized);
        assert!(!result.is_clean());
    }

    #[test]
    fn a_small_input_without_secrets_is_clean() {
        let result = scan("nothing to see here");

        assert!(!result.found);
        assert!(!result.oversized);
        assert!(result.is_clean());
    }

    #[test]
    fn the_default_scan_result_is_clean() {
        assert!(ScanResult::default().is_clean());
    }

    #[test]
    fn input_of_exactly_the_limit_is_scanned() {
        let at_limit = "x".repeat(MAX_SCAN_INPUT_LENGTH);
        assert!(!scan(&at_limit).oversized);
    }

    #[test]
    fn redacting_oversized_input_replaces_it_wholesale() {
        let oversized = oversized_input();

        assert_eq!(redact_string(&oversized), OVERSIZED_INPUT_MARKER);
        assert_eq!(
            SecretScanner::new().redact_string(&oversized),
            OVERSIZED_INPUT_MARKER
        );
    }

    #[test]
    fn redacting_a_value_replaces_oversized_string_leaves() {
        let oversized = oversized_input();
        let redacted = redact_object(&json!({ "text": oversized, "nested": [oversized] }));

        assert_eq!(redacted["text"], OVERSIZED_INPUT_MARKER);
        assert_eq!(redacted["nested"][0], OVERSIZED_INPUT_MARKER);
    }

    #[test]
    fn oversized_input_is_not_safe_to_store() {
        let oversized = oversized_input();
        let result = is_safe_to_store(&oversized, &StorePolicy::default());

        assert!(!result.safe);
        assert!(result.reason.unwrap().contains("maximum scannable length"));
        assert!(result.matches.is_empty());
        assert!(result.scan.oversized);
        assert!(
            !SecretScanner::new()
                .is_safe_to_store(&oversized, &StorePolicy::default())
                .safe
        );
    }

    #[test]
    fn touching_matches_are_both_kept() {
        let result = scan_isolated(
            "1234ABCD",
            vec![
                custom_pattern("engine-spec-adjacent-left", Confidence::High, "1234"),
                custom_pattern("engine-spec-adjacent-right", Confidence::High, "ABCD"),
            ],
        );

        let mut ids: Vec<&str> = result
            .matches
            .iter()
            .map(|m| m.pattern_id.as_str())
            .collect();
        ids.sort_unstable();
        assert_eq!(
            ids,
            ["engine-spec-adjacent-left", "engine-spec-adjacent-right"]
        );
    }

    #[test]
    fn the_higher_confidence_match_wins_a_genuine_overlap() {
        let result = scan_isolated(
            "XXXXXXXXXX",
            vec![
                custom_pattern("engine-spec-overlap-low", Confidence::Low, "XXXXXXXXXX"),
                custom_pattern("engine-spec-overlap-high", Confidence::High, "XXXXX"),
            ],
        );

        assert_eq!(result.matches.len(), 1);
        assert_eq!(result.matches[0].pattern_id, "engine-spec-overlap-high");
    }

    #[test]
    fn an_overlap_cluster_keeps_one_match_and_a_distant_match_survives() {
        let content = format!("aaaaabbbbb{}ccccc", "X".repeat(20));
        let result = scan_isolated(
            &content,
            vec![
                custom_pattern("engine-spec-cluster-low", Confidence::Low, "aaaaa"),
                custom_pattern("engine-spec-cluster-high", Confidence::High, "aabb"),
                custom_pattern("engine-spec-cluster-far", Confidence::Medium, "ccccc"),
            ],
        );

        let mut ids: Vec<&str> = result
            .matches
            .iter()
            .map(|m| m.pattern_id.as_str())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, ["engine-spec-cluster-far", "engine-spec-cluster-high"]);
    }

    #[test]
    fn a_wide_low_match_overlapping_two_touching_narrow_matches_collapses_to_one() {
        let result = scan_isolated(
            "0123456789",
            vec![
                custom_pattern("engine-spec-chain-wide", Confidence::Low, "0123456789"),
                custom_pattern("engine-spec-chain-left", Confidence::High, "01234"),
                custom_pattern("engine-spec-chain-right", Confidence::High, "56789"),
            ],
        );

        assert_eq!(result.matches.len(), 1);
        assert_eq!(result.matches[0].pattern_id, "engine-spec-chain-left");
    }

    #[test]
    fn a_confidence_tie_keeps_the_earliest_start() {
        let result = scan_isolated(
            "ABCDEFG",
            vec![
                custom_pattern("engine-spec-tie-late", Confidence::High, "DEFG"),
                custom_pattern("engine-spec-tie-early", Confidence::High, "ABCDE"),
            ],
        );

        assert_eq!(result.matches.len(), 1);
        assert_eq!(result.matches[0].pattern_id, "engine-spec-tie-early");
    }

    #[test]
    fn a_validator_rejection_discards_the_match() {
        let pattern = custom_pattern("engine-spec-validated", Confidence::High, r"\d+")
            .with_validator(|text| text.len() >= 3);
        let result = scan_isolated("12 and 123", vec![pattern]);

        assert_eq!(result.matches.len(), 1);
        assert_eq!(result.matches[0].location, 7..10);
    }

    #[test]
    fn a_custom_matcher_with_invalid_ranges_cannot_panic_the_scan() {
        let pattern = SecretPattern::new(
            "engine-spec-bad-ranges",
            SecretPatternClass::GenericSecret,
            "bad ranges",
            Confidence::High,
            Matcher::custom(|_| {
                vec![
                    Range { start: 5, end: 2 },
                    Range { start: 3, end: 3 },
                    100..200,
                    1..2,
                ]
            }),
        );
        let result = scan_isolated("a\u{e9}b", vec![pattern]);

        assert_eq!(result.matches.len(), 1);
        assert_eq!(result.matches[0].location, 1..3);
    }

    #[test]
    fn scan_results_feed_apply_redaction() {
        let content = concat!("key is sk-a", "bcdefghijklmnopqrstuvwx");
        let result = scan(content);
        assert_eq!(
            apply_redaction(content, &result.matches),
            "key is [REDACTED_OPENAI_KEY]"
        );
    }

    #[test]
    fn concurrent_scans_and_registrations_do_not_interfere() {
        let scanner = std::sync::Arc::new(SecretScanner::new());
        let handles: Vec<_> = (0..4)
            .map(|worker| {
                let scanner = std::sync::Arc::clone(&scanner);
                std::thread::spawn(move || {
                    let id = format!("engine-spec-concurrent-{worker}");
                    scanner
                        .register_pattern(custom_pattern(
                            &id,
                            Confidence::High,
                            "CONCURRENT_MARKER",
                        ))
                        .map_err(|_| ())?;
                    for _ in 0..20 {
                        if !scanner.scan(concat!("AKIA", "ABCDEFGHIJKLMNOP")).found {
                            return Err(());
                        }
                    }
                    Ok(())
                })
            })
            .collect();

        for handle in handles {
            assert_eq!(handle.join().unwrap(), Ok(()));
        }
    }

    fn isolated_options(patterns: Vec<SecretPattern>) -> ScanOptions {
        ScanOptions {
            exclude_pattern_ids: built_in_patterns().iter().map(|p| p.id.clone()).collect(),
            additional_patterns: patterns,
            ..ScanOptions::default()
        }
    }

    #[test]
    fn a_lower_confidence_overlap_tail_is_redacted_with_the_winner() {
        assert_eq!(
            redact_string("token: 4111 1111 1111 1111"),
            "[REDACTED_GENERIC_TOKEN]"
        );
        assert_eq!(
            redact_string("Bearer 555-123-4567"),
            "[REDACTED_GENERIC_BEARER_TOKEN]"
        );
        assert_eq!(
            SecretScanner::new().redact_string("token: 4111 1111 1111 1111"),
            "[REDACTED_GENERIC_TOKEN]"
        );
        assert_eq!(
            redact_object(&json!({ "note": "Bearer 555-123-4567" })),
            json!({ "note": "[REDACTED_GENERIC_BEARER_TOKEN]" })
        );
    }

    #[test]
    fn reported_matches_keep_the_winner_span_while_redaction_uses_the_union() {
        let content = "token: 4111 1111 1111 1111";
        let result = scan(content);

        let winner = result
            .matches
            .iter()
            .find(|m| m.pattern_id == "generic-token")
            .unwrap();
        assert_eq!(winner.location, 0.."token: 4111".len());
        assert_eq!(result.matches.len(), 1);
        assert_eq!(
            apply_redaction(content, &result.matches),
            "[REDACTED_GENERIC_TOKEN] 1111 1111 1111"
        );
        assert_eq!(redact_string(content), "[REDACTED_GENERIC_TOKEN]");
    }

    #[test]
    fn a_partially_overlapping_low_span_is_covered_by_a_narrower_high_winner() {
        let options = isolated_options(vec![
            custom_pattern("engine-spec-wide-low", Confidence::Low, "WIDELEFTSECRETxyz"),
            custom_pattern("engine-spec-narrow-high", Confidence::High, "WIDELEFT"),
        ]);

        assert_eq!(
            redact_string_with("q WIDELEFTSECRETxyz r", &options),
            "q [REDACTED_ENGINE_SPEC_NARROW_HIGH] r"
        );
    }

    #[test]
    fn a_chain_of_overlaps_is_replaced_by_one_marker() {
        let options = isolated_options(vec![
            custom_pattern("engine-spec-chain-a", Confidence::Low, "aaaabbbb"),
            custom_pattern("engine-spec-chain-b", Confidence::High, "bbbbcccc"),
            custom_pattern("engine-spec-chain-c", Confidence::Medium, "ccccdddd"),
        ]);

        assert_eq!(
            redact_string_with("x aaaabbbbccccdddd y", &options),
            "x [REDACTED_ENGINE_SPEC_CHAIN_B] y"
        );
    }

    #[test]
    fn adjacent_matches_each_keep_their_own_marker() {
        let options = isolated_options(vec![
            custom_pattern("engine-spec-adjacent-left", Confidence::High, "1234"),
            custom_pattern("engine-spec-adjacent-right", Confidence::High, "ABCD"),
        ]);

        assert_eq!(
            redact_string_with("x1234ABCDy", &options),
            "x[REDACTED_ENGINE_SPEC_ADJACENT_LEFT][REDACTED_ENGINE_SPEC_ADJACENT_RIGHT]y"
        );
    }

    #[test]
    fn union_spans_are_snapped_to_character_boundaries() {
        let pattern = SecretPattern::new(
            "engine-spec-inside-char",
            SecretPatternClass::GenericSecret,
            "inside a character",
            Confidence::High,
            Matcher::custom(|_| std::iter::once(2..3).collect()),
        );
        let options = isolated_options(vec![pattern]);

        // Bytes 1..3 are the two bytes of U+00E9; the span 2..3 widens to cover the character.
        assert_eq!(
            redact_string_with("a\u{e9}b", &options),
            "a[REDACTED_ENGINE_SPEC_INSIDE_CHAR]b"
        );
    }

    #[test]
    fn redaction_never_truncates_a_long_value() {
        let long = "a".repeat(3000);
        assert_eq!(
            redact_string(&format!("password={long}")),
            "[REDACTED_GENERIC_PASSWORD]"
        );
        assert_eq!(
            redact_string(&format!("token={long}")),
            "[REDACTED_GENERIC_TOKEN]"
        );
        assert_eq!(
            redact_string(&format!("before Bearer {long} after")),
            "before [REDACTED_GENERIC_BEARER_TOKEN] after"
        );
    }

    #[test]
    fn a_mebibyte_value_is_redacted_whole_within_budget() {
        for keyword in ["password=", "token=", "Bearer "] {
            let content = format!(
                "{keyword}{}",
                "a".repeat(MAX_SCAN_INPUT_LENGTH - keyword.len())
            );
            assert_eq!(content.len(), MAX_SCAN_INPUT_LENGTH);

            let started = std::time::Instant::now();
            let redacted = redact_string(&content);
            assert!(started.elapsed() < budget());
            assert!(redacted.len() < 64, "{keyword}");
            assert!(!redacted.contains("aaaa"), "{keyword}");
        }
    }

    #[test]
    fn adversarial_input_scans_in_linear_time_at_a_raised_four_mebibyte_limit() {
        const FOUR_MIB: usize = 4 * 1_048_576;
        let options = ScanOptions::default().with_max_input_length(FOUR_MIB);
        let marker = "-----BEGIN RSA PRIVATE KEY-----";
        let inputs = [
            format!("password={}", "a".repeat(FOUR_MIB - 9)),
            format!("Bearer {}", "a".repeat(FOUR_MIB - 7)),
            "password=***".repeat(FOUR_MIB / 12),
            marker.repeat(FOUR_MIB / marker.len()),
        ];
        for (index, content) in inputs.iter().enumerate() {
            assert!(content.len() <= FOUR_MIB);
            assert_within_budget(&format!("4 MiB input {index}"), || {
                let result = scan_with(content, &options);
                assert!(!result.oversized);
                assert!(result.found);
                let _ = redact_string_with(content, &options);
            });
        }
    }

    #[test]
    fn placeholder_passwords_scan_in_linear_time_at_the_input_limit() {
        for unit in ["password=***", "password=<x>"] {
            let content = unit.repeat(MAX_SCAN_INPUT_LENGTH / unit.len());
            let started = std::time::Instant::now();
            let _ = scan(&content);
            assert!(started.elapsed() < budget(), "{unit}");
        }
    }

    #[test]
    fn a_repeated_private_key_marker_scans_in_linear_time_at_the_input_limit() {
        let marker = "-----BEGIN RSA PRIVATE KEY-----";
        let content = marker.repeat(MAX_SCAN_INPUT_LENGTH / marker.len());
        let started = std::time::Instant::now();
        let redacted = redact_string(&content);
        assert!(started.elapsed() < budget());
        // Unterminated blocks fail closed: the markers are redacted, never passed through.
        assert!(!redacted.contains("PRIVATE KEY"));
        assert!(redacted.contains("[REDACTED_PEM_PRIVATE_KEY]"));
    }

    #[test]
    fn a_nested_private_key_marker_leaves_no_outer_body_in_clear() {
        let content = "-----BEGIN RSA PRIVATE KEY-----\nMIIBOUTERBODYLEAK1\n-----BEGIN RSA PRIVATE KEY-----\nMIIBINNERBODY0001\n-----END RSA PRIVATE KEY-----";
        let redacted = redact_string(content);

        assert_eq!(redacted, "[REDACTED_PEM_PRIVATE_KEY]");
    }

    #[test]
    fn oversized_input_gives_the_same_verdict_through_both_entry_points() {
        let oversized = "a".repeat(MAX_SCAN_INPUT_LENGTH + 1);
        let policy = StorePolicy::default();

        let direct = apply_store_policy(&scan(&oversized), &policy);
        let gate = is_safe_to_store(&oversized, &policy);

        assert!(!direct.safe);
        assert!(!gate.safe);
        assert_eq!((&direct.matches, &direct.scan), (&gate.matches, &gate.scan));
        // The gate knows the limit it applied; `apply_store_policy` only sees the `ScanResult`.
        assert_eq!(
            direct.reason.as_deref(),
            Some("Input exceeds the maximum scannable length and was not scanned")
        );
        assert_eq!(
            gate.reason,
            Some(format!(
                "Input exceeds the maximum scannable length of {MAX_SCAN_INPUT_LENGTH} bytes and was not scanned"
            ))
        );
    }

    #[test]
    fn object_keys_are_redacted_like_strings() {
        let redacted = redact_object(&json!({
            concat!("AKIA", "ABCDEFGHIJKLMNOP"): "plain",
            "postgres://user:pass@host/db": "plain",
            "note": "plain",
        }));

        assert_eq!(
            redacted,
            json!({
                "[REDACTED_AWS_ACCESS_KEY]": "plain",
                // The original key holds the whole token `pass`, so its value is replaced too.
                "[REDACTED_URL_EMBEDDED_CREDENTIALS]": REDACTED_MARKER,
                "note": "plain",
            })
        );
    }

    #[test]
    fn a_secret_in_a_sensitive_looking_key_is_redacted_in_key_and_value() {
        let redacted = redact_object(&json!({
            concat!("token=sk-a", "bcdefghijklmnopqrstuvwx"): "x",
            "other": "y",
        }));

        let object = redacted.as_object().unwrap();
        assert_eq!(object.len(), 2);
        assert_eq!(object["other"], "y");
        let (key, value) = object.iter().find(|(key, _)| *key != "other").unwrap();
        assert!(!key.contains("sk-abc"));
        assert!(key.starts_with("[REDACTED_"));
        assert_eq!(value, REDACTED_MARKER);
    }

    #[test]
    fn benign_keys_are_unchanged_and_keep_their_order() {
        let redacted = redact_object(&json!({
            "zeta": 1,
            "alpha": "a",
            concat!("AKIA", "ABCDEFGHIJKLMNOP"): 2,
            "mid": [ { concat!("AKIA", "ABCDEFGHIJKLMNOP"): "deep", "plain": true } ],
        }));

        let object = redacted.as_object().unwrap();
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(keys, ["zeta", "alpha", "[REDACTED_AWS_ACCESS_KEY]", "mid"]);
        assert_eq!(
            redacted["mid"][0],
            json!({ "[REDACTED_AWS_ACCESS_KEY]": "deep", "plain": true })
        );
    }

    #[test]
    fn colliding_redacted_keys_are_all_kept_with_numbered_suffixes() {
        let redacted = redact_object(&json!({
            "jane@example.com": 1,
            "john@example.com": 2,
            "joan@example.com": 3,
            "[REDACTED_EMAIL_ADDRESS]#2": 4,
        }));

        let object = redacted.as_object().unwrap();
        assert_eq!(object.len(), 4);
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "[REDACTED_EMAIL_ADDRESS]",
                "[REDACTED_EMAIL_ADDRESS]#2",
                "[REDACTED_EMAIL_ADDRESS]#3",
                "[REDACTED_EMAIL_ADDRESS]#2#2",
            ]
        );
        assert_eq!(object["[REDACTED_EMAIL_ADDRESS]"], 1);
        assert_eq!(object["[REDACTED_EMAIL_ADDRESS]#2"], 2);
        assert_eq!(object["[REDACTED_EMAIL_ADDRESS]#3"], 3);
        assert_eq!(object["[REDACTED_EMAIL_ADDRESS]#2#2"], 4);
    }

    #[test]
    fn key_redaction_honours_scan_options() {
        let options = ScanOptions {
            exclude_pattern_ids: vec!["aws-access-key".to_owned()],
            ..ScanOptions::default()
        };
        let value = json!({ concat!("AKIA", "ABCDEFGHIJKLMNOP"): "plain" });

        assert_eq!(redact_object_with(&value, &options), value);
        assert_ne!(redact_object(&value), value);
    }

    #[test]
    fn keys_are_redacted_at_every_depth_and_inside_arrays() {
        let redacted = redact_object(&json!({
            "outer": { concat!("AKIA", "ABCDEFGHIJKLMNOP"): { "inner": [ { concat!("AKIA", "ABCDEFGHIJKLMNOP"): 1 } ] } }
        }));

        assert_eq!(
            redacted,
            json!({
                "outer": { "[REDACTED_AWS_ACCESS_KEY]": { "inner": [ { "[REDACTED_AWS_ACCESS_KEY]": 1 } ] } }
            })
        );
    }

    /// A deterministic xorshift64 generator for the seeded property tests.
    struct XorShift(u64);

    impl XorShift {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, bound: usize) -> usize {
            usize::try_from(self.next() % bound as u64).unwrap_or(0)
        }
    }

    /// Fragments that start or complete built-in patterns, plus multi-byte and separator characters,
    /// so random concatenations hit pattern edges and character boundaries.
    const FRAGMENTS: [&str; 40] = [
        "a",
        "Z",
        "0",
        "7",
        " ",
        "\n",
        "\t",
        "=",
        ":",
        "\"",
        "'",
        "@",
        "/",
        ".",
        "-",
        "_",
        "&",
        "\u{e9}",
        "\u{4f60}",
        "\u{1f600}",
        "\u{a0}",
        "\u{3000}",
        "\u{301}",
        "\u{17f}",
        "password=",
        "token: ",
        "Bearer ",
        "eyJ",
        "sk-",
        "AKIA",
        "https://",
        "u:p@",
        "-----BEGIN RSA PRIVATE KEY-----",
        "-----END RSA PRIVATE KEY-----",
        "4111 1111 ",
        "555-123-4567",
        "123-45-",
        "glpat-",
        "xoxb-",
        "\"api_key\": \"",
    ];

    fn random_text(rng: &mut XorShift) -> String {
        let pieces = rng.below(24);
        (0..pieces)
            .map(|_| FRAGMENTS[rng.below(FRAGMENTS.len())])
            .collect()
    }

    #[test]
    fn seeded_random_inputs_never_panic_and_prefiltering_changes_nothing() {
        let mut rng = XorShift(0x9E37_79B9_7F4A_7C15);
        let registry = Registry::with_built_ins();
        let options = ScanOptions::default();
        for _ in 0..3000 {
            let text = random_text(&mut rng);
            assert_eq!(
                registry.views_with(&text, &options, Prefiltering::On),
                registry.views_with(&text, &options, Prefiltering::Off),
                "{text:?}"
            );
            assert_eq!(contains_secret(&text), scan(&text).found, "{text:?}");
            let _ = redact_string(&text);
            let _ = redact_object(&json!({ text.clone(): [text.clone(), { "k": text }] }));
        }
    }

    #[test]
    fn prefiltering_changes_nothing_on_the_test_corpus() {
        let registry = Registry::with_built_ins();
        let options = ScanOptions::default();
        let corpus = [
            "token=abc123XYZ and reach me at test@example.com or +1 555-123-4567",
            concat!("AWS_ACCESS_KEY_ID=AKIA", "ABCDEFGHIJKLMNOP"),
            concat!(
                "aws_",
                "secret_access_key: abcdefghijABCDEFGHIJ0123456789+/abcdefgh"
            ),
            "postgres://user:pass@host/db",
            "Authorization: Bearer abc.def-ghi",
            "-----BEGIN PRIVATE KEY-----\nbody\n-----END PRIVATE KEY-----",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.sig",
            "card 4532 0151 1283 0366 and ssn 123-45-6789",
            "{\"password\": \"hunter2hunter2\", \"access_token\": \"abcdefghijklmnopqrstuvwxyz\"}",
            "APP_DB_PASSWORD=hunter2hunter2 pwd=xxxSecret1",
            concat!(
                "glpa",
                "t-abcdefghijklmnopqrstu npm_",
                "abcdefghijklmnopqrstuvwxyz0123456789"
            ),
            concat!(
                "SKab",
                "cdef0123456789abcdef0123456789 https://hooks.slack.com/services/T0/B0/xyz"
            ),
        ];
        for text in corpus {
            assert_eq!(
                registry.views_with(text, &options, Prefiltering::On),
                registry.views_with(text, &options, Prefiltering::Off),
                "{text:?}"
            );
            assert!(scan(text).found, "{text:?}");
        }
    }

    #[test]
    fn prefiltering_changes_nothing_on_the_bearer_corpus() {
        let registry = Registry::with_built_ins();
        let options = ScanOptions::default();
        for text in [
            "the bearer token is required",
            "Bearer authentication is used",
            "use a bearer token.",
            "Bearer abc.def.ghi and bearer token. BEARER AbcdefGhijk",
            "Bearer a1b2c3d4e5f6, bearer\u{a0}x",
            "Authorization: Bearer token",
        ] {
            assert_eq!(
                registry.views_with(text, &options, Prefiltering::On),
                registry.views_with(text, &options, Prefiltering::Off),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_built_in_with_a_replaced_matcher_ignores_its_prefilter() {
        let mut pattern = built_in_patterns()
            .iter()
            .find(|p| p.id == "openai-key")
            .unwrap()
            .clone();
        pattern.id = "engine-spec-replaced-matcher".to_owned();
        pattern.matcher = Regex::new("NO_SK_PREFIX_HERE").unwrap().into();
        let result = scan_isolated("text NO_SK_PREFIX_HERE text", vec![pattern]);
        assert_eq!(result.matches.len(), 1);
    }

    #[test]
    fn an_additional_pattern_reusing_a_built_in_id_still_runs() {
        let options = ScanOptions::default()
            .with_excluded_pattern("email-address")
            .with_additional_pattern(custom_pattern(
                "openai-key",
                Confidence::High,
                "CUSTOM_MARKER_42",
            ));
        assert!(scan_with("has CUSTOM_MARKER_42", &options).found);
    }

    #[test]
    fn a_poisoned_scanner_registry_is_recovered() {
        let scanner = SecretScanner::new();
        let poisoned = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _guard = scanner.registry.patterns.write().unwrap();
                    panic!("poison the registry lock");
                })
                .join()
        });
        assert!(poisoned.is_err());
        assert!(scanner.registry.patterns.is_poisoned());

        assert!(scanner.scan(concat!("AKIA", "ABCDEFGHIJKLMNOP")).found);
        assert!(scanner.contains_secret(concat!("AKIA", "ABCDEFGHIJKLMNOP")));
        assert_eq!(
            scanner.redact_string(concat!("AKIA", "ABCDEFGHIJKLMNOP")),
            "[REDACTED_AWS_ACCESS_KEY]"
        );
        scanner
            .register_pattern(custom_pattern(
                "engine-spec-after-poison",
                Confidence::High,
                "AFTER_POISON",
            ))
            .unwrap();
        assert!(scanner.scan("AFTER_POISON").found);
    }

    #[test]
    fn store_decisions_never_carry_the_secret_in_the_reason() {
        let secrets = [
            concat!("sk-a", "bcdefghijklmnopqrstuvwx"),
            concat!("AKIA", "ABCDEFGHIJKLMNOP"),
            "hunter2hunter2",
            "4532015112830366",
            "jane@example.com",
        ];
        let content = format!(
            "key {} id {} password={} card {} mail {}",
            secrets[0], secrets[1], secrets[2], secrets[3], secrets[4]
        );
        for policy in [
            StorePolicy::default(),
            StorePolicy::default().with_block_confidence_at_or_above(Confidence::Low),
            StorePolicy::default()
                .with_block_confidence_at_or_above(Confidence::High)
                .with_block_on_medium_confidence_count(100),
        ] {
            let gate = is_safe_to_store(&content, &policy);
            let direct = apply_store_policy(&scan(&content), &policy);
            for result in [&gate, &direct] {
                let reason = result.reason.as_deref().unwrap_or_default();
                assert!(!reason.is_empty());
                for secret in secrets {
                    assert!(!reason.contains(secret), "{reason}");
                }
                for found in &result.scan.matches {
                    for secret in secrets {
                        assert!(!found.context.contains(secret), "{}", found.context);
                    }
                }
            }
        }
        // Low-only content is safe but gets an informational reason, without the value.
        let low_only = is_safe_to_store("mail jane@example.com", &StorePolicy::default());
        assert!(low_only.safe);
        assert!(!low_only.reason.unwrap().contains("jane@example.com"));
    }

    #[test]
    fn contains_secret_agrees_with_scan() {
        for text in [
            "",
            "plain",
            concat!("AKIA", "ABCDEFGHIJKLMNOP"),
            "4532-0151-1283-0367",
            "4532-0151-1283-0366",
        ] {
            assert_eq!(contains_secret(text), scan(text).found, "{text}");
            assert_eq!(
                SecretScanner::new().contains_secret(text),
                scan(text).found,
                "{text}"
            );
        }
    }

    /// The value `redact_object_with` must produce, rebuilt leaf by leaf from
    /// `redact_string_with`, so the prepared-once object path is checked against the per-text
    /// path (keys are not sensitive in the inputs below and do not collide).
    fn redacted_leaf_by_leaf(value: &Value, options: &ScanOptions) -> Value {
        match value {
            Value::String(text) => Value::String(redact_string_with(text, options)),
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| redacted_leaf_by_leaf(item, options))
                    .collect(),
            ),
            Value::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(key, entry)| {
                        (
                            redact_string_with(key, options),
                            redacted_leaf_by_leaf(entry, options),
                        )
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    #[test]
    fn redact_object_matches_per_leaf_redaction_under_every_option() {
        let value = json!({
            "note": concat!("password=hunter2 and AKIA", "ABCDEFGHIJKLMNOP"),
            concat!("AKIA", "ABCDEFGHIJKLMNOP"): "key in a key",
            "nested": [
                "", "x", "mail jane@example.com", { "deep": ["TICKET-1234", "Bearer abc.def.ghi"] }
            ],
            "flag": true,
            "nothing": null,
            "short": "ok",
            "unicode": "caf\u{e9} 4532015112830366 \u{e9}",
        });
        let ticket = custom_pattern("engine-spec-ticket", Confidence::High, r"TICKET-\d{4}");
        for options in [
            ScanOptions::default(),
            ScanOptions::default().with_excluded_pattern("aws-access-key"),
            ScanOptions::default().with_additional_pattern(ticket.clone()),
            ScanOptions::default()
                .with_additional_pattern(ticket)
                .with_excluded_pattern("email-address")
                .with_confidence("generic-password", Confidence::Low),
            ScanOptions::default().with_max_input_length(12),
            ScanOptions::default().with_min_assignment_value_length(8),
        ] {
            assert_eq!(
                redact_object_with(&value, &options),
                redacted_leaf_by_leaf(&value, &options),
                "{options:?}"
            );
        }
    }

    #[test]
    fn numbers_redact_like_their_text_with_only_medium_or_high_matches() {
        let low_to_medium =
            ScanOptions::default().with_confidence("phone-number", Confidence::Medium);
        let value = json!({ "card": 4_111_111_111_111_111_u64, "ts": 1_700_000_000_u64, "n": 7 });
        assert_eq!(
            redact_object(&value),
            json!({ "card": "[REDACTED_CREDIT_CARD_NUMBER]", "ts": 1_700_000_000_u64, "n": 7 })
        );
        // An override lifts a ten-digit phone-shaped number to medium, so it is redacted: a
        // digit-count shortcut that skips short numbers would miss it.
        assert_eq!(
            redact_object_with(&value, &low_to_medium)["ts"],
            json!("[REDACTED_PHONE_NUMBER]")
        );
    }

    #[test]
    fn empty_and_one_byte_texts_are_still_scanned_by_a_matching_pattern() {
        let single = custom_pattern("engine-spec-single", Confidence::High, "^Z$");
        let options = ScanOptions::default().with_additional_pattern(single);
        assert_eq!(
            redact_object_with(&json!({ "Z": ["Z", ""] }), &options),
            json!({ "[REDACTED_ENGINE_SPEC_SINGLE]": ["[REDACTED_ENGINE_SPEC_SINGLE]", ""] })
        );
        assert_eq!(
            redact_string_with("Z", &options),
            "[REDACTED_ENGINE_SPEC_SINGLE]"
        );
    }

    #[test]
    fn warm_up_is_idempotent_and_changes_no_result() {
        let before = scan(concat!("password=hunter2 AKIA", "ABCDEFGHIJKLMNOP"));
        warm_up();
        warm_up();
        assert_eq!(
            scan(concat!("password=hunter2 AKIA", "ABCDEFGHIJKLMNOP")),
            before
        );
        assert!(missing_built_in_patterns().is_empty());
    }

    #[test]
    fn entries_precompute_the_prefilter_and_placeholder() {
        for entry in BUILT_IN_ENTRIES.iter() {
            assert!(entry.prefilter.is_some(), "{}", entry.pattern.id);
            assert_eq!(
                entry.placeholder,
                format!(
                    "[REDACTED_{}]",
                    entry.pattern.id.to_uppercase().replace('-', "_")
                )
            );
        }
        let mut replaced = built_in_patterns()
            .iter()
            .find(|p| p.id == "openai-key")
            .unwrap()
            .clone();
        replaced.matcher = Regex::new("X").unwrap().into();
        assert_eq!(Entry::new(replaced).prefilter, None);
    }
}
