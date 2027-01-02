// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![cfg(feature = "yaml-serde")]
//! `to_string` and `to_string_with` (R358) and the typed law (R359) of
//! `docs/spec-emit.md`.

use std::collections::BTreeMap;
use std::fmt::Debug;

use pawells_core::yaml::{
    EmitError, EmitOptions, LimitKind, Limits, Mapping, Number, SerError, SerKind, Tag, Tagged,
    Value, emit, from_str, from_str_with, to_string, to_string_with, to_value_with,
};
use serde::de::DeserializeOwned;
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};

const SECRET: &str = "SECRET-9Kd-do-not-leak";

/// Strings that look like other types or like syntax.
const TRICKY: &[&str] = &[
    "",
    "1.10",
    "1",
    "-5",
    "+7",
    "1.0",
    "1e3",
    "true",
    "False",
    "null",
    "Null",
    "~",
    "on",
    "yes",
    "n",
    "=",
    "0x1F",
    "0o17",
    "0777",
    "1:30",
    "2000-01-01",
    ".inf",
    "-.inf",
    ".nan",
    ".",
    "99999999999999999999",
    "<<",
    "a: b",
    "a:",
    "a #b",
    "# c",
    "- x",
    "? y",
    "{x}",
    "[y]",
    "&anchor",
    "*alias",
    "!tag",
    "!!str",
    "%dir",
    "---",
    "...",
    "|",
    ">",
    "'single'",
    "q\"uote",
    "back\\slash",
    " lead",
    "trail ",
    "multi\nline",
    "multi\nline\n",
    "keep\n\n",
    "\n",
    " indented\nblock",
    "---\n...\n",
    "1.10\n",
    "cr\r\nlf",
    "tab\there",
    "caf\u{e9}",
    "\u{85}nel",
    "\u{2028}sep",
    "\u{feff}bom",
    "\u{1f600}",
    "\u{0}\u{1}\u{7f}",
];

/// Characters whose position in a string changes how it can be written.
const ALPHABET: &[char] = &[
    'a', '0', '1', '.', '+', '-', '_', 'e', 'x', ' ', '\t', '\n', '\r', ':', '#', '?', ',', '[',
    ']', '{', '}', '&', '*', '!', '|', '>', '\'', '"', '%', '@', '`', '~', '=', '<', '\\', '\u{0}',
    '\u{85}', '\u{a0}', '\u{2028}', '\u{feff}',
];

fn option_sets() -> [EmitOptions; 3] {
    [
        EmitOptions::new(),
        EmitOptions::new().with_indent(8),
        EmitOptions::new().with_block_scalars(false),
    ]
}

/// R359 under the default options, and the same under other layouts.
#[track_caller]
fn law<T>(value: &T)
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let text = to_string(value).expect("serializes");
    let back: T = from_str(&text).unwrap_or_else(|error| panic!("{error} reading {text:?}"));
    assert_eq!(&back, value, "{text:?}");
    for options in option_sets() {
        let text = to_string_with(value, &options).expect("serializes");
        let back: T = from_str(&text).unwrap_or_else(|error| panic!("{error} reading {text:?}"));
        assert_eq!(&back, value, "{text:?}");
    }
}

fn string(text: &str) -> Value {
    Value::from(text)
}

fn int(n: i64) -> Value {
    Value::from(n)
}

fn tagged_node(tag: &str, value: Value) -> Tagged {
    Tagged::new(Tag::new(tag), value)
}

fn tagged(tag: &str, value: Value) -> Value {
    Value::Tagged(Box::new(tagged_node(tag, value)))
}

fn mapping(entries: impl IntoIterator<Item = (Value, Value)>) -> Value {
    let mut out = Mapping::new();
    for (key, value) in entries {
        assert!(out.insert(key, value).is_none());
    }
    Value::Mapping(out)
}

/// `Value`s in the emit domain.
fn values() -> Vec<Value> {
    let nan = Value::Number(Number::from_f64(f64::NAN));
    vec![
        Value::Null,
        Value::Bool(true),
        int(i64::MIN),
        Value::Number(Number::from_u64(u64::MAX)),
        Value::Number(Number::from_f64(1.0)),
        Value::Number(Number::from_f64(-0.0)),
        Value::Number(Number::from_f64(f64::NEG_INFINITY)),
        nan.clone(),
        string("1.10"),
        string("multi\nline\n"),
        Value::Sequence(Vec::new()),
        Value::Mapping(Mapping::new()),
        Value::Sequence(vec![
            Value::Null,
            string("~"),
            Value::Sequence(vec![int(1)]),
        ]),
        mapping([
            (Value::Null, int(1)),
            (string("null"), int(2)),
            (Value::Bool(true), string("true")),
            (int(1), string("1")),
            (string("1"), int(1)),
            (nan, Value::Null),
            (Value::Sequence(vec![int(1)]), mapping([])),
            (mapping([(string("k"), int(2))]), Value::Sequence(vec![])),
            (tagged("!k", string("v")), tagged("!v", string(""))),
            (string("<<"), mapping([(string("a"), int(1))])),
            (string(&"k".repeat(1_100)), int(3)),
        ]),
        tagged("!x", string("5")),
        tagged("!x", string("")),
        tagged("!x", string("a\nb")),
        tagged("!reference", Value::Sequence(vec![string(".base"), int(1)])),
        tagged("!set", mapping([(string("a"), Value::Null)])),
        tagged("!empty", Value::Sequence(Vec::new())),
        tagged("tag:yaml.org,2002:binary", string("AAAA")),
        tagged("tag:example.com,2000:a", mapping([])),
        tagged("!a b!c", string("true")),
        Value::Sequence(vec![tagged("!t", mapping([(string("a"), int(1))]))]),
    ]
}

/// The `Tagged` values of [`values`].
fn tagged_values() -> Vec<Tagged> {
    values()
        .into_iter()
        .filter_map(|value| match value {
            Value::Tagged(tagged) => Some(*tagged),
            _ => None,
        })
        .collect()
}

// R358.

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Job {
    image: String,
    script: Vec<String>,
    retries: u8,
}

fn job() -> Job {
    Job {
        image: "rust:1.99".to_owned(),
        script: vec!["echo one\necho two".to_owned(), "1.10".to_owned()],
        retries: 2,
    }
}

#[test]
fn to_string_writes_one_document_with_the_default_options() {
    let text = to_string(&job()).expect("serializes");
    assert_eq!(
        text,
        "image: rust:1.99\nscript:\n  - |-\n    echo one\n    echo two\n  - '1.10'\nretries: 2\n"
    );
    assert_eq!(to_string_with(&job(), &EmitOptions::new()), Ok(text));
}

#[test]
fn to_string_with_is_to_value_then_emit() {
    for options in option_sets() {
        let value = to_value_with(&job(), options.limits()).expect("value");
        let expected = emit(&value, &options).expect("emits");
        assert_eq!(to_string_with(&job(), &options), Ok(expected));
    }
    for value in values() {
        for options in option_sets() {
            let expected = emit(&value, &options).expect("emits");
            assert_eq!(to_string_with(&value, &options), Ok(expected));
        }
    }
}

#[test]
fn unsized_values_serialize() {
    assert_eq!(to_string("1.10"), Ok("'1.10'\n".to_owned()));
    let slice: &[u8] = &[1, 2];
    assert_eq!(to_string(slice), Ok("- 1\n- 2\n".to_owned()));
}

struct Failing;

impl Serialize for Failing {
    fn serialize<S: Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
        Err(<S::Error as serde::ser::Error>::custom(SECRET))
    }
}

struct DuplicateKeys;

impl Serialize for DuplicateKeys {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry(SECRET, &1)?;
        map.serialize_entry(SECRET, &2)?;
        map.end()
    }
}

#[track_caller]
fn kind_under<T: Serialize + ?Sized>(value: &T, limits: Limits) -> SerKind {
    let options = EmitOptions::new().with_limits(limits);
    let error = to_string_with(value, &options).expect_err("fails");
    assert_clean(&error);
    error.kind()
}

#[track_caller]
fn assert_clean(error: &SerError) {
    let shown = format!("{error} {error:?} {error:#?} {:?}", error.kind());
    assert!(!shown.contains("SECRET"), "an error shows data");
    let source = std::error::Error::source(error).map(|source| format!("{source} {source:?}"));
    assert!(!source.unwrap_or_default().contains("SECRET"));
}

#[test]
fn errors_of_the_first_step_are_returned_unchanged() {
    let limits = Limits::new();
    assert_eq!(kind_under(&Failing, limits), SerKind::Custom);
    assert_eq!(kind_under(&DuplicateKeys, limits), SerKind::DuplicateKey);
    assert_eq!(
        kind_under(&1_i128, limits),
        SerKind::Unsupported { what: "i128" }
    );
    let nested = vec![vec![SECRET]];
    assert_eq!(
        kind_under(&nested, limits.with_max_depth(1)),
        SerKind::Limit(LimitKind::Depth)
    );
    assert_eq!(
        kind_under(&nested, limits.with_max_nodes(2)),
        SerKind::Limit(LimitKind::Nodes)
    );
    assert_eq!(
        kind_under(&nested, limits.with_max_scalar_bytes(4)),
        SerKind::Limit(LimitKind::ScalarBytes)
    );
}

#[test]
fn emit_failures_are_the_emit_kind_and_value_free() {
    let limits = Limits::new();
    let secret = || string(SECRET);
    let tag = format!("!{SECRET}");
    let colliding = mapping([
        (Value::Number(Number::from_f64(f64::NAN)), secret()),
        (Value::Number(Number::from_f64(-f64::NAN)), secret()),
    ]);
    let cases = [
        (
            mapping([(secret(), tagged(&tag, int(1)))]),
            limits,
            EmitError::TaggedScalar,
        ),
        (
            tagged(&tag, tagged(&tag, secret())),
            limits,
            EmitError::NestedTag,
        ),
        (
            tagged(&format!("{SECRET} x"), secret()),
            limits,
            EmitError::UnsupportedTag,
        ),
        (colliding, limits, EmitError::DuplicateKey),
        (
            secret(),
            limits.with_max_bytes(4),
            EmitError::Limit(LimitKind::Bytes),
        ),
        (
            secret(),
            limits.with_max_documents(0),
            EmitError::Limit(LimitKind::Documents),
        ),
        // The resolved tag fits the first step; its encoded form is longer.
        (
            tagged("!   ", mapping([])),
            limits.with_max_scalar_bytes(4),
            EmitError::Limit(LimitKind::ScalarBytes),
        ),
    ];
    for (value, limits, expected) in cases {
        assert_eq!(kind_under(&value, limits), SerKind::Emit(expected));
        let options = EmitOptions::new().with_limits(limits);
        let error = to_string_with(&value, &options).expect_err("fails");
        assert_eq!(error.to_string(), format!("emit failed: {expected}"));
    }
}

fn nested(levels: usize) -> Value {
    let mut value = Value::Null;
    for _ in 0..levels {
        value = Value::Sequence(vec![value]);
    }
    value
}

#[test]
fn the_serde_depth_ceiling_applies() {
    let limits = Limits::new().with_max_depth(1_000);
    let options = EmitOptions::new().with_limits(limits);
    // Serializing recurses to the ceiling: give it a known stack.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            assert!(to_string_with(&nested(256), &options).is_ok());
            let over = nested(257);
            // `emit` applies the same cap, so both steps agree.
            assert_eq!(
                emit(&over, &options),
                Err(EmitError::Limit(LimitKind::Depth))
            );
            assert_eq!(kind_under(&over, limits), SerKind::Limit(LimitKind::Depth));
        })
        .expect("spawns")
        .join()
        .expect("passes");
}

#[test]
fn tagged_nodes_cost_more_in_the_first_step() {
    let ints = || Value::Sequence(vec![int(1), int(2)]);
    let entry = || mapping([(string("k"), int(1))]);
    // A value, the nodes `emit` counts for it and the tagged nodes in it.
    let cases = [
        (tagged("!x", string("v")), 1, 1),
        (tagged("!x", Value::Sequence(Vec::new())), 1, 1),
        (tagged("!x", mapping([])), 1, 1),
        (tagged("!x", ints()), 3, 1),
        (tagged("!x", entry()), 3, 1),
        (
            Value::Sequence(vec![tagged("!x", ints()), tagged("!y", entry())]),
            7,
            2,
        ),
    ];
    for (n, (value, nodes, tags)) in cases.into_iter().enumerate() {
        let limits = |max| Limits::new().with_max_nodes(max);
        let options = |max| EmitOptions::new().with_limits(limits(max));
        assert!(emit(&value, &options(nodes)).is_ok(), "case {n}");
        assert_eq!(
            emit(&value, &options(nodes - 1)),
            Err(EmitError::Limit(LimitKind::Nodes)),
            "case {n}"
        );
        // Two more for every tagged node: every smaller budget fails.
        let first_step = nodes + 2 * tags;
        for max in nodes..first_step {
            assert_eq!(
                kind_under(&value, limits(max)),
                SerKind::Limit(LimitKind::Nodes),
                "case {n}, max_nodes {max}"
            );
        }
        assert!(
            to_string_with(&value, &options(first_step)).is_ok(),
            "case {n}"
        );
    }
}

#[test]
fn the_first_step_checks_the_resolved_tag_against_the_scalar_limit() {
    let tag = "tag:yaml.org,2002:binary";
    let written = "!!binary";
    assert_eq!((written.len(), tag.len()), (8, 24));
    let value = tagged(tag, string("AAAA"));
    let limits = |max| Limits::new().with_max_scalar_bytes(max);
    let options = |max| EmitOptions::new().with_limits(limits(max));
    let text = format!("{written} AAAA\n");
    // `emit` bounds the written tag only.
    for max in written.len()..tag.len() {
        assert_eq!(emit(&value, &options(max)).as_ref(), Ok(&text), "max {max}");
        assert_eq!(
            kind_under(&value, limits(max)),
            SerKind::Limit(LimitKind::ScalarBytes),
            "max {max}"
        );
    }
    assert_eq!(
        emit(&value, &options(written.len() - 1)),
        Err(EmitError::Limit(LimitKind::ScalarBytes))
    );
    assert_eq!(to_string_with(&value, &options(tag.len())), Ok(text));
}

#[test]
fn text_reads_back_under_tight_limits() {
    let value = job();
    let text = to_string(&value).expect("serializes");
    let limits = Limits::new()
        .with_max_bytes(text.len())
        .with_max_depth(2)
        .with_max_documents(1);
    let options = EmitOptions::new().with_limits(limits);
    assert_eq!(to_string_with(&value, &options), Ok(text.clone()));
    let read = pawells_core::yaml::Options::new().with_limits(limits);
    assert_eq!(from_str_with::<Job>(&text, &read).ok(), Some(value));
}

#[test]
fn nested_tagged_collections_read_back_at_the_default_depth() {
    let mut value = string("leaf");
    for _ in 0..64 {
        value = tagged("!t", Value::Sequence(vec![value]));
    }
    law(&value);
}

// R359: strings.

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Text {
    v: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Flat {
    id: u8,
    #[serde(flatten)]
    text: Text,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct FlatMap {
    id: u8,
    #[serde(flatten)]
    rest: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum UntaggedText {
    Bare(String),
    Field { v: String },
    List(Vec<String>),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
enum InternalText {
    A { v: String },
    B(Text),
    M(BTreeMap<String, String>),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", content = "c")]
enum AdjacentText {
    A(String),
    B { v: String },
    C(String, String),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum ExternalText {
    A(String),
    B { v: String },
    C(String, String),
}

/// `s` as a string in every position, directly and through serde's buffering.
#[track_caller]
fn string_law(s: &str) {
    let own = || s.to_owned();
    let text = || Text { v: own() };
    law(&own());
    law(&Some(own()));
    law(&text());
    law(&Flat {
        id: 1,
        text: text(),
    });
    law(&FlatMap {
        id: 1,
        rest: BTreeMap::from([(own(), own())]),
    });
    law(&BTreeMap::from([(own(), vec![own(), own()])]));
    law(&UntaggedText::Bare(own()));
    law(&UntaggedText::Field { v: own() });
    law(&UntaggedText::List(vec![own()]));
    law(&InternalText::A { v: own() });
    law(&InternalText::B(text()));
    law(&InternalText::M(BTreeMap::from([(own(), own())])));
    law(&AdjacentText::A(own()));
    law(&AdjacentText::B { v: own() });
    law(&AdjacentText::C(own(), own()));
    law(&ExternalText::A(own()));
    law(&ExternalText::B { v: own() });
    law(&ExternalText::C(own(), own()));
}

#[test]
fn a_string_that_looks_like_a_float_stays_a_string() {
    let value = Flat {
        id: 1,
        text: Text {
            v: "1.10".to_owned(),
        },
    };
    assert_eq!(to_string(&value), Ok("id: 1\nv: '1.10'\n".to_owned()));
    assert_eq!(
        to_string(&UntaggedText::Bare("1.10".to_owned())),
        Ok("'1.10'\n".to_owned())
    );
    string_law("1.10");
}

#[test]
fn tricky_strings_round_trip_everywhere() {
    for s in TRICKY {
        string_law(s);
    }
    string_law(&"long ".repeat(300));
}

#[test]
fn every_pair_of_hostile_characters_round_trips() {
    for first in ALPHABET {
        for second in ALPHABET {
            let s = format!("{first}{second}");
            let value = (
                Flat {
                    id: 1,
                    text: Text { v: s.clone() },
                },
                UntaggedText::List(vec![s.clone(), format!("{first}a{second}")]),
                BTreeMap::from([(s.clone(), s)]),
            );
            law(&value);
        }
    }
}

#[test]
fn chars_round_trip() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(untagged)]
    enum Letter {
        One { c: char },
    }
    for &c in ALPHABET {
        law(&c);
        law(&Letter::One { c });
        law(&BTreeMap::from([(c, c)]));
    }
}

// R359: enum representations.

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone, Copy, Serialize, Deserialize)]
enum Color {
    Red,
    #[serde(rename = "null")]
    NullName,
    #[serde(rename = "1.10")]
    FloatName,
    #[serde(rename = "<<")]
    MergeName,
}

const COLORS: [Color; 4] = [
    Color::Red,
    Color::NullName,
    Color::FloatName,
    Color::MergeName,
];

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Pointy {
    x: i64,
    y: f64,
    on: Option<bool>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Unit;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Wrapped(String);

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Pair(i32, String);

#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum External {
    Nothing,
    Flag(bool),
    Count(u64),
    Ratio(f64),
    Name(String),
    Empty(()),
    Marker(Unit),
    Maybe(Option<i8>),
    Point(Pointy),
    List(Vec<External>),
    Tuple(u8, String, bool),
    Struct { a: Option<String>, b: Color },
    Deeper(Box<External>),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
enum Internal {
    Nothing,
    Point(Pointy),
    Struct {
        flag: bool,
        count: u64,
        ratio: f64,
        colors: Vec<Color>,
        nothing: (),
    },
    Nested {
        inner: Box<Internal>,
        external: External,
    },
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data")]
enum Adjacent {
    Nothing,
    Flag(bool),
    Maybe(Option<String>),
    Empty(()),
    Point(Pointy),
    Tuple(u8, String),
    Struct { a: External },
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Untagged {
    Nothing,
    Flag(bool),
    Count(u64),
    Negative(i64),
    Ratio(f64),
    Name(String),
    Tuple(u8, String),
    List(Vec<Untagged>),
    Point { x: i64, label: String },
    Map(BTreeMap<String, Untagged>),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Everything {
    unit: Unit,
    wrapped: Wrapped,
    pair: Pair,
    external: Vec<External>,
    internal: Vec<Internal>,
    adjacent: Vec<Adjacent>,
    untagged: Vec<Untagged>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct FlatEnums {
    id: u8,
    #[serde(flatten)]
    internal: Internal,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct FlatExternal {
    id: u8,
    #[serde(flatten)]
    external: External,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct FlatAdjacent {
    id: u8,
    #[serde(flatten)]
    adjacent: Adjacent,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct FlatUntagged {
    id: u8,
    #[serde(flatten)]
    rest: BTreeMap<String, Untagged>,
}

fn point() -> Pointy {
    Pointy {
        x: -3,
        y: 1.0,
        on: None,
    }
}

fn externals() -> Vec<External> {
    let mut out = vec![
        External::Nothing,
        External::Flag(false),
        External::Count(u64::MAX),
        External::Ratio(-0.5),
        External::Name("Nothing".to_owned()),
        External::Name("1.10".to_owned()),
        External::Empty(()),
        External::Marker(Unit),
        External::Maybe(None),
        External::Maybe(Some(-8)),
        External::Point(point()),
        External::List(Vec::new()),
        External::List(vec![External::Nothing, External::Flag(true)]),
        External::Tuple(1, "true".to_owned(), true),
        External::Struct {
            a: None,
            b: Color::NullName,
        },
        External::Deeper(Box::new(External::Deeper(Box::new(External::Nothing)))),
    ];
    out.extend(COLORS.map(|b| External::Struct {
        a: Some("~".to_owned()),
        b,
    }));
    out
}

fn internals() -> Vec<Internal> {
    let structure = || Internal::Struct {
        flag: true,
        count: u64::MAX,
        ratio: 2.0,
        colors: COLORS.to_vec(),
        nothing: (),
    };
    let mut out = vec![Internal::Nothing, Internal::Point(point()), structure()];
    out.extend(externals().into_iter().map(|external| Internal::Nested {
        inner: Box::new(structure()),
        external,
    }));
    out
}

fn adjacents() -> Vec<Adjacent> {
    let mut out = vec![
        Adjacent::Nothing,
        Adjacent::Flag(true),
        Adjacent::Maybe(None),
        Adjacent::Maybe(Some("null".to_owned())),
        Adjacent::Empty(()),
        Adjacent::Point(point()),
        Adjacent::Tuple(7, "7".to_owned()),
    ];
    out.extend(externals().into_iter().map(|a| Adjacent::Struct { a }));
    out
}

fn untaggeds() -> Vec<Untagged> {
    let name = |s: &str| Untagged::Name(s.to_owned());
    vec![
        Untagged::Nothing,
        Untagged::Flag(true),
        Untagged::Count(0),
        Untagged::Count(u64::MAX),
        Untagged::Negative(i64::MIN),
        Untagged::Ratio(1.0),
        Untagged::Ratio(f64::INFINITY),
        name("1.10"),
        name("true"),
        name("5"),
        name("~"),
        name("a\nb\n"),
        Untagged::Tuple(1, "2".to_owned()),
        Untagged::List(vec![name("null"), Untagged::Nothing]),
        Untagged::Point {
            x: 1,
            label: "1.10".to_owned(),
        },
        Untagged::Map(BTreeMap::from([("1.10".to_owned(), name("1.10"))])),
    ]
}

#[test]
fn externally_tagged_enums_round_trip() {
    for value in externals() {
        law(&value);
        law(&Some(value));
    }
    law(&externals());
}

#[test]
fn internally_tagged_enums_round_trip() {
    for value in internals() {
        law(&value);
        law(&FlatEnums {
            id: 1,
            internal: value,
        });
    }
    law(&internals());
}

#[test]
fn adjacently_tagged_enums_round_trip() {
    for value in adjacents() {
        law(&value);
    }
    law(&adjacents());
    for adjacent in adjacents() {
        law(&FlatAdjacent { id: 1, adjacent });
    }
}

#[test]
fn untagged_enums_round_trip() {
    for value in untaggeds() {
        law(&value);
    }
    law(&untaggeds());
    law(&FlatUntagged {
        id: 1,
        rest: untaggeds()
            .into_iter()
            .enumerate()
            .map(|(index, value)| (index.to_string(), value))
            .collect(),
    });
}

#[test]
fn flattened_externally_tagged_enums_round_trip() {
    for external in externals() {
        law(&FlatExternal { id: 1, external });
    }
}

#[test]
fn enums_in_one_document_and_as_keys_round_trip() {
    law(&Everything {
        unit: Unit,
        wrapped: Wrapped("1.10".to_owned()),
        pair: Pair(-1, "-1".to_owned()),
        external: externals(),
        internal: internals(),
        adjacent: adjacents(),
        untagged: untaggeds(),
    });
    law(&COLORS
        .map(|color| (color, color))
        .into_iter()
        .collect::<BTreeMap<_, _>>());
}

// R359: numbers, options and keys.

#[derive(Debug, Serialize, Deserialize)]
#[serde(untagged)]
enum Bits {
    One { f: f64, g: f32 },
}

#[test]
fn floats_keep_their_bits() {
    let doubles = [
        0.0,
        -0.0,
        1.0,
        1.10,
        1.0e15,
        1.0e16,
        1.5e-6,
        0.000_01,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for f in doubles {
        let text = to_string(&f).expect("serializes");
        let back: f64 = from_str(&text).expect("reads");
        assert_eq!(back.to_bits(), f.to_bits(), "{text:?}");
    }
    let singles = [
        0.1_f32,
        -0.0,
        f32::MAX,
        f32::MIN_POSITIVE,
        f32::from_bits(1),
        f32::NEG_INFINITY,
    ];
    for g in singles {
        for f in doubles {
            let text = to_string(&Bits::One { f, g }).expect("serializes");
            let Bits::One { f: f2, g: g2 } = from_str(&text).expect("reads");
            assert_eq!(f2.to_bits(), f.to_bits(), "{text:?}");
            assert_eq!(g2.to_bits(), g.to_bits(), "{text:?}");
        }
    }
}

#[test]
fn integers_options_and_collections_round_trip() {
    law(&(i8::MIN, i16::MIN, i32::MIN, i64::MIN, i64::MAX));
    law(&(u8::MAX, u16::MAX, u32::MAX, u64::MAX, 0_u64));
    law(&vec![Some(1_u8), None]);
    law(&None::<Pointy>);
    law(&Some(point()));
    law(&());
    law(&Vec::<u8>::new());
    law(&BTreeMap::<String, u8>::new());
    law(&Result::<u8, String>::Err("Ok".to_owned()));
    law(&BTreeMap::from([(-1_i64, true), (1, false)]));
    law(&BTreeMap::from([(false, 1_u8), (true, 2)]));
    law(&BTreeMap::from([
        (None, 1_u8),
        (Some("null".to_owned()), 2),
    ]));
    law(&BTreeMap::from([
        (vec!["a".to_owned()], 1_u8),
        (Vec::new(), 2),
    ]));
    law(&BTreeMap::from([(("k".repeat(1_100), 1_u8), 2_u8)]));
}

// R359: `Value` and `Tagged` fields.

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Holder {
    any: Value,
    list: Vec<Value>,
    maybe: Option<Value>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct TaggedHolder {
    node: Tagged,
    maybe: Option<Tagged>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct FlatValues {
    id: u8,
    #[serde(flatten)]
    rest: BTreeMap<String, Value>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct FlatHolder {
    id: u8,
    #[serde(flatten)]
    holder: Holder,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct FlatTaggedHolder {
    id: u8,
    #[serde(flatten)]
    holder: TaggedHolder,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum UntaggedHolder {
    Tagged(TaggedHolder),
    Value(Holder),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t")]
enum InternalHolder {
    Tagged(TaggedHolder),
    Value(Holder),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", content = "c")]
enum AdjacentHolder {
    Tagged(Tagged),
    Value(Value),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum ExternalHolder {
    Tagged(Tagged),
    Value(Value),
}

#[test]
fn value_fields_round_trip() {
    for value in values() {
        law(&value);
        // `Some(Value::Null)` is a documented loss.
        let maybe = (value != Value::Null).then(|| value.clone());
        let holder = || Holder {
            any: value.clone(),
            list: vec![value.clone(), value.clone()],
            maybe: maybe.clone(),
        };
        law(&holder());
        law(&FlatHolder {
            id: 1,
            holder: holder(),
        });
        law(&FlatValues {
            id: 1,
            rest: BTreeMap::from([("v".to_owned(), value.clone())]),
        });
        law(&UntaggedHolder::Value(holder()));
        law(&InternalHolder::Value(holder()));
        law(&AdjacentHolder::Value(value.clone()));
        law(&ExternalHolder::Value(value.clone()));
    }
}

#[test]
fn tagged_fields_round_trip() {
    let nodes = tagged_values();
    assert!(nodes.len() > 5);
    for node in nodes {
        law(&node);
        let holder = || TaggedHolder {
            node: node.clone(),
            maybe: Some(node.clone()),
        };
        law(&holder());
        law(&FlatTaggedHolder {
            id: 1,
            holder: holder(),
        });
        law(&UntaggedHolder::Tagged(holder()));
        law(&InternalHolder::Tagged(holder()));
        law(&AdjacentHolder::Tagged(node.clone()));
        law(&ExternalHolder::Tagged(node.clone()));
    }
}

#[test]
fn tagged_scalars_are_errors_not_losses() {
    for inner in [Value::Null, Value::Bool(true), int(1)] {
        let holder = TaggedHolder {
            node: tagged_node("!x", inner),
            maybe: None,
        };
        let error = to_string(&holder).expect_err("outside the domain");
        assert_eq!(error.kind(), SerKind::Emit(EmitError::TaggedScalar));
    }
}

// R359: the documented exceptions.

#[test]
fn some_of_a_null_reads_back_as_none() {
    #[track_caller]
    fn lost<T>(value: Option<T>)
    where
        T: Serialize + DeserializeOwned + Debug,
    {
        let text = to_string(&value).expect("serializes");
        assert_eq!(text, "null\n");
        assert!(from_str::<Option<T>>(&text).expect("reads").is_none());
    }
    lost(Some(()));
    lost(Some(Unit));
    lost(Some(Value::Null));
    lost(Some(None::<u8>));

    #[derive(Debug, Serialize, Deserialize)]
    struct Newtype(());
    lost(Some(Newtype(())));
}

#[test]
fn nan_reads_back_as_a_nan() {
    let double: f64 = from_str(&to_string(&-f64::NAN).expect("serializes")).expect("reads");
    assert!(double.is_nan());
    let single: f32 = from_str(&to_string(&f32::NAN).expect("serializes")).expect("reads");
    assert!(single.is_nan());
}

#[track_caller]
fn assert_reserved<T: Serialize + ?Sized>(value: &T) {
    let written = to_value_with(value, &Limits::new()).expect_err("reserved");
    assert_eq!(written.kind(), SerKind::ReservedKey);
    assert_clean(&written);
    assert_eq!(kind_under(value, Limits::new()), SerKind::ReservedKey);
}

#[derive(Serialize)]
struct RenamedField {
    #[serde(rename = "$pawells-yaml::tagged")]
    field: u8,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum RenamedUnit {
    #[serde(rename = "$pawells-yaml::tagged")]
    Unit,
}

#[derive(Serialize)]
enum RenamedNewtype {
    #[serde(rename = "$pawells-yaml::tagged")]
    Newtype(u8),
}

#[derive(Serialize)]
enum RenamedTuple {
    #[serde(rename = "$pawells-yaml::tagged")]
    Tuple(u8, u8),
}

#[derive(Serialize)]
enum RenamedStruct {
    #[serde(rename = "$pawells-yaml::tagged")]
    Struct { a: u8 },
}

#[test]
fn the_reserved_key_is_not_written() {
    let key = "$pawells-yaml::tagged";
    let data = BTreeMap::from([(key.to_owned(), 1_u8)]);
    assert_reserved(&data);
    assert_reserved(&vec![data]);
    assert_reserved(&RenamedField { field: 1 });
    assert_reserved(&RenamedNewtype::Newtype(1));
    assert_reserved(&RenamedTuple::Tuple(1, 2));
    assert_reserved(&RenamedStruct::Struct { a: 1 });

    // Only keys are reserved: the text as a value, a unit variant included,
    // round-trips.
    law(&key.to_owned());
    law(&RenamedUnit::Unit);

    // `emit` writes a `Value` that holds the key; the typed read rejects it.
    let tree = mapping([(string(key), int(1))]);
    assert_reserved(&tree);
    let text = emit(&tree, &EmitOptions::new()).expect("legal YAML");
    let error = from_str::<Value>(&text).expect_err("reserved");
    assert_eq!(
        error.kind(),
        Some(pawells_core::yaml::DataKind::ReservedKey)
    );
}

#[derive(Debug, Serialize, Deserialize)]
struct FlattenedTagged {
    id: u8,
    #[serde(flatten)]
    node: Tagged,
}

#[derive(Debug, Serialize, Deserialize)]
struct FlattenedOption {
    id: u8,
    #[serde(flatten)]
    node: Option<Tagged>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FlattenedValue {
    id: u8,
    #[serde(flatten)]
    node: Value,
}

/// `flatten` on the tagged node itself, unlike on a struct that holds one:
/// serde writes the marker's field as an entry of the enclosing mapping, which
/// is the reserved key and not a tagged node.
#[test]
fn a_flattened_tagged_node_is_a_reserved_key_error() {
    for inner in [string("v"), int(2)] {
        assert_reserved(&FlattenedTagged {
            id: 1,
            node: tagged_node("!x", inner.clone()),
        });
        assert_reserved(&FlattenedOption {
            id: 1,
            node: Some(tagged_node("!x", inner.clone())),
        });
        assert_reserved(&FlattenedValue {
            id: 1,
            node: tagged("!x", inner),
        });
    }
    // Nothing is flattened from a `None`.
    let none = FlattenedOption { id: 1, node: None };
    assert_eq!(to_string(&none).as_deref(), Ok("id: 1\n"));
    // A flattened `Value` without a tagged node is ordinary data.
    let plain = FlattenedValue {
        id: 1,
        node: mapping([(string("k"), int(2))]),
    };
    assert_eq!(to_string(&plain).as_deref(), Ok("id: 1\nk: 2\n"));
}

#[derive(Serialize)]
#[serde(tag = "t")]
enum InternalAroundTagged {
    Node(Tagged),
    Tree(Value),
}

/// Serde adds the enum's tag as a second field of the marker struct, which is
/// not the marker's shape (R332).
#[test]
fn an_internally_tagged_newtype_around_a_tagged_node_is_a_marker_error() {
    for value in [
        InternalAroundTagged::Node(tagged_node("!x", string("v"))),
        InternalAroundTagged::Tree(tagged("!x", string("v"))),
    ] {
        assert_eq!(kind_under(&value, Limits::new()), SerKind::Marker);
    }
}
