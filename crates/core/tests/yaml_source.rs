//! Tests of the source model: spans, line index, errors, limits and options.
//!
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
use pawells_core::yaml::{
    DuplicateKeys, EncodingKind, LimitKind, Limits, LineIndex, Location, Options, Position,
    SemanticKind, Span, SyntaxKind, YamlError,
};

fn pos(text: &str, offset: usize) -> (usize, usize) {
    let p = LineIndex::new(text).position(text, offset);
    (p.line, p.column)
}

#[test]
fn span_basics() {
    let s = Span::new(2, 5);
    assert_eq!(s.len(), 3);
    assert!(!s.is_empty());
    assert!(Span::new(4, 4).is_empty());
    assert_eq!(Span::new(5, 2).len(), 0);
    assert!(Span::new(5, 2).is_empty());
    assert_eq!(s.slice("abcdefg"), Some("cde"));
    assert_eq!(s.slice("abc"), None);
    assert_eq!(Span::new(1, 2).slice("\u{e9}x"), None);
}

#[test]
fn line_index_table() {
    // (case, text, offset, line, column)
    let cases: &[(&str, &str, usize, usize, usize)] = &[
        ("empty", "", 0, 1, 1),
        ("empty past end", "", 9, 1, 1),
        ("start", "abc", 0, 1, 1),
        ("middle", "abc", 2, 1, 3),
        ("end", "abc", 3, 1, 4),
        ("past end", "abc", 99, 1, 4),
        ("lf second line", "a\nbc", 2, 2, 1),
        ("lf second line col", "a\nbc", 3, 2, 2),
        ("at the lf", "a\nbc", 1, 1, 2),
        ("lf at end", "a\n", 2, 2, 1),
        ("cr line", "a\rbc", 2, 2, 1),
        ("cr at cr", "a\rbc", 1, 1, 2),
        ("crlf second line", "a\r\nbc", 3, 2, 1),
        ("crlf at lf", "a\r\nbc", 2, 1, 3),
        ("crlf at cr", "a\r\nbc", 1, 1, 2),
        ("crlf col", "a\r\nbc", 4, 2, 2),
        ("lf cr is two breaks", "a\n\rb", 3, 3, 1),
        ("two crs", "a\r\rb", 3, 3, 1),
        ("blank lines", "\n\n\nx", 3, 4, 1),
        ("tab is one column", "\tx", 1, 1, 2),
        ("multi-byte first", "\u{e9}x", 2, 1, 2),
        ("inside multi-byte maps to char", "\u{e9}x", 1, 1, 1),
        ("inside 3-byte char", "a\u{20ac}b", 3, 1, 2),
        ("after 3-byte char", "a\u{20ac}b", 4, 1, 3),
        ("4-byte char", "\u{1f600}x", 4, 1, 2),
        ("nel is content", "a\u{85}b", 3, 1, 3),
        ("ls is content", "a\u{2028}b", 4, 1, 3),
        ("bom offset 0", "\u{feff}ab", 0, 1, 1),
        ("bom inside", "\u{feff}ab", 1, 1, 1),
        ("bom after", "\u{feff}ab", 3, 1, 1),
        ("bom then second char", "\u{feff}ab", 4, 1, 2),
        ("bom only end", "\u{feff}", 3, 1, 1),
        ("bom next line", "\u{feff}a\nb", 5, 2, 1),
        ("bom not at start counts", "a\u{feff}b", 4, 1, 3),
    ];
    for (name, text, offset, line, column) in cases {
        assert_eq!(pos(text, *offset), (*line, *column), "case: {name}");
    }
}

#[test]
fn line_index_lines() {
    let index = LineIndex::new("a\r\nb\rc\nd");
    assert_eq!(index.line_count(), 4);
    assert_eq!(index.line_start(0), None);
    assert_eq!(index.line_start(1), Some(0));
    assert_eq!(index.line_start(2), Some(3));
    assert_eq!(index.line_start(3), Some(5));
    assert_eq!(index.line_start(4), Some(7));
    assert_eq!(index.line_start(5), None);
    assert_eq!(LineIndex::new("").line_count(), 1);
    assert_eq!(LineIndex::new("a\n").line_count(), 2);
    assert_eq!(LineIndex::new("\r\n").line_count(), 2);
}

#[test]
fn locate_uses_span_start() {
    let text = "ab\ncd";
    let index = LineIndex::new(text);
    let at = index.locate(text, Span::new(4, 5));
    assert_eq!(at.span, Span::new(4, 5));
    assert_eq!(at.position, Position::new(2, 2));
}

#[test]
fn every_offset_of_mixed_text_is_monotonic() {
    let text = "\u{feff}a\u{e9}\r\n\t\u{1f600}\rz\n";
    let index = LineIndex::new(text);
    let mut last = (1, 1);
    for offset in 0..=text.len() {
        let p = index.position(text, offset);
        let now = (p.line, p.column);
        assert!(now >= last || now.0 > last.0, "offset {offset}");
        last = now;
    }
}

#[test]
fn limits_defaults() {
    let l = Limits::default();
    assert_eq!(l, Limits::new());
    assert_eq!(l.max_bytes(), 8 * 1024 * 1024);
    assert_eq!(l.max_depth(), 64);
    assert_eq!(l.max_nodes(), 1_000_000);
    assert_eq!(l.max_scalar_bytes(), 1024 * 1024);
    assert_eq!(l.max_documents(), 10_000);
    assert_eq!(l.max_anchors(), 10_000);
    assert_eq!(l.max_tag_directives(), 64);
}

#[test]
fn limits_builders_set_and_clamp() {
    let cap = usize::try_from(u32::MAX).unwrap_or(usize::MAX);
    let l = Limits::new()
        .with_max_bytes(10)
        .with_max_depth(0)
        .with_max_nodes(3)
        .with_max_scalar_bytes(4)
        .with_max_documents(5)
        .with_max_anchors(6)
        .with_max_tag_directives(7);
    assert_eq!(l.max_bytes(), 10);
    assert_eq!(l.max_depth(), 0);
    assert_eq!(l.max_nodes(), 3);
    assert_eq!(l.max_scalar_bytes(), 4);
    assert_eq!(l.max_documents(), 5);
    assert_eq!(l.max_anchors(), 6);
    assert_eq!(l.max_tag_directives(), 7);

    let big = Limits::new()
        .with_max_bytes(usize::MAX)
        .with_max_depth(usize::MAX)
        .with_max_nodes(usize::MAX)
        .with_max_scalar_bytes(usize::MAX)
        .with_max_documents(usize::MAX)
        .with_max_anchors(usize::MAX)
        .with_max_tag_directives(usize::MAX);
    for v in [
        big.max_bytes(),
        big.max_depth(),
        big.max_nodes(),
        big.max_scalar_bytes(),
        big.max_documents(),
        big.max_anchors(),
        big.max_tag_directives(),
    ] {
        assert_eq!(v, cap);
    }
    // Exactly the cap is kept.
    assert_eq!(Limits::new().with_max_bytes(cap).max_bytes(), cap);
}

#[test]
fn options_defaults_and_builders() {
    let o = Options::default();
    assert_eq!(o, Options::new());
    assert_eq!(o.duplicate_keys(), DuplicateKeys::Error);
    assert!(o.merge_keys());
    assert_eq!(*o.limits(), Limits::new());
    assert_eq!(DuplicateKeys::default(), DuplicateKeys::Error);

    let limits = Limits::new().with_max_depth(3);
    let o = Options::new()
        .with_limits(limits)
        .with_duplicate_keys(DuplicateKeys::LastWins)
        .with_merge_keys(false);
    assert_eq!(o.limits().max_depth(), 3);
    assert_eq!(o.duplicate_keys(), DuplicateKeys::LastWins);
    assert!(!o.merge_keys());
}

const SYNTAX: &[SyntaxKind] = &[
    SyntaxKind::Internal,
    SyntaxKind::Unsupported,
    SyntaxKind::UnexpectedCharacter,
    SyntaxKind::UnexpectedToken,
    SyntaxKind::ControlCharacter,
    SyntaxKind::MisplacedByteOrderMark,
    SyntaxKind::ReservedIndicator,
    SyntaxKind::TabIndentation,
    SyntaxKind::BadIndentation,
    SyntaxKind::UnterminatedQuoted,
    SyntaxKind::UnterminatedFlow,
    SyntaxKind::MismatchedBracket,
    SyntaxKind::InvalidEscape,
    SyntaxKind::DocumentMarkerInScalar,
    SyntaxKind::ImplicitKeyTooLong,
    SyntaxKind::ImplicitKeyMultiline,
    SyntaxKind::MissingValue,
    SyntaxKind::TrailingContent,
    SyntaxKind::InvalidDirective,
    SyntaxKind::DuplicateDirective,
    SyntaxKind::UnsupportedVersion,
    SyntaxKind::InvalidTag,
    SyntaxKind::UndefinedTagHandle,
    SyntaxKind::InvalidAnchorName,
    SyntaxKind::PropertiesOnAlias,
    SyntaxKind::InvalidBlockScalarHeader,
    SyntaxKind::InvalidBlockScalarIndent,
];

const LIMITS: &[LimitKind] = &[
    LimitKind::Bytes,
    LimitKind::Depth,
    LimitKind::Nodes,
    LimitKind::ScalarBytes,
    LimitKind::Documents,
    LimitKind::Anchors,
    LimitKind::TagDirectives,
    LimitKind::TreeSize,
];

const SEMANTIC: &[SemanticKind] = &[
    SemanticKind::Unsupported,
    SemanticKind::DuplicateKey,
    SemanticKind::UnknownAlias,
    SemanticKind::RecursiveAlias,
    SemanticKind::TagMismatch,
    SemanticKind::IntegerOutOfRange,
    SemanticKind::BadMerge,
    SemanticKind::ExpectedOneDocument,
];

const ENCODING: &[EncodingKind] = &[
    EncodingKind::InvalidUtf8,
    EncodingKind::Utf16,
    EncodingKind::Utf32,
];

fn all_errors(at: Location) -> Vec<YamlError> {
    let mut v = Vec::new();
    v.extend(SYNTAX.iter().map(|&kind| YamlError::Syntax { kind, at }));
    v.extend(LIMITS.iter().map(|&limit| YamlError::Limit { limit, at }));
    v.extend(
        SEMANTIC
            .iter()
            .map(|&kind| YamlError::Semantic { kind, at }),
    );
    v.extend(ENCODING.iter().map(|&kind| YamlError::Encoding { kind }));
    v
}

#[test]
fn error_display_is_fixed_distinct_and_located() {
    let at = Location::new(Span::new(3, 4), Position::new(7, 9));
    let errors = all_errors(at);
    let mut seen = Vec::new();
    for e in &errors {
        let text = e.to_string();
        assert!(!text.is_empty());
        assert!(!seen.contains(&text), "duplicate display text: {text}");
        match e {
            YamlError::Encoding { .. } => {
                assert!(!text.contains("line"));
                assert_eq!(e.location(), None);
            }
            _ => {
                assert!(text.ends_with("at line 7, column 9"), "{text}");
                assert_eq!(e.location(), Some(at));
            }
        }
        seen.push(text);
    }
    assert_eq!(
        YamlError::Syntax {
            kind: SyntaxKind::TabIndentation,
            at
        }
        .to_string(),
        "syntax error: tab used as indentation at line 7, column 9"
    );
}

#[test]
fn errors_never_contain_input_text() {
    // The secret sits in the text the location was computed from; the error type
    // has no way to hold it, and no output may show it.
    let secret = "S3CR3T-VALUE";
    let text = format!("K3Y-NAME: {secret}\n");
    let index = LineIndex::new(&text);
    let span = Span::new(10, 10 + secret.len());
    let at = index.locate(&text, span);
    for e in all_errors(at) {
        for rendered in [
            e.to_string(),
            format!("{e:?}"),
            format!("{e:#?}"),
            format!("{:?}", e.location()),
        ] {
            assert!(!rendered.contains(secret));
            assert!(!rendered.contains("S3CR3T"));
            assert!(!rendered.contains("K3Y"));
        }
    }
    let o = Options::new();
    assert!(!format!("{o:?}").contains(secret));
}

#[test]
fn errors_are_comparable_and_cloneable() {
    let at = Location::new(Span::new(0, 1), Position::new(1, 1));
    let a = YamlError::Limit {
        limit: LimitKind::Depth,
        at,
    };
    assert_eq!(a.clone(), a);
    assert_ne!(
        a,
        YamlError::Limit {
            limit: LimitKind::Nodes,
            at
        }
    );
}
