//! Serde layer, `Value` side: the composer differential (R303), the laws of
//! R336 and foreign transport of the tagged marker (R335, R311).
//!
//! The differential reads every configuration corpus case (plus CRLF and BOM
//! variants), every valid case of the vendored suite, the malformed table and a
//! set of merge and alias texts. For each document the typed layer
//! (`Value::deserialize` over `DocumentDeserializer`) must equal
//! `Document::value()`, and where the composer fails it must fail with
//! `DeError::Yaml` holding the identical `YamlError`. Failure output names the
//! case; the value dump appears only on a mismatch.

// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![cfg(feature = "yaml-serde")]

#[path = "yaml/mod.rs"]
mod common;

use std::fs;
use std::path::PathBuf;

use common::dump::dump;
use common::splitmix::Rng;
use pawells_core::yaml::{
    DataKind, DeError, DocumentDeserializers, DuplicateKeys, Limits, Mapping, Number, Options,
    Stream, Tag, Tagged, Value, YamlError, from_str_all, from_value, parse_all, to_value,
};
use serde::de::value::{MapDeserializer, SeqDeserializer};
use serde::de::{self, IntoDeserializer};
use serde::{Deserialize, Serialize, ser};

const TAGGED_FIELD: &str = "$pawells-yaml::tagged";
const TAGGED_STRUCT: &str = "$pawells-yaml::Tagged";

// ---- the differential ----------------------------------------------------

#[derive(Default)]
struct Stats {
    inputs: usize,
    unparsed: usize,
    documents: usize,
    value_documents: usize,
    error_documents: usize,
}

fn compare(label: &str, bytes: &[u8], options: &Options, stats: &mut Stats) -> Result<(), String> {
    stats.inputs += 1;
    if let Ok(text) = std::str::from_utf8(bytes) {
        match (
            parse_all(text, options),
            from_str_all::<Value>(text, options),
        ) {
            (Ok(a), Ok(b)) if a == b => {}
            (Err(a), Err(DeError::Yaml(b))) if a == b => {}
            _ => return Err(format!("{label}: parse_all and from_str_all differ")),
        }
    }
    let Ok(stream) = Stream::from_slice(bytes, options) else {
        stats.unparsed += 1;
        return Ok(());
    };
    for (index, (document, typed)) in stream
        .documents()
        .zip(DocumentDeserializers::new(&stream))
        .enumerate()
    {
        stats.documents += 1;
        let expected = document.value();
        let got = Value::deserialize(typed);
        match (expected, got) {
            (Ok(a), Ok(b)) => {
                if a != b {
                    return Err(format!(
                        "{label}: document {index} differs\nexpected {}\ngot      {}",
                        dump(&a),
                        dump(&b)
                    ));
                }
                match from_value::<Value>(&a) {
                    Ok(back) if back == a => {}
                    _ => return Err(format!("{label}: document {index}: from_value differs")),
                }
                match to_value(&a) {
                    Ok(back) if back == a => {}
                    _ => return Err(format!("{label}: document {index}: to_value differs")),
                }
                stats.value_documents += 1;
            }
            (Err(a), Err(DeError::Yaml(b))) => {
                if a != b {
                    return Err(format!("{label}: document {index}: different YamlError"));
                }
                stats.error_documents += 1;
            }
            (Ok(_), Err(_)) => {
                return Err(format!("{label}: document {index}: typed layer failed"));
            }
            (Err(_), Ok(_)) => {
                return Err(format!(
                    "{label}: document {index}: typed layer accepted an error document"
                ));
            }
            (Err(_), Err(_)) => {
                return Err(format!(
                    "{label}: document {index}: error is not DeError::Yaml"
                ));
            }
        }
    }
    Ok(())
}

fn run_all(items: &[(String, Vec<u8>, Options)]) -> Stats {
    let mut stats = Stats::default();
    let mut failures = Vec::new();
    for (label, bytes, options) in items {
        if let Err(message) = compare(label, bytes, options, &mut stats) {
            failures.push(message);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    stats
}

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("gitlab")
}

fn crlf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for &byte in bytes {
        if byte == b'\n' {
            out.push(b'\r');
        }
        out.push(byte);
    }
    out
}

fn bom(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0xEF, 0xBB, 0xBF];
    out.extend_from_slice(bytes);
    out
}

#[test]
fn gitlab_corpus_matches_the_composer() {
    let mut names: Vec<String> = fs::read_dir(corpus_dir())
        .expect("corpus directory")
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    names.sort();
    let mut items = Vec::new();
    for name in &names {
        let bytes = fs::read(corpus_dir().join(name).join("in.yml")).expect("in.yml");
        items.push((format!("gitlab/{name}"), crlf(&bytes), Options::new()));
        items.push((format!("gitlab/{name} (bom)"), bom(&bytes), Options::new()));
        items.push((format!("gitlab/{name}"), bytes, Options::new()));
    }
    let stats = run_all(&items);
    assert!(names.len() >= 16, "corpus present");
    assert!(stats.value_documents >= names.len());
    println!(
        "gitlab: inputs={} documents={} values={} errors={} unparsed={}",
        stats.inputs, stats.documents, stats.value_documents, stats.error_documents, stats.unparsed
    );
}

#[test]
fn yaml_test_suite_matches_the_composer() {
    let mut items = Vec::new();
    for case in common::cases() {
        if case.is_error() {
            continue;
        }
        let Some(bytes) = case.read("in.yaml") else {
            continue;
        };
        items.push((format!("suite/{}", case.id), bytes.clone(), Options::new()));
        items.push((
            format!("suite/{} (lastwins)", case.id),
            bytes,
            Options::new().with_duplicate_keys(DuplicateKeys::LastWins),
        ));
    }
    assert!(!items.is_empty(), "suite present");
    let stats = run_all(&items);
    assert!(stats.documents > 0);
    assert!(stats.value_documents > 0);
    println!(
        "suite: inputs={} documents={} values={} errors={} unparsed={}",
        stats.inputs, stats.documents, stats.value_documents, stats.error_documents, stats.unparsed
    );
}

const MERGE_TEXTS: &[&str] = &[
    "base: &b {a: 1, b: 2}\nuse:\n  <<: *b\n  c: 3\n",
    "base: &b {a: 1, b: 2}\nuse:\n  <<: *b\n  a: 9\n",
    "x: &x {a: 1}\ny: &y {a: 2, b: 3}\nz:\n  <<: [*x, *y]\n",
    "x: &x {a: 1}\ny: &y {a: 2}\nz:\n  <<: [*y, *x]\n  k: v\n",
    "a: &a {p: 1}\nb: &b\n  <<: *a\n  q: 2\nc:\n  <<: *b\n  r: 3\n",
    "a: &a {p: 1}\nb:\n  <<: *a\n  <<: {z: 1}\n",
    "<<: {a: 1}\nb: 2\n",
    "a:\n  <<: {x: 1}\n  <<: {y: 2}\n",
    "a:\n  <<: 5\n",
    "a:\n  <<: [1, 2]\n",
    "a:\n  <<: [{x: 1}, 5]\n",
    "a:\n  <<: ~\n",
    "a:\n  <<:\n",
    "a:\n  <<: foo\n",
    "m: {<<: {a: 1}, b: 2}\n",
    "k: &k v\nl: *k\nm: [*k, *k]\n",
    "a: &a [1, 2]\nb: *a\nc: &c {x: *a}\nd: *c\n",
    "a: 1\na: 2\n",
    "a: 1\nb: 2\na: 3\n",
    "? [1, 2]\n: v\n? {a: 1}\n: w\n",
    "? [1, 2]\n: v\n? [1, 2]\n: w\n",
    "1: a\n1.0: b\ntrue: c\n~: d\n",
    "1: a\n0x1: b\n",
    "a: !tag 1\nb: !!str 1\nc: !!int \"5\"\nd: !!float 1\n",
    "a: !!seq [1]\nb: !!map {x: 1}\ne: !local {a: 1}\n",
    "a: !<tag:example.com,2000:t> v\n",
    "%TAG !e! tag:example.com,2000:\n---\na: !e!foo bar\n",
    "a:\nb: ~\nc: ''\nd: !!str\n",
    "- &a x\n- *a\n- <<: {k: 1}\n",
    "&a a: &b b\n*a : *b\n",
    "a: &a {<<: {x: 1}}\nb: {<<: *a}\n",
    "---\na: 1\n---\n<<: {b: 2}\n---\n",
    "a: .inf\nb: -.INF\nc: .nan\nd: 0o17\ne: 0xFF\n",
    "a: 18446744073709551615\nb: -9223372036854775808\n",
    "a: 18446744073709551616\n",
    "a: *undefined\n",
    "&a a: *a\n",
    "a: &a [*a]\n",
    "[a, b: c, {d: e}]\n",
    "\"a\\tb\": 'it''s'\n",
];

#[test]
fn merge_and_alias_texts_match_the_composer() {
    let mut items = Vec::new();
    for (index, text) in MERGE_TEXTS.iter().enumerate() {
        for (name, options) in [
            ("default", Options::new()),
            (
                "lastwins",
                Options::new().with_duplicate_keys(DuplicateKeys::LastWins),
            ),
            ("nomerge", Options::new().with_merge_keys(false)),
        ] {
            items.push((
                format!("merge/{index} ({name})"),
                text.as_bytes().to_vec(),
                options,
            ));
        }
    }
    let stats = run_all(&items);
    assert!(stats.value_documents > 0);
    assert!(stats.error_documents > 0, "error cases are present");
    println!(
        "merge: inputs={} documents={} values={} errors={} unparsed={}",
        stats.inputs, stats.documents, stats.value_documents, stats.error_documents, stats.unparsed
    );
}

#[test]
fn malformed_table_matches_the_composer() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("malformed")
        .join("cases.tsv");
    let text = fs::read_to_string(path).expect("cases.tsv");
    let mut items = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, mode, _outcome, _at, input] = fields.as_slice() else {
            panic!("cases.tsv: expected 5 fields");
        };
        let options = if *mode == "lastwins" {
            Options::new().with_duplicate_keys(DuplicateKeys::LastWins)
        } else {
            Options::new()
        };
        items.push((
            format!("malformed/{name}"),
            common::unescape_bytes(input).expect("cases.tsv escape"),
            options,
        ));
    }
    assert!(items.len() >= 50, "table present");
    let stats = run_all(&items);
    assert!(stats.documents > 0);
    assert!(stats.error_documents > 0);
    println!(
        "malformed: inputs={} documents={} values={} errors={} unparsed={}",
        stats.inputs, stats.documents, stats.value_documents, stats.error_documents, stats.unparsed
    );
}

#[test]
fn limits_errors_match_the_composer() {
    let options = Options::new().with_limits(Limits::new().with_max_nodes(5));
    let items = vec![
        (
            "limits/nodes".to_string(),
            b"a: [1, 2, 3, 4, 5, 6, 7, 8]\n".to_vec(),
            options,
        ),
        (
            "limits/depth".to_string(),
            b"[[[[1]]]]\n".to_vec(),
            Options::new().with_limits(Limits::new().with_max_depth(3)),
        ),
        (
            "limits/alias-bomb".to_string(),
            b"a: &a [x, x, x, x]\nb: &b [*a, *a, *a, *a]\nc: &c [*b, *b, *b, *b]\nd: [*c, *c, *c, *c]\n"
                .to_vec(),
            Options::new().with_limits(Limits::new().with_max_nodes(100)),
        ),
    ];
    let stats = run_all(&items);
    assert!(stats.error_documents >= 2);
}

// ---- laws (R336) ---------------------------------------------------------

fn random_string(rng: &mut Rng) -> String {
    const POOL: &[&str] = &[
        "",
        "a",
        "b",
        "1.10",
        "~",
        "x y",
        "\u{e9}",
        "multi\nline",
        "true",
        "0x1F",
        "<<",
        "key",
    ];
    POOL.get(rng.below(POOL.len()))
        .copied()
        .unwrap_or("a")
        .to_string()
}

fn random_number(rng: &mut Rng) -> Number {
    const FLOATS: &[f64] = &[
        0.0,
        -0.0,
        1.5,
        -2.25,
        1e300,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    match rng.below(4) {
        0 => Number::from_i64(i64::try_from(rng.below(1000)).unwrap_or(0) - 500),
        1 => Number::from_u64(u64::MAX - u64::try_from(rng.below(1000)).unwrap_or(0)),
        2 => Number::from_i64(i64::MIN + i64::try_from(rng.below(10)).unwrap_or(0)),
        _ => Number::from_f64(FLOATS.get(rng.below(FLOATS.len())).copied().unwrap_or(0.0)),
    }
}

fn random_value(rng: &mut Rng, depth: usize) -> Value {
    let kinds = if depth == 0 { 4 } else { 7 };
    match rng.below(kinds) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(2)),
        2 => Value::Number(random_number(rng)),
        3 => Value::String(random_string(rng)),
        4 => Value::Sequence(
            (0..rng.below(4))
                .map(|_| random_value(rng, depth - 1))
                .collect(),
        ),
        5 => {
            let mut map = Mapping::new();
            for _ in 0..rng.below(4) {
                let key = if rng.chance(4) {
                    random_value(rng, depth - 1)
                } else {
                    Value::String(random_string(rng))
                };
                map.insert(key, random_value(rng, depth - 1));
            }
            Value::Mapping(map)
        }
        _ => {
            let tag = Tag::new(format!("!t{}", rng.below(3)));
            Value::Tagged(Box::new(Tagged::new(tag, random_value(rng, depth - 1))))
        }
    }
}

#[test]
fn laws_hold_for_random_values() {
    let mut rng = Rng::new(0x5EED_0013);
    let mut tagged = 0;
    let mut complex_keys = 0;
    for n in 0..1500 {
        let value = random_value(&mut rng, 4);
        match &value {
            Value::Tagged(_) => tagged += 1,
            Value::Mapping(map) if map.keys().any(|k| matches!(k, Value::Sequence(_))) => {
                complex_keys += 1;
            }
            _ => {}
        }
        let back = to_value(&value).unwrap_or_else(|_| panic!("to_value failed on value {n}"));
        assert!(back == value, "to_value differs on value {n}");
        let typed: Value =
            from_value(&value).unwrap_or_else(|_| panic!("from_value failed on value {n}"));
        assert!(typed == value, "from_value differs on value {n}");
    }
    assert!(tagged > 0 && complex_keys > 0);
}

#[test]
fn laws_hold_for_edge_values() {
    let cases = [
        Value::Null,
        Value::Number(Number::from_f64(f64::NAN)),
        Value::Number(Number::from_u64(u64::MAX)),
        Value::Number(Number::from_i64(i64::MIN)),
        Value::Sequence(Vec::new()),
        Value::Mapping(Mapping::new()),
        Value::Tagged(Box::new(Tagged::new(
            Tag::new("!ref"),
            Value::Sequence(vec![Value::from("a"), Value::from("b")]),
        ))),
        Value::Tagged(Box::new(Tagged::new(
            Tag::new("!outer"),
            Value::Tagged(Box::new(Tagged::new(Tag::new("!inner"), Value::Null))),
        ))),
    ];
    for value in cases {
        assert!(to_value(&value).expect("to_value") == value);
        assert!(from_value::<Value>(&value).expect("from_value") == value);
    }
}

// ---- foreign transport ---------------------------------------------------

#[derive(Debug)]
struct RecError;

impl std::fmt::Display for RecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("rec error")
    }
}
impl std::error::Error for RecError {}
impl ser::Error for RecError {
    fn custom<T: std::fmt::Display>(_msg: T) -> Self {
        Self
    }
}
impl de::Error for RecError {
    fn custom<T: std::fmt::Display>(_msg: T) -> Self {
        Self
    }
}

/// A generic data-model tree: what a foreign format would carry.
#[derive(Clone)]
enum Rec {
    Unit,
    Bool(bool),
    I64(i64),
    U64(u64),
    F64(f64),
    Str(String),
    Seq(Vec<Rec>),
    Map(Vec<(Rec, Rec)>),
    /// A struct as a foreign serializer saw it: name and fields.
    Struct(&'static str, Vec<(&'static str, Rec)>),
}

struct RecSer;
struct RecSeq(Vec<Rec>);
struct RecMap(Vec<(Rec, Rec)>, Option<Rec>);
struct RecStruct(&'static str, Vec<(&'static str, Rec)>);

macro_rules! unsupported {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*) => {
        $(fn $name(self, $(_: $ty,)*) -> Result<$ret, RecError> { Err(RecError) })*
    };
}

impl ser::Serializer for RecSer {
    type Ok = Rec;
    type Error = RecError;
    type SerializeSeq = RecSeq;
    type SerializeTuple = RecSeq;
    type SerializeTupleStruct = ser::Impossible<Rec, RecError>;
    type SerializeTupleVariant = ser::Impossible<Rec, RecError>;
    type SerializeMap = RecMap;
    type SerializeStruct = RecStruct;
    type SerializeStructVariant = ser::Impossible<Rec, RecError>;

    fn serialize_bool(self, v: bool) -> Result<Rec, RecError> {
        Ok(Rec::Bool(v))
    }
    fn serialize_i8(self, v: i8) -> Result<Rec, RecError> {
        Ok(Rec::I64(v.into()))
    }
    fn serialize_i16(self, v: i16) -> Result<Rec, RecError> {
        Ok(Rec::I64(v.into()))
    }
    fn serialize_i32(self, v: i32) -> Result<Rec, RecError> {
        Ok(Rec::I64(v.into()))
    }
    fn serialize_i64(self, v: i64) -> Result<Rec, RecError> {
        Ok(Rec::I64(v))
    }
    fn serialize_u8(self, v: u8) -> Result<Rec, RecError> {
        Ok(Rec::U64(v.into()))
    }
    fn serialize_u16(self, v: u16) -> Result<Rec, RecError> {
        Ok(Rec::U64(v.into()))
    }
    fn serialize_u32(self, v: u32) -> Result<Rec, RecError> {
        Ok(Rec::U64(v.into()))
    }
    fn serialize_u64(self, v: u64) -> Result<Rec, RecError> {
        Ok(Rec::U64(v))
    }
    fn serialize_f32(self, v: f32) -> Result<Rec, RecError> {
        Ok(Rec::F64(v.into()))
    }
    fn serialize_f64(self, v: f64) -> Result<Rec, RecError> {
        Ok(Rec::F64(v))
    }
    fn serialize_char(self, v: char) -> Result<Rec, RecError> {
        Ok(Rec::Str(v.to_string()))
    }
    fn serialize_str(self, v: &str) -> Result<Rec, RecError> {
        Ok(Rec::Str(v.to_string()))
    }
    fn serialize_none(self) -> Result<Rec, RecError> {
        Ok(Rec::Unit)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Rec, RecError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<Rec, RecError> {
        Ok(Rec::Unit)
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<Rec, RecError> {
        Ok(Rec::Unit)
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Rec, RecError> {
        value.serialize(self)
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<RecSeq, RecError> {
        Ok(RecSeq(Vec::new()))
    }
    fn serialize_tuple(self, _len: usize) -> Result<RecSeq, RecError> {
        Ok(RecSeq(Vec::new()))
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<RecMap, RecError> {
        Ok(RecMap(Vec::new(), None))
    }
    fn serialize_struct(self, name: &'static str, _len: usize) -> Result<RecStruct, RecError> {
        Ok(RecStruct(name, Vec::new()))
    }

    unsupported! {
        serialize_bytes(v: &[u8]) -> Rec;
        serialize_unit_variant(n: &'static str, i: u32, v: &'static str) -> Rec;
        serialize_tuple_struct(n: &'static str, l: usize) -> ser::Impossible<Rec, RecError>;
        serialize_tuple_variant(n: &'static str, i: u32, v: &'static str, l: usize) -> ser::Impossible<Rec, RecError>;
        serialize_struct_variant(n: &'static str, i: u32, v: &'static str, l: usize) -> ser::Impossible<Rec, RecError>;
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<Rec, RecError> {
        Err(RecError)
    }
}

impl ser::SerializeSeq for RecSeq {
    type Ok = Rec;
    type Error = RecError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecError> {
        self.0.push(value.serialize(RecSer)?);
        Ok(())
    }
    fn end(self) -> Result<Rec, RecError> {
        Ok(Rec::Seq(self.0))
    }
}

impl ser::SerializeTuple for RecSeq {
    type Ok = Rec;
    type Error = RecError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecError> {
        self.0.push(value.serialize(RecSer)?);
        Ok(())
    }
    fn end(self) -> Result<Rec, RecError> {
        Ok(Rec::Seq(self.0))
    }
}

impl ser::SerializeMap for RecMap {
    type Ok = Rec;
    type Error = RecError;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), RecError> {
        self.1 = Some(key.serialize(RecSer)?);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), RecError> {
        let key = self.1.take().ok_or(RecError)?;
        self.0.push((key, value.serialize(RecSer)?));
        Ok(())
    }
    fn end(self) -> Result<Rec, RecError> {
        Ok(Rec::Map(self.0))
    }
}

impl ser::SerializeStruct for RecStruct {
    type Ok = Rec;
    type Error = RecError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RecError> {
        self.1.push((key, value.serialize(RecSer)?));
        Ok(())
    }
    fn end(self) -> Result<Rec, RecError> {
        Ok(Rec::Struct(self.0, self.1))
    }
}

impl<'de> IntoDeserializer<'de, RecError> for Rec {
    type Deserializer = Rec;
    fn into_deserializer(self) -> Rec {
        self
    }
}

impl<'de> de::Deserializer<'de> for Rec {
    type Error = RecError;

    fn deserialize_any<V: de::Visitor<'de>>(self, visitor: V) -> Result<V::Value, RecError> {
        match self {
            Rec::Unit => visitor.visit_unit(),
            Rec::Bool(v) => visitor.visit_bool(v),
            Rec::I64(v) => visitor.visit_i64(v),
            Rec::U64(v) => visitor.visit_u64(v),
            Rec::F64(v) => visitor.visit_f64(v),
            Rec::Str(v) => visitor.visit_string(v),
            Rec::Seq(items) => {
                let mut seq = SeqDeserializer::new(items.into_iter());
                let out = visitor.visit_seq(&mut seq)?;
                seq.end()?;
                Ok(out)
            }
            Rec::Map(entries) => {
                let mut map = MapDeserializer::new(entries.into_iter());
                let out = visitor.visit_map(&mut map)?;
                map.end()?;
                Ok(out)
            }
            Rec::Struct(_, fields) => {
                let entries: Vec<(Rec, Rec)> = fields
                    .into_iter()
                    .map(|(k, v)| (Rec::Str(k.to_string()), v))
                    .collect();
                de::Deserializer::deserialize_any(Rec::Map(entries), visitor)
            }
        }
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

fn through_foreign(value: &Value) -> (Rec, Value) {
    let rec = value.serialize(RecSer).expect("foreign serialize");
    let back = Value::deserialize(rec.clone()).expect("foreign deserialize");
    (rec, back)
}

#[test]
fn tagged_marker_round_trips_through_a_foreign_format() {
    let tagged = Value::Tagged(Box::new(Tagged::new(
        Tag::new("!reference"),
        Value::Sequence(vec![Value::from("job"), Value::from("script")]),
    )));
    let (rec, back) = through_foreign(&tagged);
    let Rec::Struct(name, fields) = rec else {
        panic!("a foreign serializer sees a struct");
    };
    assert_eq!(name, TAGGED_STRUCT);
    assert_eq!(fields.len(), 1);
    assert_eq!(fields.first().map(|(k, _)| *k), Some(TAGGED_FIELD));
    assert!(back == tagged);

    let nested = Value::Sequence(vec![tagged.clone(), Value::Null, tagged]);
    let (_, back) = through_foreign(&nested);
    assert!(back == nested);
}

#[test]
fn every_random_value_round_trips_through_a_foreign_format() {
    let mut rng = Rng::new(0xF0E1_1613);
    for n in 0..300 {
        let value = random_value(&mut rng, 3);
        let (_, back) = through_foreign(&value);
        assert!(back == value, "foreign round trip differs on value {n}");
    }
}

#[test]
fn a_plain_mapping_is_never_misread_as_tagged() {
    // Ordinary keys.
    let rec = Rec::Map(vec![(Rec::Str("a".into()), Rec::I64(1))]);
    let value = Value::deserialize(rec).expect("plain map");
    assert!(matches!(value, Value::Mapping(_)));

    // The marker key is not first: an ordinary mapping.
    let rec = Rec::Map(vec![
        (Rec::Str("a".into()), Rec::I64(1)),
        (
            Rec::Str(TAGGED_FIELD.into()),
            Rec::Seq(vec![Rec::Str("!t".into()), Rec::Unit]),
        ),
    ]);
    let value = Value::deserialize(rec).expect("marker key second");
    let map = value.as_mapping().expect("mapping");
    assert_eq!(map.len(), 2);

    // A map that looks like the marker but is a struct of another name or has
    // extra entries is not accepted as tagged.
    let rec = Rec::Map(vec![
        (
            Rec::Str(TAGGED_FIELD.into()),
            Rec::Seq(vec![Rec::Str("!t".into()), Rec::Unit]),
        ),
        (Rec::Str("extra".into()), Rec::I64(1)),
    ]);
    assert!(Value::deserialize(rec).is_err());

    // The marker alone is tagged.
    let rec = Rec::Map(vec![(
        Rec::Str(TAGGED_FIELD.into()),
        Rec::Seq(vec![Rec::Str("!t".into()), Rec::Bool(true)]),
    )]);
    let value = Value::deserialize(rec).expect("marker");
    let tagged = value.as_tagged().expect("tagged");
    assert_eq!(tagged.tag().as_str(), "!t");
    assert!(tagged.value() == &Value::Bool(true));

    // Other keys that merely start alike stay mappings.
    let mut map = Mapping::new();
    map.insert(Value::from("$pawells-yaml::tagged2"), Value::from(1_i64));
    let value = Value::Mapping(map);
    assert!(to_value(&value).expect("to_value") == value);
}

#[test]
fn the_reserved_key_is_rejected_on_both_origins() {
    let reserved = |error: &DeError| matches!(error.kind(), Some(DataKind::ReservedKey));

    let text = format!("\"{TAGGED_FIELD}\": 1\n");
    let error = pawells_core::yaml::from_str::<Value>(&text).expect_err("text origin");
    assert!(reserved(&error));
    assert!(error.location().is_some());

    let nested = format!("outer:\n  \"{TAGGED_FIELD}\": [a, b]\n");
    let error = pawells_core::yaml::from_str::<Value>(&nested).expect_err("nested text origin");
    assert!(reserved(&error));

    let mut map = Mapping::new();
    map.insert(Value::from(TAGGED_FIELD), Value::from(1_i64));
    let error = from_value::<Value>(&Value::Mapping(map)).expect_err("value origin");
    assert!(reserved(&error));
    assert!(error.location().is_none());

    // Parsing is unaffected: the key is legal YAML.
    let value = pawells_core::yaml::parse(&text, &Options::new()).expect("parse accepts the key");
    assert!(value.as_mapping().is_some());
}

#[test]
fn text_and_value_origin_agree_on_a_typed_read() {
    let text = "a: [1, 2.5, ~, true]\nb: {c: d}\n";
    let value = pawells_core::yaml::parse(text, &Options::new()).expect("parse");
    let from_text: Value = pawells_core::yaml::from_str(text).expect("from_str");
    let from_val: Value = from_value(&value).expect("from_value");
    assert!(from_text == value && from_val == value);
    let error: Result<Vec<Value>, DeError> = from_str_all("a: [", &Options::new());
    assert!(matches!(
        error,
        Err(DeError::Yaml(YamlError::Syntax { .. }))
    ));
}
