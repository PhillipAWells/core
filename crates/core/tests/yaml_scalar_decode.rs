//! Differential test of the two scalar decoders: `ScalarRef::decode` (the CST
//! view) and the composer behind `Document::value` must give the same text for
//! every scalar of the vendored yaml-test-suite and the configuration corpus.
//!
//! The CST and the composed value are walked in lockstep: a sequence item by
//! item, a mapping entry by entry in source order (the composed mapping keeps
//! insertion order). A mapping whose entries cannot pair with the composed
//! entries one to one (a merge key, or a repeated key under `LastWins`) is not
//! descended; an alias is skipped, its anchored node is visited where it is
//! written. Every scalar that composes to a string (directly or under a tag the
//! core schema does not interpret) must decode to that string. The test then
//! asserts that every style was compared in block and in flow context, and
//! block scalars with and without an indentation indicator. Failure output
//! names the case and the scalar's position, never its content.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "yaml/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use pawells_core::yaml::{
    DuplicateKeys, LimitKind, Limits, NodeKind, NodeRef, Options, Path, Position, ScalarStyle,
    Segment, Stream, SyntaxKind, Value, YamlError,
};

/// What a compared scalar was: style, inside a flow collection, and (block
/// scalars only) whether its header has an indentation indicator.
type Category = (&'static str, bool, bool);

#[derive(Default)]
struct Tally {
    compared: BTreeMap<Category, usize>,
    failures: Vec<String>,
}

fn style_name(style: ScalarStyle) -> &'static str {
    match style {
        ScalarStyle::Plain => "plain",
        ScalarStyle::SingleQuoted => "single-quoted",
        ScalarStyle::DoubleQuoted => "double-quoted",
        ScalarStyle::Literal => "literal",
        ScalarStyle::Folded => "folded",
    }
}

fn in_flow(node: NodeRef<'_>) -> bool {
    let mut at = node.parent();
    while let Some(parent) = at {
        if matches!(
            parent.kind(),
            NodeKind::FlowMapping | NodeKind::FlowSequence
        ) {
            return true;
        }
        at = parent.parent();
    }
    false
}

fn has_indicator(raw: &str) -> bool {
    raw.chars()
        .skip(1)
        .take_while(|c| matches!(c, '+' | '-' | '0'..='9'))
        .any(|c| matches!(c, '1'..='9'))
}

fn untagged(value: &Value) -> &Value {
    match value {
        Value::Tagged(tagged) => untagged(tagged.value()),
        other => other,
    }
}

fn walk(stream: &Stream, name: &str, node: NodeRef<'_>, value: &Value, tally: &mut Tally) {
    let value = untagged(value);
    if let Some(scalar) = node.as_scalar() {
        let Value::String(composed) = value else {
            return;
        };
        let style = scalar.style();
        let block = matches!(style, ScalarStyle::Literal | ScalarStyle::Folded);
        let category = (
            style_name(style),
            in_flow(node),
            block && has_indicator(scalar.raw()),
        );
        *tally.compared.entry(category).or_default() += 1;
        let at = stream.position(node.span().start);
        match scalar.decode() {
            Ok(decoded) if decoded == *composed => {}
            Ok(_) => tally.failures.push(format!(
                "{name}: {category:?} at {}:{} decodes differently",
                at.line, at.column
            )),
            Err(error) => tally.failures.push(format!(
                "{name}: {category:?} at {}:{} fails to decode: {error}",
                at.line, at.column
            )),
        }
        return;
    }
    if let (Some(sequence), Value::Sequence(items)) = (node.as_sequence(), value) {
        if sequence.items().count() == items.len() {
            for (item, item_value) in sequence.items().zip(items) {
                walk(stream, name, item, item_value, tally);
            }
        }
        return;
    }
    if let (Some(mapping), Value::Mapping(map)) = (node.as_mapping(), value) {
        let entries: Vec<_> = mapping.entries().collect();
        let merge = entries.iter().any(|entry| {
            entry
                .key()
                .and_then(|key| key.as_scalar())
                .is_some_and(|key| key.style() == ScalarStyle::Plain && key.raw() == "<<")
        });
        if merge || entries.len() != map.len() {
            return;
        }
        for (entry, (key, entry_value)) in entries.iter().zip(map.iter()) {
            if let Some(key_node) = entry.key() {
                walk(stream, name, key_node, key, tally);
            }
            if let Some(value_node) = entry.value() {
                walk(stream, name, value_node, entry_value, tally);
            }
        }
    }
}

fn check_text(name: &str, text: &str, options: &Options, tally: &mut Tally) {
    let Ok(stream) = Stream::parse(text, options) else {
        return;
    };
    for document in stream.documents() {
        let Ok(value) = document.value() else {
            continue;
        };
        if let Some(root) = document.root() {
            walk(&stream, name, root, &value, tally);
        }
    }
}

fn corpus_inputs() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("gitlab");
    let mut names: Vec<String> = fs::read_dir(&dir)
        .expect("corpus directory")
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let text = fs::read_to_string(dir.join(&name).join("in.yml")).expect("in.yml");
            (name, text)
        })
        .collect()
}

#[test]
fn scalar_ref_decode_equals_the_composed_string_over_suite_and_corpus() {
    let mut tally = Tally::default();
    let last_wins = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
    for case in common::cases() {
        if case.is_error() {
            continue;
        }
        let Some(text) = case.read_text("in.yaml") else {
            continue;
        };
        check_text(&case.id, &text, &last_wins, &mut tally);
    }
    for (name, text) in corpus_inputs() {
        check_text(&name, &text, &Options::new(), &mut tally);
    }
    assert!(
        tally.failures.is_empty(),
        "{} divergences:\n{}",
        tally.failures.len(),
        tally.failures.join("\n")
    );
    let wanted: [Category; 9] = [
        ("plain", false, false),
        ("plain", true, false),
        ("single-quoted", false, false),
        ("single-quoted", true, false),
        ("double-quoted", false, false),
        ("double-quoted", true, false),
        ("literal", false, false),
        ("literal", false, true),
        ("folded", false, false),
    ];
    for category in wanted {
        assert!(
            tally.compared.get(&category).copied().unwrap_or(0) > 0,
            "no scalar of {category:?} was compared"
        );
    }
    assert!(
        tally
            .compared
            .get(&("folded", false, true))
            .copied()
            .unwrap_or(0)
            > 0,
        "no folded scalar with an indentation indicator was compared"
    );
}

fn lookup<'v>(value: &'v Value, path: &Path) -> Option<&'v Value> {
    let mut at = value;
    for segment in path.segments() {
        at = match (segment, at) {
            (Segment::Key(key), Value::Mapping(map)) => map.get(&Value::String(key.clone()))?,
            (Segment::Index(index), Value::Sequence(items)) => items.get(*index)?,
            _ => return None,
        };
    }
    Some(at)
}

/// Block scalars with and without an indentation indicator, at the top level,
/// in a block mapping, in a block sequence, in a compact nested sequence and in
/// a zero-indented sequence: both decoders agree with the spec-correct text.
#[test]
fn block_scalars_decode_alike_with_and_without_an_indicator() {
    // (input, path to the scalar, decoded text)
    let table: [(&str, Path, &str); 10] = [
        ("--- |\nfoo\n", Path::root(), "foo\n"),
        ("--- |1\n  foo\n", Path::root(), "  foo\n"),
        ("a: |\n  x\n   y\n", Path::root().key("a"), "x\n y\n"),
        ("a: |2\n   x\n  y\n", Path::root().key("a"), " x\ny\n"),
        (
            "a:\n  b: >1-\n    x\n",
            Path::root().key("a").key("b"),
            " x",
        ),
        ("- |\n  x\n", Path::root().index(0), "x\n"),
        ("- >2\n   x\n", Path::root().index(0), " x\n"),
        ("- - |1\n     x\n", Path::root().index(0).index(0), "  x\n"),
        ("a:\n- |1\n  x\n", Path::root().key("a").index(0), " x\n"),
        (
            "a:\n  - |+\n    x\n\n",
            Path::root().key("a").index(0),
            "x\n\n",
        ),
    ];
    for (text, path, want) in table {
        let stream = Stream::parse(text, &Options::new()).expect(text);
        let document = stream.documents().next().expect("one document");
        let composed = document.value().expect(text);
        let composed = lookup(&composed, &path).expect(text);
        assert_eq!(composed.as_str(), Some(want), "{text}");
        let node = document.get(&path).expect(text);
        let decoded = node.as_scalar().expect(text).decode().expect(text);
        assert_eq!(decoded, want, "{text}");
    }
}

/// A scalar the scanner rejects is reported with its line and column: an
/// invalid escape at its backslash, a scalar over the limit inside the scalar.
#[test]
fn decode_errors_carry_their_location() {
    // An invalid escape in a double-quoted scalar on line 3.
    let text = "a: 1\nb:\n  - \"x\\zy\"\n";
    let error = Stream::parse(text, &Options::new()).expect_err("bad escape");
    let YamlError::Syntax {
        kind: SyntaxKind::InvalidEscape,
        at,
    } = error
    else {
        panic!("not an escape error");
    };
    assert_eq!(at.position, Position::new(3, 7));
    assert_eq!(
        text.get(at.span.start..).and_then(|s| s.get(..1)),
        Some("\\")
    );
    // A literal scalar over the scalar limit, in flow-free block context.
    let limited = Options::new().with_limits(Limits::new().with_max_scalar_bytes(3));
    let text = "a: 1\nb: |\n  abcdef\n";
    let error = Stream::parse(text, &limited).expect_err("over the limit");
    let YamlError::Limit {
        limit: LimitKind::ScalarBytes,
        at,
    } = error
    else {
        panic!("not a scalar limit error");
    };
    assert!(at.position.line >= 2, "line {}", at.position.line);
    assert!(at.span.start >= text.find('|').expect("header"));
}
