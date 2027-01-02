//! Typed-layer error tests: kind, location and path vectors, `YamlError`
//! passthrough, value-origin errors and the value-free sentinel. Failures
//! report case names, never content. Contract: `docs/spec-serde.md` R320 to R326.

// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![cfg(feature = "yaml-serde")]
// Test target types only exist to be deserialized; their fields are never read.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt::{Debug, Display};
use std::fs;
use std::path::PathBuf;

use pawells_core::yaml::{
    Category, DataKind, DeError, DocumentDeserializers, Limits, Options, Path, Segment, SerError,
    SerKind, Stream, Value, from_str, from_str_all, from_str_with, from_value, from_value_with,
    parse, to_value, to_value_with,
};
use serde::de::Error as _;
use serde::ser::{Error as _, SerializeMap, SerializeSeq, SerializeStruct};
use serde::{Deserialize, Serialize};

const SECRET: &str = "S3CR3T-sentinel-7c1d";

// ---- target types -------------------------------------------------------

#[derive(Debug, Deserialize)]
struct Pair {
    a: u32,
    b: String,
}

#[derive(Debug, Deserialize)]
struct Item {
    n: u8,
}

#[derive(Debug, Deserialize)]
struct Outer {
    items: Vec<Item>,
    m: BTreeMap<String, Item>,
}

#[derive(Debug, Deserialize)]
struct Nested {
    rows: Vec<Vec<u8>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Deny {
    a: u32,
}

#[derive(Debug, Deserialize)]
struct DenyOuter {
    inner: Deny,
}

#[derive(Debug, Deserialize)]
enum E {
    Unit,
    New(u32),
    Tup(u8, u8),
    St { x: u8 },
}

#[derive(Debug, Deserialize)]
struct W {
    n: u32,
}

#[derive(Debug, Deserialize)]
struct WList {
    list: Vec<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "u8")]
struct Weird(u8);

impl TryFrom<u8> for Weird {
    type Error = String;

    fn try_from(n: u8) -> Result<Self, String> {
        Err(format!("rejected {n}"))
    }
}

fn run(target: &str, text: &str) -> Result<(), DeError> {
    match target {
        "pair" => from_str::<Pair>(text).map(drop),
        "outer" => from_str::<Outer>(text).map(drop),
        "nested" => from_str::<Nested>(text).map(drop),
        "deny" => from_str::<Deny>(text).map(drop),
        "denyouter" => from_str::<DenyOuter>(text).map(drop),
        "enum" => from_str::<E>(text).map(drop),
        "w" => from_str::<W>(text).map(drop),
        "wlist" => from_str::<WList>(text).map(drop),
        "weird" => from_str::<Weird>(text).map(drop),
        "tuple" => from_str::<(u32, String)>(text).map(drop),
        "optpair" => from_str::<Option<Pair>>(text).map(drop),
        "vec" => from_str::<Vec<u32>>(text).map(drop),
        "map" => from_str::<BTreeMap<String, u32>>(text).map(drop),
        "mapint" => from_str::<BTreeMap<u32, u32>>(text).map(drop),
        "vmap" => from_str::<BTreeMap<Value, u32>>(text).map(drop),
        "value" => from_str::<Value>(text).map(drop),
        "u8" => from_str::<u8>(text).map(drop),
        "u128" => from_str::<u128>(text).map(drop),
        "f64" => from_str::<f64>(text).map(drop),
        "bool" => from_str::<bool>(text).map(drop),
        "char" => from_str::<char>(text).map(drop),
        "unit" => from_str::<()>(text).map(drop),
        "string" => from_str::<String>(text).map(drop),
        other => panic!("unknown target {other}"),
    }
}

// ---- vectors ------------------------------------------------------------

struct Row {
    name: String,
    target: String,
    text: String,
    kind: String,
    at: Option<(usize, usize)>,
    path: String,
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            other => panic!("bad escape {other:?}"),
        }
    }
    out
}

fn rows() -> Vec<Row> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("serde")
        .join("errors.tsv");
    let text = fs::read_to_string(file).expect("errors.tsv");
    let mut rows = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        assert_eq!(
            parts.len(),
            6,
            "errors.tsv line {} has {} columns",
            n + 1,
            parts.len()
        );
        let at = if parts[4] == "-" {
            None
        } else {
            let (l, c) = parts[4].split_once(':').expect("line:column");
            Some((l.parse().expect("line"), c.parse().expect("column")))
        };
        rows.push(Row {
            name: parts[0].to_owned(),
            target: parts[1].to_owned(),
            text: unescape(parts[2]),
            kind: parts[3].to_owned(),
            at,
            path: parts[5].to_owned(),
        });
    }
    rows
}

fn kind_tag(kind: DataKind) -> &'static str {
    match kind {
        DataKind::TypeMismatch { .. } => "type_mismatch",
        DataKind::InvalidValue { .. } => "invalid_value",
        DataKind::InvalidLength { .. } => "invalid_length",
        DataKind::MissingField { .. } => "missing_field",
        DataKind::DuplicateField { .. } => "duplicate_field",
        DataKind::UnknownField { .. } => "unknown_field",
        DataKind::UnknownVariant { .. } => "unknown_variant",
        DataKind::Unsupported { .. } => "unsupported",
        DataKind::ReservedKey => "reserved_key",
        DataKind::Limit(_) => "limit",
        DataKind::Custom => "custom",
        _ => "other",
    }
}

fn path_string(path: &Path) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let parts: Vec<String> = path
        .segments()
        .iter()
        .map(|segment| match segment {
            Segment::Key(key) => key.clone(),
            Segment::Index(index) => format!("[{index}]"),
        })
        .collect();
    parts.join("/")
}

#[test]
fn table_has_enough_rows() {
    assert!(rows().len() >= 40);
}

#[test]
fn vectors_match() {
    let mut failures = Vec::new();
    for row in rows() {
        let Err(error) = run(&row.target, &row.text) else {
            failures.push(format!("{}: expected an error", row.name));
            continue;
        };
        if row.kind == "yaml" {
            let expected = parse(&row.text, &Options::new()).expect_err("yaml row must fail");
            if error != DeError::Yaml(expected) {
                failures.push(format!("{}: yaml error differs", row.name));
            }
            if error.kind().is_some() || !error.path().is_empty() {
                failures.push(format!("{}: yaml error has data parts", row.name));
            }
            continue;
        }
        let Some(kind) = error.kind() else {
            failures.push(format!("{}: not a data error", row.name));
            continue;
        };
        if kind_tag(kind) != row.kind {
            failures.push(format!("{}: kind {}", row.name, kind_tag(kind)));
        }
        let at = error
            .location()
            .map(|l| (l.position.line, l.position.column));
        if at != row.at {
            failures.push(format!("{}: location {at:?}", row.name));
        }
        let path = path_string(&error.path());
        if path != row.path {
            failures.push(format!("{}: path {path}", row.name));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

// ---- structured path and location ----------------------------------------

#[test]
fn path_is_structured_data() {
    let error = from_str::<Outer>("items:\n  - n: 1\n  - n: oops\nm: {}\n").expect_err("error");
    let path = error.path();
    assert_eq!(
        path.segments(),
        &[
            Segment::Key("items".to_owned()),
            Segment::Index(1),
            Segment::Key("n".to_owned())
        ]
    );
    assert_eq!(path, Path::root().key("items").index(1).key("n"));
    // Display and Debug never print the segments.
    let shown = format!("{error} {error:?} {path:?}");
    assert!(!shown.contains("items"), "{shown}");
}

#[test]
fn location_agrees_with_span_of() {
    let mut checked = 0;
    for row in rows() {
        if row.kind == "yaml" {
            continue;
        }
        let Err(error) = run(&row.target, &row.text) else {
            continue;
        };
        let stream = Stream::parse(&row.text, &Options::new()).expect("parse");
        let document = stream.documents().next().expect("document");
        let (Some(location), Some(span)) = (error.location(), document.span_of(&error.path()))
        else {
            continue;
        };
        assert_eq!(location.span, span, "{}", row.name);
        assert_eq!(
            location.position,
            stream.position(span.start),
            "{}",
            row.name
        );
        checked += 1;
    }
    assert!(checked >= 30, "only {checked} rows were addressable");
}

#[test]
fn alias_and_merge_errors_point_at_the_site() {
    let text = "base: &a [1, bad]\nlist: *a\n";
    let error = from_str::<WList>(text).expect_err("alias");
    let span = error.location().expect("location").span;
    assert_eq!(&text[span.start..span.end], "*a");

    let text = "d: &d {n: bad}\n<<: *d\n";
    let error = from_str::<W>(text).expect_err("merge");
    let span = error.location().expect("location").span;
    assert_eq!(&text[span.start..span.end], "*d");

    // An alias to a sequence of merge sources: the site is that alias.
    let text = "s: &s [{m: 1}, {n: bad}]\n<<: *s\n";
    let error = from_str::<W>(text).expect_err("merged sequence");
    assert_eq!(error.path(), Path::root().key("n"));
    let span = error.location().expect("location").span;
    assert_eq!(&text[span.start..span.end], "*s");
}

#[test]
fn unknown_field_points_at_the_value() {
    let text = "a: 1\nz: 2\n";
    let error = from_str::<Deny>(text).expect_err("unknown");
    let span = error.location().expect("location").span;
    assert_eq!(&text[span.start..span.end], "2");
    assert_eq!(error.path(), Path::root().key("z"));
}

#[test]
fn missing_field_points_at_the_mapping() {
    let text = "items:\n  - {}\nm: {}\n";
    let error = from_str::<Outer>(text).expect_err("missing");
    let span = error.location().expect("location").span;
    assert_eq!(&text[span.start..span.end], "{}");
    assert_eq!(error.kind(), Some(DataKind::MissingField { field: "n" }));
}

#[test]
fn kinds_carry_static_data_only() {
    let error = from_str::<Deny>("a: 1\nz: 2\n").expect_err("unknown");
    assert_eq!(
        error.kind(),
        Some(DataKind::UnknownField { expected: &["a"] })
    );
    let error = from_str::<E>("Bogus\n").expect_err("variant");
    assert_eq!(
        error.kind(),
        Some(DataKind::UnknownVariant {
            expected: &["Unit", "New", "Tup", "St"]
        })
    );
    let error = from_str::<(u32, String)>("[1]\n").expect_err("length");
    assert_eq!(error.kind(), Some(DataKind::InvalidLength { len: 1 }));
    let error = from_str::<Pair>("a: x\nb: y\n").expect_err("type");
    assert!(matches!(
        error.kind(),
        Some(DataKind::TypeMismatch {
            found: Category::String,
            ..
        })
    ));
}

#[test]
fn non_scalar_key_truncates_the_path() {
    let error = from_str::<BTreeMap<Value, u32>>("? [a]\n: bad\n").expect_err("value");
    assert!(error.path().is_empty());
    assert!(error.location().is_some());
}

#[test]
fn multi_document_errors_are_per_document() {
    let results = from_str_all::<Pair>("a: 1\nb: x\n---\na: y\nb: z\n", &Options::new());
    let error = results.expect_err("second document");
    assert_eq!(error.kind().map(kind_tag), Some("type_mismatch"));
    let stream = Stream::parse("a: 1\nb: x\n---\na: y\nb: z\n", &Options::new()).expect("parse");
    let mut documents = DocumentDeserializers::new(&stream);
    let first = Pair::deserialize(documents.next().expect("first")).expect("first reads");
    assert_eq!(first.a, 1);
    let second = Pair::deserialize(documents.next().expect("second")).expect_err("second");
    let location = second.location().expect("location");
    assert_eq!(location.position.line, 4);
}

// ---- value origin ---------------------------------------------------------

#[test]
fn value_origin_errors_have_no_location() {
    let value = parse("a: x\nb: y\n", &Options::new()).expect("parse");
    let error = from_value::<Pair>(&value).expect_err("type");
    assert_eq!(error.location(), None);
    assert_eq!(error.path(), Path::root().key("a"));
    assert_eq!(error.kind().map(kind_tag), Some("type_mismatch"));

    let value = parse("a: 1\n", &Options::new()).expect("parse");
    let error = from_value::<Pair>(&value).expect_err("missing");
    assert_eq!(error.location(), None);
    assert_eq!(error.kind().map(kind_tag), Some("missing_field"));

    let value = parse("items:\n  - n: 1\n  - n: 999\nm: {}\n", &Options::new()).expect("parse");
    let error = from_value::<Outer>(&value).expect_err("range");
    assert_eq!(error.location(), None);
    assert_eq!(error.path(), Path::root().key("items").index(1).key("n"));
    assert_eq!(error.kind().map(kind_tag), Some("invalid_value"));

    let value = parse("[1]\n", &Options::new()).expect("parse");
    let error = from_value::<(u32, String)>(&value).expect_err("length");
    assert_eq!(error.location(), None);
    assert_eq!(error.kind(), Some(DataKind::InvalidLength { len: 1 }));

    let value = parse("a: 1\nz: 2\n", &Options::new()).expect("parse");
    let error = from_value::<Deny>(&value).expect_err("unknown");
    assert_eq!(error.location(), None);
    assert_eq!(error.kind().map(kind_tag), Some("unknown_field"));
}

#[test]
fn value_origin_limit_has_no_location() {
    let value = parse("[[[1]]]\n", &Options::new()).expect("parse");
    let error =
        from_value_with::<Value>(&value, &Limits::new().with_max_depth(2)).expect_err("depth");
    assert_eq!(error.location(), None);
    assert_eq!(error.kind().map(kind_tag), Some("limit"));
}

#[test]
fn text_origin_reserved_key_and_limit_kinds() {
    let error = from_str::<Value>("$pawells-yaml::tagged: 1\n").expect_err("reserved");
    assert_eq!(error.kind(), Some(DataKind::ReservedKey));
    let value = parse("a: 1\n", &Options::new()).expect("parse");
    let error =
        from_value_with::<Value>(&value, &Limits::new().with_max_nodes(1)).expect_err("nodes");
    assert!(matches!(error.kind(), Some(DataKind::Limit(_))));
}

// ---- value-free sentinel --------------------------------------------------

fn assert_clean(case: &str, shown: &str) {
    assert!(!shown.contains(SECRET), "{case}: secret leaked");
}

fn show_de(case: &str, error: &DeError) {
    assert_clean(
        case,
        &format!(
            "{error} {error:#} {error:?} {error:#?} {:?} {:?} {:?}",
            error.kind(),
            error.location(),
            error.path()
        ),
    );
    if let Some(kind) = error.kind() {
        assert_clean(case, &format!("{kind} {kind:?}"));
    }
    for segment in error.path().segments() {
        assert_clean(case, &format!("{segment:?}"));
    }
}

fn show_ser(case: &str, error: &SerError) {
    assert_clean(
        case,
        &format!(
            "{error} {error:?} {error:#?} {} {:?}",
            error.kind(),
            error.kind()
        ),
    );
}

#[test]
fn sentinel_in_every_de_error_method() {
    struct Expect;
    impl serde::de::Expected for Expect {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(SECRET)
        }
    }
    use serde::de::Unexpected;
    let errors = vec![
        ("custom", DeError::custom(SECRET)),
        (
            "custom-display",
            DeError::custom(format_args!("{SECRET}{}", 1)),
        ),
        (
            "invalid_type_str",
            DeError::invalid_type(Unexpected::Str(SECRET), &Expect),
        ),
        (
            "invalid_type_other",
            DeError::invalid_type(Unexpected::Other(SECRET), &Expect),
        ),
        (
            "invalid_type_bytes",
            DeError::invalid_type(Unexpected::Bytes(SECRET.as_bytes()), &Expect),
        ),
        (
            "invalid_value",
            DeError::invalid_value(Unexpected::Str(SECRET), &Expect),
        ),
        ("invalid_length", DeError::invalid_length(4, &Expect)),
        (
            "unknown_variant",
            DeError::unknown_variant(SECRET, &["a", "b"]),
        ),
        ("unknown_field", DeError::unknown_field(SECRET, &["a"])),
        ("unknown_field_empty", DeError::unknown_field(SECRET, &[])),
        ("missing_field", DeError::missing_field("name")),
        ("duplicate_field", DeError::duplicate_field("name")),
    ];
    for (case, error) in &errors {
        show_de(case, error);
        // A kind exists for each, and none keeps the message.
        assert!(error.kind().is_some(), "{case}");
        assert_eq!(error.location(), None, "{case}");
        assert!(error.path().is_empty(), "{case}");
    }
    let ser_errors = [
        SerError::custom(SECRET),
        SerError::custom(format_args!("{SECRET}")),
    ];
    for error in &ser_errors {
        show_ser("ser-custom", error);
        assert_eq!(error.kind(), SerKind::Custom);
    }
}

#[test]
fn sentinel_in_every_category_and_kind() {
    let categories = [
        Category::Null,
        Category::Boolean,
        Category::Integer,
        Category::Float,
        Category::Char,
        Category::String,
        Category::Bytes,
        Category::Option,
        Category::Newtype,
        Category::Sequence,
        Category::Mapping,
        Category::Enum,
        Category::Tagged,
        Category::Other,
    ];
    for category in categories {
        assert_clean("category", &format!("{category} {category:?}"));
    }
}

fn secret_texts() -> Vec<(&'static str, String)> {
    vec![
        ("key", format!("{SECRET}: 1\nb: y\n")),
        ("value", format!("a: {SECRET}\nb: y\n")),
        ("quoted-value", format!("a: \"{SECRET}\"\nb: y\n")),
        ("nested-key", format!("items:\n  - {SECRET}: 1\nm: {{}}\n")),
        (
            "nested-value",
            format!("items:\n  - n: {SECRET}\nm: {{}}\n"),
        ),
        ("unknown-field", format!("a: 1\n{SECRET}: 2\n")),
        ("tag", format!("a: !{SECRET} 1\nb: y\n")),
        ("tag-value", format!("!{SECRET} {SECRET}\n")),
        ("variant", format!("{SECRET}\n")),
        ("variant-map", format!("{SECRET}: 1\n")),
        ("variant-tag", format!("!{SECRET} 1\n")),
        ("alias", format!("base: &{SECRET} x\nn: *{SECRET}\n")),
        ("complex-key", format!("? [{SECRET}]\n: 1\n")),
        ("seq", format!("[{SECRET}, {SECRET}]\n")),
        ("syntax", format!("a: [{SECRET}\n")),
        ("duplicate", format!("{SECRET}: 1\n{SECRET}: 2\n")),
        ("bad-merge", format!("<<: {SECRET}\n")),
        ("undefined-alias", format!("a: *{SECRET}\n")),
        ("reserved", format!("$pawells-yaml::tagged: {SECRET}\n")),
        ("two-documents", format!("{SECRET}\n---\n{SECRET}\n")),
    ]
}

#[test]
fn sentinel_never_leaks_from_text_origin() {
    let targets = [
        "pair",
        "outer",
        "nested",
        "deny",
        "denyouter",
        "enum",
        "w",
        "wlist",
        "weird",
        "tuple",
        "optpair",
        "vec",
        "map",
        "mapint",
        "vmap",
        "value",
        "u8",
        "u128",
        "f64",
        "bool",
        "char",
        "unit",
        "string",
    ];
    let mut errors = 0;
    for (case, text) in secret_texts() {
        for target in targets {
            if let Err(error) = run(target, &text) {
                show_de(&format!("{case}/{target}"), &error);
                errors += 1;
            }
        }
        if let Err(error) = from_str_all::<Pair>(&text, &Options::new()) {
            show_de(&format!("{case}/all"), &error);
        }
        if let Err(error) = from_str_with::<Value>(&text, &Options::new().with_merge_keys(false)) {
            show_de(&format!("{case}/with"), &error);
        }
    }
    assert!(errors > 100, "only {errors} errors exercised");
}

#[test]
fn sentinel_never_leaks_from_value_origin() {
    let texts = secret_texts();
    let mut errors = 0;
    for (case, text) in &texts {
        let Ok(value) = parse(text, &Options::new()) else {
            continue;
        };
        for target in [
            "pair", "outer", "deny", "enum", "w", "tuple", "string", "u8",
        ] {
            let result = match target {
                "pair" => from_value::<Pair>(&value).map(drop),
                "outer" => from_value::<Outer>(&value).map(drop),
                "deny" => from_value::<Deny>(&value).map(drop),
                "enum" => from_value::<E>(&value).map(drop),
                "w" => from_value::<W>(&value).map(drop),
                "tuple" => from_value::<(u32, String)>(&value).map(drop),
                "string" => from_value::<String>(&value).map(drop),
                _ => from_value::<u8>(&value).map(drop),
            };
            if let Err(error) = result {
                show_de(&format!("{case}/{target}"), &error);
                assert_eq!(error.location(), None, "{case}/{target}");
                errors += 1;
            }
        }
        let limits = Limits::new().with_max_nodes(1).with_max_scalar_bytes(4);
        if let Err(error) = from_value_with::<Value>(&value, &limits) {
            show_de(&format!("{case}/limits"), &error);
            errors += 1;
        }
    }
    assert!(errors > 40, "only {errors} errors exercised");
}

struct Custom;

impl Serialize for Custom {
    fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
        Err(S::Error::custom(SECRET))
    }
}

struct DupKeys;

impl Serialize for DupKeys {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(2))?;
        map.serialize_entry(SECRET, &1)?;
        map.serialize_entry(SECRET, &2)?;
        map.end()
    }
}

struct BadMarker;

impl Serialize for BadMarker {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("$pawells-yaml::Tagged", 1)?;
        st.serialize_field("$pawells-yaml::tagged", SECRET)?;
        st.end()
    }
}

struct ReservedData;

impl Serialize for ReservedData {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut map = s.serialize_map(Some(1))?;
        map.serialize_entry("$pawells-yaml::tagged", SECRET)?;
        map.end()
    }
}

struct Wide;

impl Serialize for Wide {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(None)?;
        for _ in 0..8 {
            seq.serialize_element(SECRET)?;
        }
        seq.end()
    }
}

struct Deep(usize);

impl Serialize for Deep {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(1))?;
        if self.0 > 0 {
            seq.serialize_element(&Deep(self.0 - 1))?;
        } else {
            seq.serialize_element(SECRET)?;
        }
        seq.end()
    }
}

struct Big;

impl Serialize for Big {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_i128(i128::MAX)
    }
}

#[test]
fn sentinel_never_leaks_from_to_value() {
    let limits = Limits::new().with_max_nodes(3).with_max_scalar_bytes(4);
    let cases: Vec<(&str, Result<Value, SerError>)> = vec![
        ("custom", to_value(&Custom)),
        ("duplicate", to_value(&DupKeys)),
        ("marker", to_value(&BadMarker)),
        ("reserved", to_value(&ReservedData)),
        ("i128", to_value(&Big)),
        ("depth", to_value(&Deep(70))),
        ("nodes", to_value_with(&Wide, &limits)),
        ("scalar", to_value_with(&SECRET, &limits)),
    ];
    let expected = [
        SerKind::Custom,
        SerKind::DuplicateKey,
        SerKind::Marker,
        SerKind::ReservedKey,
        SerKind::Unsupported { what: "" },
    ];
    for (index, (case, result)) in cases.iter().enumerate() {
        let error = result.as_ref().expect_err(case);
        show_ser(case, error);
        if let Some(kind) = expected.get(index)
            && !matches!(kind, SerKind::Unsupported { .. })
        {
            assert_eq!(error.kind(), *kind, "{case}");
        }
    }
    assert!(matches!(cases[4].1, Err(ref e) if matches!(e.kind(), SerKind::Unsupported { .. })));
    for (case, result) in cases.iter().skip(5) {
        assert!(
            matches!(result.as_ref().expect_err(case).kind(), SerKind::Limit(_)),
            "{case}"
        );
    }
}

#[test]
fn debug_of_deserializers_shows_no_content() {
    let text = format!("{SECRET}: {SECRET}\n---\n{SECRET}\n");
    let stream = Stream::parse(&text, &Options::new()).expect("parse");
    let mut deserializer = DocumentDeserializers::new(&stream);
    let shown = format!("{deserializer:?} {deserializer:#?}");
    assert_clean("deserializer", &shown);
    let document = deserializer.next().expect("document");
    let shown = format!("{document:?} {document:#?}");
    assert_clean("document-deserializer", &shown);
    let error = Pair::deserialize(document).expect_err("error");
    show_de("document-error", &error);
}

#[test]
fn error_traits_are_usable() {
    fn assert_traits<T: Display + Debug + Clone + PartialEq + Eq + std::error::Error>() {}
    assert_traits::<DeError>();
    assert_traits::<SerError>();
}

#[test]
fn an_f32_target_rejects_a_finite_float_outside_its_range() {
    // `3.4028236e38` is past f32::MAX plus half an ulp (2^128 - 2^103), so it
    // rounds to an infinity.
    for text in [
        "1e39\n",
        "-1e39\n",
        "3.5e38\n",
        "3.4028236e38\n",
        "-3.4028236e38\n",
    ] {
        let error = pawells_core::yaml::from_str::<f32>(text).expect_err("out of f32 range");
        assert!(
            matches!(
                error,
                DeError::Data {
                    kind: DataKind::InvalidValue {
                        found: Category::Float
                    },
                    ..
                }
            ),
            "{text:?}"
        );
        // The same text fits f64, and the value-origin read agrees.
        assert!(pawells_core::yaml::from_str::<f64>(text).is_ok());
        let value = pawells_core::yaml::parse(text, &Options::new()).expect("parses");
        assert!(pawells_core::yaml::from_value::<f32>(&value).is_err());
    }
    assert_eq!(
        pawells_core::yaml::from_str::<f32>("3.4e38\n").ok(),
        Some(3.4e38_f32)
    );
    // The shortest text of f32::MAX is above it as an f64 and rounds to it.
    assert!(
        "3.4028235e38"
            .parse::<f64>()
            .is_ok_and(|x| x > f64::from(f32::MAX))
    );
    assert_eq!(
        pawells_core::yaml::from_str::<f32>("3.4028235e38\n").ok(),
        Some(f32::MAX)
    );
    assert_eq!(
        pawells_core::yaml::from_str::<f32>("-3.4028235e38\n").ok(),
        Some(f32::MIN)
    );
    assert_eq!(
        pawells_core::yaml::from_str::<f32>(".inf\n").ok(),
        Some(f32::INFINITY)
    );
    assert_eq!(
        pawells_core::yaml::from_str::<f32>("-.inf\n").ok(),
        Some(f32::NEG_INFINITY)
    );
    assert!(pawells_core::yaml::from_str::<f32>(".nan\n").is_ok_and(f32::is_nan));
    assert_eq!(
        pawells_core::yaml::from_str::<f32>("16777216\n").ok(),
        Some(16_777_216.0)
    );
}
