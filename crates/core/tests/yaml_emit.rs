//! Golden text of the emitter, one file under `tests/data/yaml/emit/` per layout
//! rule of `docs/spec-emit.md` (R344 to R354), and the value-free errors of
//! R357. The files are written by hand from the contract and are compared byte
//! for byte; each must also read back as its values.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "yaml/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::error::Error as _;
use std::fs;
use std::path::PathBuf;

use common::gen_value::tagged;
use pawells_core::yaml::{
    EmitError, EmitOptions, LimitKind, Limits, Mapping, Number, Options, Value, emit, emit_all,
    parse_all,
};

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("emit")
}

fn s(text: &str) -> Value {
    Value::from(text)
}

fn int(value: i64) -> Value {
    Value::from(value)
}

fn float(value: f64) -> Value {
    Value::from(value)
}

fn seq<const N: usize>(items: [Value; N]) -> Value {
    Value::Sequence(items.into_iter().collect())
}

/// A mapping of exactly these entries, in this order.
fn map<const N: usize>(entries: [(Value, Value); N]) -> Value {
    let mapping: Mapping = entries.into_iter().collect();
    assert_eq!(mapping.len(), N, "a key replaces another");
    Value::Mapping(mapping)
}

fn empty_seq() -> Value {
    seq([])
}

fn empty_map() -> Value {
    map([])
}

/// One golden file: the stream of `values` under `options`. A single value
/// is checked through `emit` too.
struct Golden {
    file: &'static str,
    options: EmitOptions,
    values: Vec<Value>,
}

fn golden(file: &'static str, value: Value) -> Golden {
    Golden {
        file,
        options: EmitOptions::new(),
        values: vec![value],
    }
}

fn stream(file: &'static str, values: Vec<Value>) -> Golden {
    Golden {
        file,
        options: EmitOptions::new(),
        values,
    }
}

impl Golden {
    fn with(mut self, options: EmitOptions) -> Self {
        self.options = options;
        self
    }
}

fn spec_example() -> Value {
    map([
        (s("name"), s("demo")),
        (s("ports"), seq([int(80), int(443)])),
        (
            s("steps"),
            seq([
                map([
                    (s("name"), s("build")),
                    (s("script"), s("echo one\necho two")),
                ]),
                seq([int(1), int(2)]),
            ]),
        ),
        (
            seq([s("complex"), s("key")]),
            map([(s("first"), int(1)), (s("second"), empty_map())]),
        ),
        (
            s("ref"),
            tagged("!reference", seq([s(".base"), s("script")])),
        ),
        (
            s("list"),
            seq([tagged("!set", map([(s("a"), Value::Null)]))]),
        ),
    ])
}

fn root_inline() -> Vec<Value> {
    vec![
        Value::Null,
        Value::from(true),
        Value::from(false),
        int(-7),
        s("demo"),
        s(""),
        empty_seq(),
        empty_map(),
        tagged("!t", s("x")),
        tagged("!t", empty_seq()),
        tagged("!t", empty_map()),
        tagged("!t", s("")),
    ]
}

fn after_key() -> Value {
    map([
        (
            s("outer"),
            map([
                (s("inline"), s("x")),
                (s("tagged"), tagged("!t", s("x"))),
                (s("empty-seq"), empty_seq()),
                (s("empty-map"), tagged("!t", empty_map())),
                (s("literal"), s("one\ntwo")),
                (s("tagged-literal"), tagged("!t", s("one\n"))),
                (s("seq"), seq([s("a")])),
                (s("map"), map([(s("k"), s("v"))])),
                (s("tagged-seq"), tagged("!s", seq([s("a")]))),
                (s("tagged-map"), tagged("!m", map([(s("k"), s("v"))]))),
            ]),
        ),
        (s("last"), int(1)),
    ])
}

fn after_dash() -> Value {
    let two = || map([(s("k"), s("v")), (s("l"), s("w"))]);
    seq([
        s("x"),
        tagged("!t", s("x")),
        empty_seq(),
        tagged("!t", empty_map()),
        s("one\ntwo"),
        tagged("!t", s("one\n")),
        two(),
        seq([s("a"), s("b")]),
        tagged("!s", seq([s("a")])),
        tagged("!m", two()),
        seq([seq([map([
            (s("deep"), int(1)),
            (s("next"), seq([int(2)])),
        ])])]),
        tagged("!s", seq([tagged("!s", seq([s("a")]))])),
    ])
}

/// Explicit entries of a mapping under a key, so that its column is not 0:
/// every row of "After `- `, `? ` or `: `" on both indicators.
fn explicit_keys() -> Value {
    map([
        (
            s("top"),
            map([
                (empty_seq(), s("inline")),
                (tagged("!t", empty_map()), s("one\ntwo")),
                (seq([s("a"), s("b")]), seq([s("c"), s("d")])),
                (
                    map([(s("k"), s("v")), (s("l"), s("w"))]),
                    map([(s("m"), int(1)), (s("n"), seq([int(2)]))]),
                ),
                (
                    tagged("!s", seq([s("a")])),
                    tagged("!m", map([(s("k"), s("v"))])),
                ),
                (seq([seq([s("nested")])]), empty_seq()),
            ]),
        ),
        (s("last"), int(1)),
    ])
}

fn complex_key_literal() -> Value {
    map([(
        seq([
            s("one\ntwo"),
            map([(s("k"), s("three\n")), (s("four\nfive"), int(5))]),
        ]),
        int(6),
    )])
}

fn literal_chomping() -> Value {
    map([
        (s("strip"), s("a\nb")),
        (s("clip"), s("a\n")),
        (s("keep-two"), s("a\n\n")),
        (s("keep-three"), s("a\n\n\n")),
        (s("leading-empty"), s("\n\na")),
        (s("interior-empty"), s("a\n\n\nb")),
        (s("indented-later"), s("a\n  b\n\tc\td")),
        (s("markers"), s("---\n...\n# not a comment\ntrue")),
        (s("nested"), seq([s("a\n\n"), s("b")])),
        (s("last-kept"), s("a\n\n")),
    ])
}

fn literal_ineligible() -> Value {
    map([
        (s("cr"), s("a\r\nb")),
        (s("trailing-space"), s("a \nb")),
        (s("trailing-tab"), s("a\t\nb")),
        (s("blank-line"), s("a\n \nb")),
        (s("leading-space"), s(" a\nb")),
        (s("leading-tab"), s("\ta\nb")),
        (s("indented-after-empty"), s("\n a")),
        (s("only-breaks"), s("\n\n")),
        (s("control"), s("a\n\u{1}")),
        (s("next-line"), s("a\n\u{85}")),
        (s("no-break"), s("a b")),
        (s("key\nwith break"), int(1)),
    ])
}

fn block_scalars_off() -> Value {
    seq([
        s("a\nb"),
        tagged("!t", s("a\n")),
        map([
            (s("k"), s("a\n\n")),
            (s("l"), s("---\n...")),
            (s("m"), s("no break")),
        ]),
    ])
}

/// The table "Quoting decisions", in its order.
const QUOTING: &[&str] = &[
    "",
    "demo",
    "true",
    "Null",
    "~",
    "12",
    "0x1F",
    ".inf",
    "99999999999999999999",
    "on",
    "Yes",
    "n",
    "yEs",
    "=",
    "==",
    "a=b",
    ".",
    "..",
    "+.",
    "..1",
    ".e+1",
    "0777",
    "1:30",
    "1.2.3",
    "2000-01-01",
    "+1x",
    ".5x",
    ".base",
    "+x",
    "~x",
    "<<",
    " a",
    "a ",
    "-x",
    "- a",
    "?x",
    ":x",
    "#x",
    "@x",
    "%x",
    "'x",
    "it's",
    "a\\b",
    "a[1], {b}",
    "a: b",
    "a:",
    "a #b",
    "a:b",
    "a#b",
    "a :b",
    "...x",
    "---",
    "a\tb",
    "a\r\n",
    "a\u{85}b",
    "\u{FEFF}a",
    "a\u{7F}",
    "a\nb",
    "a\nb\n",
    "a\n\n",
    "a \nb",
    " a\nb",
    "\n",
];

fn quoting() -> Value {
    let entries = QUOTING
        .iter()
        .enumerate()
        .map(|(n, text)| (s(&format!("s{:02}", n + 1)), s(text)));
    Value::Mapping(entries.collect())
}

fn double_quoted() -> Value {
    seq([
        s("\\ \" \t"),
        s("\0\u{7}\u{8}\t"),
        s("\n\u{B}\u{C}\r\u{1B}"),
        s("\u{85}\u{2028}\u{2029}"),
        s("\u{1}\u{1A}\u{1F}\u{7F}\u{80}\u{9F}"),
        s("\u{FEFF}\u{FFFE}\u{FFFF}"),
        s("\t' \u{1F600} \u{E9}"),
        // Single-quoted: no character needs an escape.
        s("\"quoted\" back\\slash ' it"),
        s("\t\u{A0}"),
    ])
}

fn numbers() -> Value {
    seq([
        int(0),
        int(-1),
        int(i64::MIN),
        int(i64::MAX),
        Value::from(9_223_372_036_854_775_808_u64),
        Value::from(u64::MAX),
        float(0.0),
        float(-0.0),
        float(1.0),
        float(-2.5),
        float(100.0),
        float(0.1),
        float(123.456),
        float(0.00001),
        float(-0.000015),
        float(0.000001),
        float(0.0000015),
        float(1.0e15),
        float(1_234_567_890_123_456.0),
        float(1.0e16),
        float(12_345_678_901_234_568.0),
        float(1.0e100),
        float(f64::MAX),
        float(f64::MIN),
        float(f64::MIN_POSITIVE),
        float(f64::from_bits(1)),
        float(f64::INFINITY),
        float(f64::NEG_INFINITY),
        float(f64::NAN),
        // The one normalisation: any other `NaN` is read back as `f64::NAN`.
        float(-f64::NAN),
        map([
            (int(1), s("int")),
            (float(1.0), s("float")),
            (float(f64::NAN), s("nan")),
            (Value::Null, s("nothing")),
            (Value::from(false), s("no")),
        ]),
    ])
}

/// Every row of R353.
fn tags() -> Value {
    let strings = [
        "!reference",
        "!a b",
        "!x!y",
        "!%,[]{}",
        "!\u{E9}\n",
        "!-#;/?:@&=+$_.~*'()",
        "!!str",
        "!<x>",
        "!tag:yaml.org,2002:str",
        "tag:yaml.org,2002:binary",
        "tag:yaml.org,2002:merge",
        "tag:yaml.org,2002:str2",
        "tag:yaml.org,2002:str ",
        "tag:yaml.org,2002:%73tr",
        "tag:yaml.org,2002:!str",
        "tag:yaml.org,2002:",
        "tag:example.com,2000:a",
        "x:%41,[!]",
    ];
    let mut items: Vec<Value> = strings.iter().map(|tag| tagged(*tag, s("x"))).collect();
    items.push(tagged("tag:yaml.org,2002:binary", empty_seq()));
    items.push(tagged("x:y", seq([s("a")])));
    items.push(tagged("!a b", map([(s("a"), s("x"))])));
    Value::Sequence(items)
}

fn documents() -> Vec<Value> {
    vec![
        seq([s("a")]),
        Value::Null,
        map([(s("k"), s("v"))]),
        tagged("!s", seq([s("a")])),
        s("a\n\n"),
        empty_map(),
        map([(empty_seq(), empty_seq())]),
    ]
}

fn goldens() -> Vec<Golden> {
    let indent = |columns| EmitOptions::new().with_indent(columns);
    vec![
        golden("spec-example.yaml", spec_example()),
        stream("root-inline.yaml", root_inline()),
        stream(
            "root-literal-indent2.yaml",
            vec![s("a\nb"), tagged("!t", s("---\n\n...\n"))],
        ),
        stream(
            "root-literal-indent4.yaml",
            vec![s("a\nb"), tagged("!t", s("---\n\n...\n"))],
        )
        .with(indent(4)),
        golden("root-sequence.yaml", seq([s("a"), s("b")])),
        // Mapping order, not key order.
        golden(
            "root-mapping.yaml",
            map([(s("b"), int(1)), (s("a"), int(2))]),
        ),
        golden(
            "root-tagged-sequence.yaml",
            tagged("!set", seq([s("a"), s("b")])),
        ),
        golden(
            "root-tagged-mapping.yaml",
            tagged(
                "!m",
                map([(tagged("!k", s("a")), int(1)), (s("b"), int(2))]),
            ),
        ),
        golden("after-key-indent2.yaml", after_key()),
        golden("after-key-indent8.yaml", after_key()).with(indent(8)),
        golden("after-dash-indent2.yaml", after_dash()),
        golden("after-dash-indent5.yaml", after_dash()).with(indent(5)),
        golden("explicit-keys-indent2.yaml", explicit_keys()),
        golden("explicit-keys-indent4.yaml", explicit_keys()).with(indent(4)),
        golden("complex-key-literal.yaml", complex_key_literal()),
        golden("literal-chomping.yaml", literal_chomping()),
        golden("literal-ineligible.yaml", literal_ineligible()),
        golden("block-scalars-off.yaml", block_scalars_off())
            .with(EmitOptions::new().with_block_scalars(false)),
        golden("quoting.yaml", quoting()),
        golden("double-quoted.yaml", double_quoted()),
        golden("numbers.yaml", numbers()),
        golden("tags.yaml", tags()),
        stream("documents.yaml", documents()),
    ]
}

/// The first line where the texts differ, for a short failure message.
fn first_difference(expected: &str, actual: &str) -> String {
    let mut want = expected.split('\n');
    let mut got = actual.split('\n');
    let mut line = 1;
    loop {
        match (want.next(), got.next()) {
            (None, None) => return "no difference".to_owned(),
            (a, b) if a != b => return format!("line {line}: expected {a:?}, got {b:?}"),
            _ => line += 1,
        }
    }
}

#[test]
fn every_layout_rule_writes_its_stored_text() {
    let mut failures = Vec::new();
    for case in goldens() {
        let expected = fs::read_to_string(golden_dir().join(case.file)).expect(case.file);
        match emit_all(&case.values, &case.options) {
            Ok(text) if text == expected => {}
            Ok(text) => failures.push(format!(
                "{}: {}",
                case.file,
                first_difference(&expected, &text)
            )),
            Err(error) => failures.push(format!("{}: {error}", case.file)),
        }
        if let [value] = case.values.as_slice()
            && emit(value, &case.options).as_deref() != Ok(expected.as_str())
        {
            failures.push(format!("{}: emit differs from the file", case.file));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_stored_text_reads_back_as_its_values() {
    for case in goldens() {
        let text = fs::read_to_string(golden_dir().join(case.file)).expect(case.file);
        let back = parse_all(&text, &Options::new()).expect(case.file);
        // The only value that is not read back as it is: the negative `NaN`.
        let wanted: Vec<Value> = case
            .values
            .iter()
            .map(common::gen_value::normalised)
            .collect();
        assert!(back == wanted, "{}", case.file);
        assert!(
            emit_all(&back, &case.options).as_ref() == Ok(&text),
            "{}: the parsed values give other bytes",
            case.file
        );
    }
}

#[test]
fn every_stored_file_belongs_to_one_case() {
    let stored: BTreeSet<String> = fs::read_dir(golden_dir())
        .expect("the golden directory")
        .map(|entry| {
            let name = entry.expect("an entry").file_name();
            name.to_str().expect("a UTF-8 name").to_owned()
        })
        .collect();
    let cases = goldens();
    let used: BTreeSet<String> = cases.iter().map(|case| case.file.to_owned()).collect();
    assert_eq!(used.len(), cases.len(), "a file is used twice");
    assert_eq!(stored, used);
}

#[test]
fn an_empty_list_is_the_empty_string() {
    assert_eq!(emit_all(&[], &EmitOptions::new()).as_deref(), Ok(""));
}

#[test]
fn the_default_options_are_indent_two_with_block_scalars() {
    let value = after_key();
    let explicit = EmitOptions::new().with_indent(2).with_block_scalars(true);
    assert_eq!(
        emit(&value, &EmitOptions::default()),
        emit(&value, &explicit)
    );
}

/// A key is implicit up to 1024 characters of its one-line form, tag, quotes
/// and escapes included, counted as characters and not as bytes (R352).
#[test]
fn keys_turn_explicit_after_1024_characters() {
    let options = EmitOptions::new();
    let wide = |n: usize| "\u{1F600}".repeat(n);
    type Form = (fn(String) -> Value, fn(&str) -> String, usize);
    let forms: [Form; 4] = [
        (Value::from, |text| text.to_owned(), 0),
        (
            |text| tagged("!t", Value::from(text)),
            |text| format!("!t {text}"),
            3,
        ),
        // One quote inside is written twice.
        (
            |text| Value::from(format!(" '{text}")),
            |text| format!("' ''{text}'"),
            5,
        ),
        // A line break is written as two characters.
        (
            |text| Value::from(format!("\n{text}")),
            |text| format!("\"\\n{text}\""),
            4,
        ),
    ];
    for (n, (key, written, overhead)) in forms.into_iter().enumerate() {
        for (length, explicit) in [(1023, false), (1024, false), (1025, true)] {
            let content = wide(length - overhead);
            let line = written(&content);
            assert_eq!(line.chars().count(), length, "form {n}");
            let value = map([(key(content), seq([int(1)])), (s("next"), int(2))]);
            let expected = if explicit {
                format!("? {line}\n: - 1\nnext: 2\n")
            } else {
                format!("{line}:\n  - 1\nnext: 2\n")
            };
            let text = emit(&value, &options).expect("in the domain");
            assert!(text == expected, "form {n}, length {length}");
            let back = parse_all(&text, &Options::new()).expect("parses");
            assert!(back == [value], "form {n}, length {length}");
        }
    }
}

/// A string key with a line break is double-quoted also in an explicit entry,
/// while the value beside it is a literal block (R350, R352).
#[test]
fn an_explicit_string_key_is_never_a_literal_block() {
    let key = format!("a\n{}", "b".repeat(1100));
    let value = map([(s(&key), s("c\nd"))]);
    let expected = format!("? \"a\\n{}\"\n: |-\n  c\n  d\n", "b".repeat(1100));
    assert_eq!(emit(&value, &EmitOptions::new()), Ok(expected));
}

const SENTINEL: &str = "s3ntinel-never-shown";
const SENTINEL_NUMBER: i64 = 7_316_420_958_311;

/// Values that hold the sentinel as a key, a value and a tag, each with the
/// error it must raise.
fn faulty_values() -> Vec<(Value, EmitOptions, EmitError)> {
    let secret = || s(SENTINEL);
    let local = format!("!{SENTINEL}");
    let around = |bad: Value| map([(secret(), seq([secret(), bad]))]);
    let as_key = |bad: Value| map([(bad, secret())]);
    let options = EmitOptions::new();
    let limited = |limits: Limits| options.with_limits(limits);

    let mut cases = Vec::new();
    for (bad, error) in [
        (
            tagged(format!("x:{SENTINEL} y"), secret()),
            EmitError::UnsupportedTag,
        ),
        (
            tagged(local.clone(), int(SENTINEL_NUMBER)),
            EmitError::TaggedScalar,
        ),
        (
            tagged(local.clone(), tagged(local.clone(), secret())),
            EmitError::NestedTag,
        ),
        (
            map([
                (seq([secret(), float(f64::NAN)]), secret()),
                (seq([secret(), float(-f64::NAN)]), secret()),
            ]),
            EmitError::DuplicateKey,
        ),
    ] {
        cases.push((bad.clone(), options, error));
        cases.push((around(bad.clone()), options, error));
        cases.push((as_key(bad), options, error));
    }

    let value = map([(
        tagged(local.clone(), secret()),
        tagged(local, seq([secret(), int(SENTINEL_NUMBER)])),
    )]);
    for (limits, kind) in [
        (Limits::new().with_max_documents(0), LimitKind::Documents),
        (Limits::new().with_max_nodes(2), LimitKind::Nodes),
        (Limits::new().with_max_depth(1), LimitKind::Depth),
        (
            Limits::new().with_max_scalar_bytes(SENTINEL.len() - 1),
            LimitKind::ScalarBytes,
        ),
        // The strings fit and the tag does not.
        (
            Limits::new().with_max_scalar_bytes(SENTINEL.len()),
            LimitKind::ScalarBytes,
        ),
        (Limits::new().with_max_bytes(30), LimitKind::Bytes),
    ] {
        cases.push((value.clone(), limited(limits), EmitError::Limit(kind)));
    }

    // A string value is what is too long: there is no tag, the key is short,
    // and one more byte is enough.
    let value = map([(s("k"), seq([secret()]))]);
    let fits = Limits::new().with_max_scalar_bytes(SENTINEL.len());
    assert!(emit(&value, &limited(fits)).is_ok());
    let tight = fits.with_max_scalar_bytes(SENTINEL.len() - 1);
    cases.push((
        value,
        limited(tight),
        EmitError::Limit(LimitKind::ScalarBytes),
    ));
    cases
}

#[test]
fn no_error_output_holds_a_key_a_value_or_a_tag() {
    let forbidden = [
        SENTINEL.to_owned(),
        "s3ntinel".to_owned(),
        SENTINEL_NUMBER.to_string(),
        "x:".to_owned(),
    ];
    for (n, (value, options, wanted)) in faulty_values().into_iter().enumerate() {
        let single = emit(&value, &options).expect_err("faulty");
        let stream = emit_all(std::slice::from_ref(&value), &options).expect_err("faulty");
        for error in [single, stream] {
            assert_eq!(error, wanted, "case {n}");
            assert!(error.source().is_none(), "case {n}");
            let shown = [
                error.to_string(),
                format!("{error:?}"),
                format!("{error:#?}"),
            ];
            for text in &shown {
                for part in &forbidden {
                    assert!(!text.contains(part), "case {n} shows {part:?}");
                }
            }
        }
    }
}

#[test]
fn each_error_has_its_fixed_message() {
    let options = EmitOptions::new();
    let table = [
        (
            tagged("tag:yaml.org,2002:str", s("a")),
            options,
            "unsupported tag",
        ),
        (
            tagged("!x", Value::Null),
            options,
            "tagged null, bool or number",
        ),
        (tagged("!a", tagged("!b", s("a"))), options, "nested tag"),
        (
            map([
                (Value::from(Number::from_f64(f64::NAN)), Value::Null),
                (Value::from(Number::from_f64(-f64::NAN)), Value::Null),
            ]),
            options,
            "duplicate mapping key",
        ),
        (
            empty_seq(),
            options.with_limits(Limits::new().with_max_depth(0)),
            "limit exceeded: nesting too deep",
        ),
        (
            s("abcdefgh"),
            options.with_limits(Limits::new().with_max_bytes(4)),
            "limit exceeded: text too large",
        ),
    ];
    for (value, options, message) in table {
        let error = emit(&value, &options).expect_err(message);
        assert_eq!(error.to_string(), message);
    }
}

/// `depth` collections, the innermost an empty sequence.
fn nested(depth: usize) -> Value {
    (1..depth).fold(empty_seq(), |inner, _| seq([inner]))
}

#[test]
fn a_raised_max_depth_is_capped_so_the_text_composes() {
    let limits = Limits::new().with_max_depth(300);
    let options = EmitOptions::new().with_limits(limits);
    let cap = Limits::MAX_COMPOSE_DEPTH;
    // At the cap the text is written and composes under the same limits.
    let text = emit(&nested(cap), &options).expect("depth at the cap");
    let read = parse_all(&text, &Options::new().with_limits(limits)).expect("composes");
    assert_eq!(read, vec![nested(cap)]);
    // One level more is a depth error, as composing would report it.
    assert_eq!(
        emit(&nested(cap + 1), &options),
        Err(EmitError::Limit(LimitKind::Depth))
    );
    assert!(
        parse_all(
            &format!("{}[]\n", "- ".repeat(cap)),
            &Options::new().with_limits(limits)
        )
        .is_err()
    );
}
