//! Event-golden conformance harness over the vendored yaml-test-suite.
//!
//! For every case: a valid input must be accepted, keep text identity (I1) and
//! project to exactly the events of `test.event`; an invalid input (the case
//! has an `error` marker) must be rejected; no case may panic. The cases that
//! do not conform are listed in `tests/data/yaml/yaml-test-suite/known-failures.txt`
//! (`id<TAB>reason<TAB>follow-up`) and the ratchet test keeps that list equal
//! to the true failing set: a listed case that passes fails the test and so
//! does a failing case that is not listed. The harness rewrites nothing; the
//! ignored test `known_failures_table` prints the table for the single writer
//! of the file. Failure output carries case ids, error kinds and event
//! positions, never input text.
//!
//! The harness uses internal items (the CST, the parser, the scanner, the
//! event projection and the scalar decoders), which the crate does not export,
//! so this test compiles the defining modules directly; module names match the
//! crate's so `crate::yaml::...` paths inside them resolve. The scalar decoders sit
//! in private modules of the scanner, so their files are compiled a second time
//! at the root of this test.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![allow(
    dead_code,
    unused_imports,
    reason = "compiles library modules by #[path] without the rest of the crate, so items and imports that only other modules use look unused"
)]
// The scanner's decoder files are compiled twice on purpose (see above).
#![allow(clippy::duplicate_mod)]

mod yaml {
    #[path = "../../src/yaml/cst/mod.rs"]
    pub mod cst;
    #[path = "../../src/yaml/error.rs"]
    pub mod error;
    #[path = "../../src/yaml/events.rs"]
    pub mod events;
    #[path = "../../src/yaml/limits.rs"]
    pub mod limits;
    #[path = "../../src/yaml/parser/mod.rs"]
    pub mod parser;
    #[path = "../../src/yaml/scanner/mod.rs"]
    pub mod scanner;
    #[path = "../../src/yaml/span.rs"]
    pub mod span;
}

// The decoders (`decode_plain` and the others) and what they use.
#[path = "../src/yaml/scanner/block_scalar.rs"]
mod block_scalar;
#[path = "../src/yaml/scanner/plain.rs"]
mod plain;
#[path = "../src/yaml/scanner/quoted.rs"]
mod quoted;
#[path = "../src/yaml/scanner/reader.rs"]
mod reader;
#[path = "../src/yaml/scanner/token.rs"]
mod token;
#[path = "../src/yaml/scanner/trivia.rs"]
mod trivia;

#[path = "yaml/mod.rs"]
mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;

use common::events::{Event as Suite, Style, parse_events, render_line};
use token::Hint;
use yaml::cst::{Cst, NodeKind, ScalarStyle, TokenKind};
use yaml::error::{SyntaxKind, YamlError};
use yaml::events::{Event, EventKind, project};
use yaml::limits::Limits;
use yaml::parser::parse_stream;
use yaml::scanner::Scanner;

/// The failure clusters; each seeds one remediation item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Cluster {
    ScannerPlain,
    ScannerQuoted,
    ScannerBlockScalar,
    ScannerProps,
    ScannerMod,
    ParserBlock,
    ParserFlow,
    ParserMod,
    Tabs,
    Directives,
    Other,
}

const CLUSTERS: [Cluster; 11] = [
    Cluster::ScannerPlain,
    Cluster::ScannerQuoted,
    Cluster::ScannerBlockScalar,
    Cluster::ScannerProps,
    Cluster::ScannerMod,
    Cluster::ParserBlock,
    Cluster::ParserFlow,
    Cluster::ParserMod,
    Cluster::Tabs,
    Cluster::Directives,
    Cluster::Other,
];

impl Cluster {
    const fn name(self) -> &'static str {
        match self {
            Self::ScannerPlain => "scanner-plain",
            Self::ScannerQuoted => "scanner-quoted",
            Self::ScannerBlockScalar => "scanner-block-scalar",
            Self::ScannerProps => "scanner-props",
            Self::ScannerMod => "scanner-mod",
            Self::ParserBlock => "parser-block",
            Self::ParserFlow => "parser-flow",
            Self::ParserMod => "parser-mod",
            Self::Tabs => "tabs",
            Self::Directives => "directives",
            Self::Other => "other",
        }
    }

    /// The follow-up column: the remediation item of the cluster.
    fn follow_up(self) -> String {
        format!("R-{}", self.name())
    }
}

/// The verdict of one case.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    Pass,
    Fail { cluster: Cluster, detail: String },
}

/// Everything the tests need to know about one case.
struct Outcome {
    id: String,
    /// The case has an `error` marker.
    invalid: bool,
    /// The parser accepted the input.
    accepted: bool,
    /// The parser panicked on this case.
    panicked: bool,
    /// Identity (I1) problems of an accepted input; empty when it holds.
    identity: Vec<String>,
    /// The scanner alone ends with a syntax error.
    scanner_syntax_error: bool,
    verdict: Verdict,
}

fn suite_style(style: ScalarStyle) -> Style {
    match style {
        ScalarStyle::Plain => Style::Plain,
        ScalarStyle::SingleQuoted => Style::Single,
        ScalarStyle::DoubleQuoted => Style::Double,
        ScalarStyle::Literal => Style::Literal,
        ScalarStyle::Folded => Style::Folded,
    }
}

/// The 0-based column (in characters) of `offset`.
fn column(text: &str, offset: usize) -> i64 {
    let head = text.get(..offset).unwrap_or("");
    let start = head.rfind(['\n', '\r']).map_or(0, |i| i + 1);
    let line = head.get(start..).unwrap_or("");
    let line = if start == 0 {
        line.strip_prefix('\u{feff}').unwrap_or(line)
    } else {
        line
    };
    i64::try_from(line.chars().count()).unwrap_or(i64::MAX)
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%'
            && let Some(hex) = text.get(i + 1..i + 3)
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Expands a raw tag to the `<...>` notation of `test.event`.
fn expand_tag(raw: &str, handles: &[(String, String)]) -> Result<String, String> {
    if let Some(verbatim) = raw.strip_prefix("!<") {
        let uri = verbatim.strip_suffix('>').unwrap_or(verbatim);
        return Ok(format!("<{uri}>"));
    }
    if raw == "!" {
        return Ok("<!>".to_string());
    }
    let body = raw.get(1..).unwrap_or("");
    let (handle, suffix) = match body.find('!') {
        Some(i) => (
            raw.get(..i + 2).unwrap_or("!"),
            body.get(i + 1..).unwrap_or(""),
        ),
        None => ("!", body),
    };
    let prefix = handles
        .iter()
        .rev()
        .find(|(h, _)| h == handle)
        .map(|(_, p)| p.as_str())
        .or(match handle {
            "!!" => Some("tag:yaml.org,2002:"),
            "!" => Some("!"),
            _ => None,
        })
        .ok_or_else(|| "undefined tag handle".to_string())?;
    Ok(format!("<{prefix}{}>", percent_decode(suffix)))
}

/// The `%TAG` handles in the directive tokens between `from` and `to`.
fn tag_handles(cst: &Cst, from: usize, to: usize) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for token in cst.tokens() {
        let span = token.span();
        if token.kind() == TokenKind::Directive && span.start >= from && span.end <= to {
            let mut parts = token.text().split_whitespace();
            if parts.next() == Some("%TAG")
                && let (Some(handle), Some(prefix)) = (parts.next(), parts.next())
            {
                out.push((handle.to_string(), prefix.to_string()));
            }
        }
    }
    out
}

/// One open collection while walking the events.
struct Open {
    flow: bool,
    /// Column of the collection (block collections only).
    column: i64,
}

/// Converts the projection to the notation of `test.event`, decoding scalar
/// text and expanding tags. The error says what could not be converted.
fn suite_events(text: &str, cst: &Cst, events: &[Event]) -> Result<Vec<Suite>, String> {
    let limits = Limits::new();
    let mut out = Vec::with_capacity(events.len());
    let mut open: Vec<Open> = Vec::new();
    let mut handles: Vec<(String, String)> = Vec::new();
    let mut previous_end = 0usize;
    for event in events {
        let anchor = event
            .anchor
            .and_then(|s| s.slice(text))
            .map(|a| a.strip_prefix('&').unwrap_or(a).to_string());
        let tag = match event.tag.and_then(|s| s.slice(text)) {
            Some(raw) => Some(expand_tag(raw, &handles)?),
            None => None,
        };
        let converted = match event.kind {
            EventKind::StreamStart => Suite::StreamStart,
            EventKind::StreamEnd => Suite::StreamEnd,
            EventKind::DocumentStart { explicit } => {
                handles = tag_handles(cst, previous_end, event.span.start);
                Suite::DocStart { explicit }
            }
            EventKind::DocumentEnd { explicit } => {
                previous_end = event.span.end;
                handles.clear();
                Suite::DocEnd { explicit }
            }
            EventKind::MappingStart { flow } => {
                open.push(Open {
                    flow,
                    column: column(text, event.span.start),
                });
                Suite::MapStart { flow, anchor, tag }
            }
            EventKind::SequenceStart { flow } => {
                open.push(Open {
                    flow,
                    column: column(text, event.span.start),
                });
                Suite::SeqStart { flow, anchor, tag }
            }
            EventKind::MappingEnd => {
                open.pop();
                Suite::MapEnd
            }
            EventKind::SequenceEnd => {
                open.pop();
                Suite::SeqEnd
            }
            EventKind::Alias => {
                let raw = event.span.slice(text).unwrap_or("");
                Suite::Alias {
                    name: raw.strip_prefix('*').unwrap_or(raw).to_string(),
                }
            }
            EventKind::Scalar { style } => {
                let raw = event.span.slice(text).unwrap_or("");
                let hint = Hint {
                    indent: open.iter().rev().find(|o| !o.flow).map_or(-1, |o| o.column),
                    in_flow: open.iter().any(|o| o.flow),
                    json_like: false,
                    max_scalar_bytes: limits.max_scalar_bytes(),
                };
                let decoded = if raw.is_empty() {
                    Ok(String::new())
                } else {
                    match style {
                        ScalarStyle::Plain => plain::decode_plain(raw, hint),
                        ScalarStyle::SingleQuoted => quoted::decode_single_quoted(raw, hint),
                        ScalarStyle::DoubleQuoted => quoted::decode_double_quoted(raw, hint),
                        _ => block_scalar::decode_block_scalar(raw, hint),
                    }
                };
                match decoded {
                    Ok(text) => Suite::Scalar {
                        anchor,
                        tag,
                        style: suite_style(style),
                        text,
                    },
                    Err(error) => {
                        return Err(format!(
                            "decode {:?}: {:?}",
                            suite_style(style),
                            error.reason
                        ));
                    }
                }
            }
        };
        out.push(converted);
    }
    Ok(out)
}

/// The syntax error of running the scanner alone over `text`, if any.
fn scanner_error(text: &str) -> Option<YamlError> {
    let mut scanner = Scanner::new(text, &Limits::new()).ok()?;
    loop {
        match scanner.next_token() {
            Ok(Some(_)) => {}
            Ok(None) => return None,
            Err(error) => return Some(error),
        }
    }
}

const fn syntax_kind(error: &YamlError) -> Option<SyntaxKind> {
    match error {
        YamlError::Syntax { kind, .. } => Some(*kind),
        _ => None,
    }
}

fn error_offset(error: &YamlError) -> usize {
    error.location().map_or(0, |l| l.span.start)
}

fn has_directive_line(text: &str) -> bool {
    text.lines().any(|l| l.starts_with('%'))
}

/// Whether `offset` is inside an unclosed `[` or `{` (quotes and comments are
/// not understood; this is a heuristic for the cluster only).
fn inside_flow(text: &str, offset: usize) -> bool {
    let mut depth = 0i64;
    for c in text.get(..offset).unwrap_or("").chars() {
        match c {
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    depth > 0
}

fn char_at(text: &str, offset: usize) -> Option<char> {
    text.get(offset..)?.chars().next()
}

/// The cluster of a rejected valid input.
fn classify_rejection(text: &str, error: &YamlError) -> (Cluster, String) {
    let kind = syntax_kind(error);
    let detail = kind.map_or_else(|| "limit".to_string(), |k| format!("{k:?}"));
    let detail = format!("rejected: {detail}");
    let offset = error_offset(error);
    let Some(kind) = kind else {
        return (Cluster::Other, detail);
    };
    let cluster = match kind {
        SyntaxKind::InvalidDirective
        | SyntaxKind::DuplicateDirective
        | SyntaxKind::UnsupportedVersion
        | SyntaxKind::UndefinedTagHandle => Cluster::Directives,
        SyntaxKind::TabIndentation => Cluster::Tabs,
        _ if char_at(text, offset) == Some('\t') => Cluster::Tabs,
        _ if scanner_error(text).is_some() => match kind {
            SyntaxKind::UnterminatedQuoted | SyntaxKind::InvalidEscape => Cluster::ScannerQuoted,
            SyntaxKind::InvalidBlockScalarHeader | SyntaxKind::InvalidBlockScalarIndent => {
                Cluster::ScannerBlockScalar
            }
            SyntaxKind::InvalidTag
            | SyntaxKind::InvalidAnchorName
            | SyntaxKind::PropertiesOnAlias => Cluster::ScannerProps,
            SyntaxKind::DocumentMarkerInScalar | SyntaxKind::ReservedIndicator => {
                Cluster::ScannerPlain
            }
            _ => match char_at(text, offset) {
                Some('\'' | '"') => Cluster::ScannerQuoted,
                Some('|' | '>') => Cluster::ScannerBlockScalar,
                Some('&' | '*' | '!') => Cluster::ScannerProps,
                _ => Cluster::ScannerMod,
            },
        },
        SyntaxKind::UnterminatedFlow | SyntaxKind::MismatchedBracket => Cluster::ParserFlow,
        SyntaxKind::Internal | SyntaxKind::Unsupported => Cluster::Other,
        _ => {
            let line_start = text
                .get(..offset)
                .unwrap_or("")
                .rfind(['\n', '\r'])
                .map_or(0, |i| i + 1);
            let line = text.get(line_start..).unwrap_or("");
            if inside_flow(text, offset) {
                Cluster::ParserFlow
            } else if line.starts_with("---") || line.starts_with("...") {
                Cluster::ParserMod
            } else {
                Cluster::ParserBlock
            }
        }
    };
    (cluster, detail)
}

/// The cluster of an accepted invalid input.
fn classify_accepted(text: &str) -> (Cluster, String) {
    let cluster = if has_directive_line(text) {
        Cluster::Directives
    } else if text.contains('\t') {
        Cluster::Tabs
    } else if text.contains('[') || text.contains('{') {
        Cluster::ParserFlow
    } else if text
        .lines()
        .any(|l| l.trim_end().ends_with(['|', '>']) || l.contains(": |") || l.contains(": >"))
    {
        Cluster::ScannerBlockScalar
    } else if text.contains('"') || text.contains('\'') {
        Cluster::ScannerQuoted
    } else {
        Cluster::ParserBlock
    };
    (cluster, "accepted invalid input".to_string())
}

fn style_cluster(style: Style) -> Cluster {
    match style {
        Style::Plain => Cluster::ScannerPlain,
        Style::Single | Style::Double => Cluster::ScannerQuoted,
        Style::Literal | Style::Folded => Cluster::ScannerBlockScalar,
    }
}

const fn is_flow_event(event: &Suite) -> bool {
    matches!(
        event,
        Suite::MapStart { flow: true, .. } | Suite::SeqStart { flow: true, .. }
    )
}

/// The cluster of a projection that differs from `test.event` at `index`.
fn classify_mismatch(
    text: &str,
    expected: &[Suite],
    actual: &[Suite],
    index: usize,
) -> (Cluster, String) {
    let want = expected.get(index);
    let got = actual.get(index);
    let what = match (want, got) {
        (Some(_), None) => "events end early".to_string(),
        (None, Some(_)) => "extra events".to_string(),
        (Some(w), Some(g)) => format!(
            "event {index} differs: expected {}, got {}",
            event_name(w),
            event_name(g)
        ),
        (None, None) => "no difference".to_string(),
    };
    let cluster = if has_directive_line(text) {
        Cluster::Directives
    } else if text.contains('\t') {
        Cluster::Tabs
    } else {
        match (want, got) {
            (
                Some(Suite::Scalar {
                    anchor: wa,
                    tag: wt,
                    style: ws,
                    ..
                }),
                Some(Suite::Scalar {
                    anchor: ga,
                    tag: gt,
                    ..
                }),
            ) => {
                if wa != ga || wt != gt {
                    Cluster::ScannerProps
                } else {
                    style_cluster(*ws)
                }
            }
            (Some(w), Some(g)) if is_flow_event(w) || is_flow_event(g) => Cluster::ParserFlow,
            (Some(Suite::DocStart { .. } | Suite::DocEnd { .. }), _)
            | (_, Some(Suite::DocStart { .. } | Suite::DocEnd { .. })) => Cluster::ParserMod,
            _ if text.contains('[') || text.contains('{') => Cluster::ParserFlow,
            (Some(Suite::Scalar { style, .. }), _) => style_cluster(*style),
            _ => Cluster::ParserBlock,
        }
    };
    (cluster, what)
}

fn event_name(event: &Suite) -> &'static str {
    match event {
        Suite::StreamStart => "+STR",
        Suite::StreamEnd => "-STR",
        Suite::DocStart { .. } => "+DOC",
        Suite::DocEnd { .. } => "-DOC",
        Suite::MapStart { .. } => "+MAP",
        Suite::MapEnd => "-MAP",
        Suite::SeqStart { .. } => "+SEQ",
        Suite::SeqEnd => "-SEQ",
        Suite::Scalar { .. } => "=VAL",
        Suite::Alias { .. } => "=ALI",
    }
}

fn judge(case: &common::Case) -> Outcome {
    let id = case.id.clone();
    let invalid = case.is_error();
    let mut outcome = Outcome {
        id,
        invalid,
        accepted: false,
        panicked: false,
        identity: Vec::new(),
        scanner_syntax_error: false,
        verdict: Verdict::Pass,
    };
    let Some(text) = case.read_text("in.yaml") else {
        outcome.verdict = Verdict::Fail {
            cluster: Cluster::Other,
            detail: "input is not UTF-8".to_string(),
        };
        return outcome;
    };
    outcome.scanner_syntax_error = scanner_error(&text)
        .as_ref()
        .is_some_and(|e| syntax_kind(e).is_some());
    let parsed = parse_stream(&text, &Limits::new());
    let cst = match parsed {
        Err(error) => {
            if !invalid {
                let (cluster, detail) = classify_rejection(&text, &error);
                outcome.verdict = Verdict::Fail { cluster, detail };
            }
            return outcome;
        }
        Ok(cst) => cst,
    };
    outcome.accepted = true;
    if cst.text() != text {
        outcome.identity.push("text differs".to_string());
    }
    if cst.concat_tokens() != text {
        outcome
            .identity
            .push("tokens do not concatenate to the input".to_string());
    }
    if cst.verify().is_err() {
        outcome.identity.push("verify failed".to_string());
    }
    if invalid {
        let (cluster, detail) = classify_accepted(&text);
        outcome.verdict = Verdict::Fail { cluster, detail };
        return outcome;
    }
    let projected = match project(&cst) {
        Ok(events) => events,
        Err(_) => {
            outcome.verdict = Verdict::Fail {
                cluster: Cluster::Other,
                detail: "projection failed".to_string(),
            };
            return outcome;
        }
    };
    let Some(expected) = case
        .read_text("test.event")
        .and_then(|t| parse_events(&t).ok())
    else {
        outcome.verdict = Verdict::Fail {
            cluster: Cluster::Other,
            detail: "test.event unreadable".to_string(),
        };
        return outcome;
    };
    let actual = match suite_events(&text, &cst, &projected) {
        Ok(events) => events,
        Err(message) => {
            let cluster = if has_directive_line(&text) {
                Cluster::Directives
            } else if text.contains('\t') {
                Cluster::Tabs
            } else if let Some(style) = projected.iter().find_map(|e| match e.kind {
                EventKind::Scalar { style } => Some(style),
                _ => None,
            }) {
                style_cluster(suite_style(style))
            } else {
                Cluster::Other
            };
            outcome.verdict = Verdict::Fail {
                cluster,
                detail: message,
            };
            return outcome;
        }
    };
    if expected != actual {
        let index = expected
            .iter()
            .zip(&actual)
            .position(|(a, b)| a != b)
            .unwrap_or_else(|| expected.len().min(actual.len()));
        let (cluster, detail) = classify_mismatch(&text, &expected, &actual, index);
        outcome.verdict = Verdict::Fail { cluster, detail };
    }
    outcome
}

fn outcomes() -> &'static [Outcome] {
    static OUTCOMES: OnceLock<Vec<Outcome>> = OnceLock::new();
    OUTCOMES.get_or_init(|| {
        common::cases()
            .iter()
            .map(|case| {
                catch_unwind(AssertUnwindSafe(|| judge(case))).unwrap_or_else(|_| Outcome {
                    id: case.id.clone(),
                    invalid: case.is_error(),
                    accepted: false,
                    panicked: true,
                    identity: Vec::new(),
                    scanner_syntax_error: false,
                    verdict: Verdict::Fail {
                        cluster: Cluster::Other,
                        detail: "panicked".to_string(),
                    },
                })
            })
            .collect()
    })
}

fn failing() -> BTreeMap<&'static str, (Cluster, &'static str)> {
    outcomes()
        .iter()
        .filter_map(|o| match &o.verdict {
            Verdict::Pass => None,
            Verdict::Fail { cluster, detail } => Some((o.id.as_str(), (*cluster, detail.as_str()))),
        })
        .collect()
}

#[test]
fn the_suite_is_present() {
    assert!(!outcomes().is_empty());
}

#[test]
fn no_case_panics() {
    let panicked: Vec<&str> = outcomes()
        .iter()
        .filter(|o| o.panicked)
        .map(|o| o.id.as_str())
        .collect();
    assert!(panicked.is_empty(), "cases that panic: {panicked:?}");
}

#[test]
fn every_accepted_input_keeps_text_identity() {
    let broken: Vec<String> = outcomes()
        .iter()
        .filter(|o| o.accepted && !o.identity.is_empty())
        .map(|o| format!("{}: {}", o.id, o.identity.join(", ")))
        .collect();
    assert!(broken.is_empty(), "identity broken: {broken:?}");
}

#[test]
fn projection_is_balanced_for_every_accepted_input() {
    for case in common::cases() {
        let Some(text) = case.read_text("in.yaml") else {
            continue;
        };
        let Ok(cst) = parse_stream(&text, &Limits::new()) else {
            continue;
        };
        let events = project(&cst).unwrap_or_default();
        let mut depth = 0i64;
        for event in &events {
            match event.kind {
                EventKind::MappingStart { .. }
                | EventKind::SequenceStart { .. }
                | EventKind::DocumentStart { .. }
                | EventKind::StreamStart => depth += 1,
                EventKind::MappingEnd
                | EventKind::SequenceEnd
                | EventKind::DocumentEnd { .. }
                | EventKind::StreamEnd => depth -= 1,
                _ => {}
            }
            assert!(depth >= 0, "{}: end before start", case.id);
        }
        assert_eq!(depth, 0, "{}: unbalanced events", case.id);
        assert!(!events.is_empty(), "{}: no events", case.id);
    }
}

#[test]
fn conformance_ratchet() {
    let list = common::known_failures().expect("known-failures.txt is well formed");
    let listed: BTreeSet<&str> = list.iter().map(|k| k.id.as_str()).collect();
    assert_eq!(listed.len(), list.len(), "known-failures.txt repeats an id");
    let failing = failing();
    let now_pass: Vec<&str> = listed
        .iter()
        .copied()
        .filter(|id| !failing.contains_key(id))
        .collect();
    let unlisted: Vec<String> = failing
        .iter()
        .filter(|(id, _)| !listed.contains(**id))
        .map(|(id, (cluster, detail))| format!("{id} [{}] {detail}", cluster.name()))
        .collect();
    assert!(
        now_pass.is_empty(),
        "listed but passing (remove from known-failures.txt): {now_pass:?}"
    );
    assert!(
        unlisted.is_empty(),
        "failing but not listed ({}): {unlisted:?}",
        unlisted.len()
    );
}

#[test]
fn known_failures_use_the_cluster_vocabulary() {
    let list = common::known_failures().expect("known-failures.txt is well formed");
    let by_name: BTreeMap<&str, Cluster> = CLUSTERS.iter().map(|c| (c.name(), *c)).collect();
    for entry in &list {
        let cluster = entry.reason.split(':').next().unwrap_or("");
        assert!(
            by_name.contains_key(cluster),
            "{}: reason does not start with a cluster name",
            entry.id
        );
        assert_eq!(
            entry.follow_up,
            format!("R-{cluster}"),
            "{}: follow-up does not match the cluster",
            entry.id
        );
    }
}

/// Prints the table for `known-failures.txt` and the cluster counts. Run with
/// `cargo test -p pawells-core --features yaml --test yaml_suite_events known_failures_table -- --ignored --nocapture`;
/// the single writer of the file copies the lines between the markers.
#[test]
#[ignore = "prints the known-failures table; writes nothing"]
fn known_failures_table() {
    let failing = failing();
    println!("TABLE-BEGIN");
    println!("# Cases that do not yet pass the conformance harness: id<TAB>reason<TAB>follow-up.");
    println!(
        "# reason: <cluster>: <detail>; follow-up: R-<cluster> (the remediation item of the cluster)."
    );
    println!(
        "# Ratchet (tests/yaml_suite_events.rs): a listed case that passes fails the test and so does a failing case that is not listed."
    );
    for (id, (cluster, detail)) in &failing {
        println!(
            "{id}\t{}: {detail}\t{}",
            cluster.name(),
            cluster.follow_up()
        );
    }
    println!("TABLE-END");
    let total = outcomes().len();
    let invalid = outcomes().iter().filter(|o| o.invalid).count();
    println!(
        "cases: {total} ({invalid} invalid, {} valid)",
        total - invalid
    );
    println!("failing: {}", failing.len());
    for cluster in CLUSTERS {
        let ids: Vec<&str> = failing
            .iter()
            .filter(|(_, (c, _))| *c == cluster)
            .map(|(id, _)| *id)
            .collect();
        println!(
            "CLUSTER {} {}: {}",
            cluster.name(),
            ids.len(),
            ids.join(" ")
        );
    }
    let scanner_errors: Vec<&Outcome> = outcomes()
        .iter()
        .filter(|o| o.scanner_syntax_error)
        .collect();
    let expected_errors = scanner_errors.iter().filter(|o| o.invalid).count();
    println!(
        "scanner-level syntax errors: {} (of which suite error cases: {})",
        scanner_errors.len(),
        expected_errors
    );
    let accepted_invalid = outcomes()
        .iter()
        .filter(|o| o.invalid && o.accepted)
        .count();
    println!("invalid cases accepted by the parser: {accepted_invalid}");
    let rejected_valid = outcomes()
        .iter()
        .filter(|o| !o.invalid && !o.accepted)
        .count();
    println!("valid cases rejected by the parser: {rejected_valid}");
    let identity_ok = outcomes()
        .iter()
        .filter(|o| o.accepted && o.identity.is_empty())
        .count();
    let accepted = outcomes().iter().filter(|o| o.accepted).count();
    println!("accepted: {accepted}, identity holds: {identity_ok}");
}
