//! Core-schema scalar resolution: table-driven cases from `data/resolve/cases.tsv`.
//!
//! `resolve.rs` is pure and self-contained, so the test compiles the source
//! file directly instead of going through a public API.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "../src/yaml/compose/resolve.rs"]
mod resolve;

use resolve::{CoreTag, Resolved, Style, TagMismatch, coerce, resolve, resolve_plain};

const CASES: &str = include_str!("data/yaml/resolve/cases.tsv");

fn unescape(field: &str) -> String {
    let mut out = String::new();
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn style_of(name: &str) -> Option<Style> {
    Some(match name {
        "plain" => Style::Plain,
        "single" => Style::SingleQuoted,
        "double" => Style::DoubleQuoted,
        "literal" => Style::Literal,
        "folded" => Style::Folded,
        _ => return None,
    })
}

fn tag_of(name: &str) -> Option<Option<CoreTag>> {
    Some(match name {
        "-" => None,
        "str" => Some(CoreTag::Str),
        "int" => Some(CoreTag::Int),
        "float" => Some(CoreTag::Float),
        "bool" => Some(CoreTag::Bool),
        "null" => Some(CoreTag::Null),
        _ => return None,
    })
}

/// The expected outcome of a case.
#[derive(Debug)]
enum Expect {
    Value(Resolved),
    Mismatch,
}

fn float_of(text: &str) -> Option<f64> {
    match text {
        "inf" => Some(f64::INFINITY),
        "-inf" => Some(f64::NEG_INFINITY),
        "nan" => Some(f64::NAN),
        "-0" => Some(-0.0),
        other => other.parse().ok(),
    }
}

fn expect_of(text: &str) -> Option<Expect> {
    Some(match text {
        "null" => Expect::Value(Resolved::Null),
        "str" => Expect::Value(Resolved::Str),
        "overflow" => Expect::Value(Resolved::IntOverflow),
        "mismatch" => Expect::Mismatch,
        "bool:true" => Expect::Value(Resolved::Bool(true)),
        "bool:false" => Expect::Value(Resolved::Bool(false)),
        _ => {
            if let Some(n) = text.strip_prefix("int:") {
                Expect::Value(Resolved::Int(n.parse().ok()?))
            } else if let Some(n) = text.strip_prefix("uint:") {
                Expect::Value(Resolved::UInt(n.parse().ok()?))
            } else {
                let n = text.strip_prefix("float:")?;
                Expect::Value(Resolved::Float(float_of(n)?))
            }
        }
    })
}

fn same(got: &Resolved, want: &Resolved) -> bool {
    match (got, want) {
        (Resolved::Float(a), Resolved::Float(b)) => {
            (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
        }
        _ => got == want,
    }
}

struct Case {
    line: usize,
    tag: Option<CoreTag>,
    style: Style,
    input: String,
    expect: Expect,
}

fn load() -> Vec<Case> {
    let mut cases = Vec::new();
    for (index, raw) in CASES.lines().enumerate() {
        let line = index + 1;
        // Data files are byte-exact; tolerate a CRLF checkout all the same.
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if raw.is_empty() || raw.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = raw.split('\t').collect();
        assert_eq!(fields.len(), 4, "cases.tsv line {line}: expected 4 columns");
        let tag = tag_of(fields[0]);
        let style = style_of(fields[1]);
        let expect = expect_of(fields[3]);
        assert!(
            tag.is_some() && style.is_some() && expect.is_some(),
            "cases.tsv line {line}: unknown tag, style or expectation"
        );
        if let (Some(tag), Some(style), Some(expect)) = (tag, style, expect) {
            cases.push(Case {
                line,
                tag,
                style,
                input: unescape(fields[2]),
                expect,
            });
        }
    }
    cases
}

#[test]
fn table_has_enough_rows() {
    assert!(load().len() >= 120);
}

#[test]
fn every_case_resolves_as_expected() {
    for case in load() {
        let result = match case.tag {
            None => Ok(resolve(&case.input, case.style)),
            Some(tag) => coerce(tag, &case.input, case.style),
        };
        let ok = match (&result, &case.expect) {
            (Ok(got), Expect::Value(want)) => same(got, want),
            (Err(TagMismatch), Expect::Mismatch) => true,
            _ => false,
        };
        assert!(ok, "cases.tsv line {}: unexpected result", case.line);
    }
}

#[test]
fn untagged_plain_agrees_with_resolve_plain() {
    for case in load() {
        if case.tag.is_none() && case.style == Style::Plain {
            assert!(
                same(
                    &resolve_plain(&case.input),
                    &resolve(&case.input, Style::Plain)
                ),
                "cases.tsv line {}: resolve and resolve_plain differ",
                case.line
            );
        }
    }
}

#[test]
fn nan_resolves_to_nan() {
    assert!(matches!(resolve_plain(".nan"), Resolved::Float(f) if f.is_nan()));
}

#[test]
fn negative_zero_float_keeps_its_sign() {
    assert!(
        matches!(resolve_plain("-0.0"), Resolved::Float(f) if f.is_sign_negative() && f == 0.0)
    );
}

#[test]
fn every_prefix_of_numeric_text_resolves_without_panic() {
    let samples = [
        "0x1F",
        "0o17",
        "-9223372036854775808",
        "18446744073709551616",
        "1.5e-3",
        "-.INF",
        "é1",
        "1é",
        "0xé",
    ];
    for sample in samples {
        for end in (0..=sample.len()).filter(|&i| sample.is_char_boundary(i)) {
            let prefix = sample.get(..end).unwrap_or("");
            let _ = resolve_plain(prefix);
            let _ = coerce(CoreTag::Int, prefix, Style::Plain);
            let _ = coerce(CoreTag::Float, prefix, Style::Plain);
        }
    }
}

#[test]
fn debug_of_resolved_is_redacted() {
    for (text, needle) in [
        ("918273645", "918273645"),
        ("18446744073709551000", "18446744073709551000"),
        ("3.14159265", "3.14159"),
    ] {
        let r = resolve_plain(text);
        for dbg in [format!("{r:?}"), format!("{r:#?}")] {
            assert!(!dbg.contains(needle), "{dbg}");
            assert!(dbg.contains("<redacted>"), "{dbg}");
        }
    }
}
