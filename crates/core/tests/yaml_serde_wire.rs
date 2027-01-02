//! Wire tests: typed reads from YAML text through the serde layer, the stored hint
//! vectors (`tests/data/yaml/serde/hints.tsv`) and derived types of every enum representation.

// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![cfg(feature = "yaml-serde")]
#![allow(dead_code, reason = "derived targets are read through Debug only")]

use std::collections::BTreeMap;

use pawells_core::yaml::{
    DataKind, DeError, Options, Value, from_str, from_str_all, from_value, parse,
};
use serde::Deserialize;

fn pv(text: &str) -> Value {
    parse(text, &Options::new()).unwrap()
}

#[derive(Debug, Deserialize)]
struct UnitS;

#[derive(Debug, Deserialize)]
struct NewS(i64);

#[derive(Debug, Deserialize)]
struct TupS(i64, i64);

#[derive(Debug, Deserialize)]
struct Bytes(#[serde(deserialize_with = "bytes_seq")] Vec<u8>);

fn bytes_seq<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    use serde::de::{SeqAccess, Visitor};
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = Vec<u8>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("bytes")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Vec<u8>, A::Error> {
            let mut out = Vec::new();
            while let Some(b) = a.next_element::<u8>()? {
                out.push(b);
            }
            Ok(out)
        }
    }
    d.deserialize_byte_buf(V)
}

#[derive(Debug, Deserialize)]
struct S {
    a: i64,
    b: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Deny {
    a: i64,
}

#[derive(Debug, Deserialize)]
struct Dflt {
    a: i64,
    #[serde(default = "seven")]
    b: i64,
}

fn seven() -> i64 {
    7
}

#[derive(Debug, Deserialize)]
struct Ren {
    #[serde(rename = "new-name")]
    old: i64,
}

#[derive(Debug, Deserialize)]
struct Ali {
    #[serde(alias = "other")]
    f: i64,
}

#[derive(Debug, Deserialize)]
struct OptS {
    a: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Skip {
    a: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    b: Option<i64>,
}

#[derive(Debug, Deserialize)]
enum E {
    Unit,
    New(i64),
    Tup(i64, i64),
    St { x: i64 },
}

#[derive(Debug, Deserialize)]
enum ES {
    Name(String),
}

type MM = BTreeMap<String, BTreeMap<String, i64>>;

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn kind_name(e: &DeError) -> &'static str {
    match e {
        DeError::Yaml(_) => "Yaml",
        _ => match e.kind() {
            Some(DataKind::TypeMismatch { .. }) => "TypeMismatch",
            Some(DataKind::InvalidValue { .. }) => "InvalidValue",
            Some(DataKind::InvalidLength { .. }) => "InvalidLength",
            Some(DataKind::MissingField { .. }) => "MissingField",
            Some(DataKind::DuplicateField { .. }) => "DuplicateField",
            Some(DataKind::UnknownField { .. }) => "UnknownField",
            Some(DataKind::UnknownVariant { .. }) => "UnknownVariant",
            Some(DataKind::Unsupported { .. }) => "Unsupported",
            Some(DataKind::ReservedKey) => "ReservedKey",
            Some(DataKind::Limit(_)) => "Limit",
            Some(DataKind::Custom) => "Custom",
            _ => "Other",
        },
    }
}

fn run<T: serde::de::DeserializeOwned + std::fmt::Debug>(text: &str) -> Result<String, DeError> {
    from_str::<T>(text).map(|v| format!("{v:?}"))
}

fn dispatch(ty: &str, text: &str) -> Result<String, DeError> {
    match ty {
        "bool" => run::<bool>(text),
        "i64" => run::<i64>(text),
        "u64" => run::<u64>(text),
        "i8" => run::<i8>(text),
        "i32" => run::<i32>(text),
        "i128" => run::<i128>(text),
        "u8" => run::<u8>(text),
        "u16" => run::<u16>(text),
        "u32" => run::<u32>(text),
        "u128" => run::<u128>(text),
        "f64" => run::<f64>(text),
        "f32" => run::<f32>(text),
        "char" => run::<char>(text),
        "String" => run::<String>(text),
        "Option<String>" => run::<Option<String>>(text),
        "Option<i64>" => run::<Option<i64>>(text),
        "()" => run::<()>(text),
        "UnitS" => run::<UnitS>(text),
        "NewS" => run::<NewS>(text),
        "TupS" => run::<TupS>(text),
        "Bytes" => run::<Bytes>(text),
        "Vec<i64>" => run::<Vec<i64>>(text),
        "Vec<String>" => run::<Vec<String>>(text),
        "Vec<u8>" => run::<Vec<u8>>(text),
        "(i64, String)" => run::<(i64, String)>(text),
        "(i64, i64)" => run::<(i64, i64)>(text),
        "BTreeMap<String, i64>" => run::<BTreeMap<String, i64>>(text),
        "BTreeMap<i64, String>" => run::<BTreeMap<i64, String>>(text),
        "BTreeMap<Vec<i64>, String>" => run::<BTreeMap<Vec<i64>, String>>(text),
        "BTreeMap<String, Vec<i64>>" => run::<BTreeMap<String, Vec<i64>>>(text),
        "MM" => run::<MM>(text),
        "S" => run::<S>(text),
        "Deny" => run::<Deny>(text),
        "Dflt" => run::<Dflt>(text),
        "Ren" => run::<Ren>(text),
        "Ali" => run::<Ali>(text),
        "OptS" => run::<OptS>(text),
        "Skip" => run::<Skip>(text),
        "E" => run::<E>(text),
        "ES" => run::<ES>(text),
        other => panic!("unknown target type {other}"),
    }
}

#[test]
fn hint_vectors() {
    let data = include_str!("data/yaml/serde/hints.tsv");
    let mut rows = 0usize;
    let mut failures = Vec::new();
    for line in data
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let line = line.trim_end_matches('\r');
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 4, "row shape: {line}");
        let (name, ty, input, want) = (cols[0], cols[1], unescape(cols[2]), cols[3]);
        rows += 1;
        let got = match dispatch(ty, &input) {
            Ok(r) => format!("ok:{r}"),
            Err(e) => format!("err:{}", kind_name(&e)),
        };
        if got != want {
            failures.push(format!("{name} [{ty}]: want {want}, got {got}"));
        }
    }
    assert!(rows >= 80, "at least 80 rows, got {rows}");
    assert!(
        failures.is_empty(),
        "{} of {rows} rows failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

// ---- Representations of R313 ----

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "kind")]
enum Internal {
    A { x: i64 },
    B { y: bool },
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(tag = "t", content = "c")]
enum Adjacent {
    Num(i64),
    Pair(i64, i64),
    Unit,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(untagged)]
enum Untagged {
    Int(i64),
    List(Vec<i64>),
    Named { name: String },
}

#[derive(Debug, PartialEq, Deserialize)]
struct Inner {
    x: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Flat {
    id: i64,
    #[serde(flatten)]
    rest: Inner,
}

#[derive(Debug, PartialEq, Deserialize)]
struct FlatStr {
    id: i64,
    #[serde(flatten)]
    rest: BTreeMap<String, String>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct FlatValue {
    #[serde(flatten)]
    rest: BTreeMap<String, Value>,
}

#[test]
fn internally_tagged() {
    assert_eq!(
        from_str::<Internal>("kind: A\nx: 3\n").unwrap(),
        Internal::A { x: 3 }
    );
    assert_eq!(
        from_str::<Internal>("{kind: B, y: true}").unwrap(),
        Internal::B { y: true }
    );
    assert!(from_str::<Internal>("kind: C\n").is_err());
}

#[test]
fn adjacently_tagged() {
    assert_eq!(
        from_str::<Adjacent>("t: Num\nc: 4\n").unwrap(),
        Adjacent::Num(4)
    );
    assert_eq!(
        from_str::<Adjacent>("t: Pair\nc: [1, 2]\n").unwrap(),
        Adjacent::Pair(1, 2)
    );
    assert_eq!(from_str::<Adjacent>("t: Unit\n").unwrap(), Adjacent::Unit);
}

#[test]
fn untagged() {
    assert_eq!(from_str::<Untagged>("5").unwrap(), Untagged::Int(5));
    assert_eq!(
        from_str::<Untagged>("[1, 2]").unwrap(),
        Untagged::List(vec![1, 2])
    );
    assert_eq!(
        from_str::<Untagged>("name: n\n").unwrap(),
        Untagged::Named {
            name: "n".to_owned()
        }
    );
    assert!(from_str::<Untagged>("true").is_err());
}

#[test]
fn flatten() {
    assert_eq!(
        from_str::<Flat>("id: 1\nx: 2\n").unwrap(),
        Flat {
            id: 1,
            rest: Inner { x: 2 }
        }
    );
    let f: FlatValue = from_str("a: 1\nb: [x]\n").unwrap();
    assert_eq!(f.rest.len(), 2);
    assert_eq!(f.rest.get("a"), Some(&Value::from(1_i64)));
}

/// Documented limitation (R313): serde's buffering types plain scalars by the core schema,
/// so a flattened or untagged `String` written as `1.10` receives a float and fails.
#[test]
fn buffered_string_from_float_text_fails() {
    assert!(from_str::<FlatStr>("id: 1\nv: 1.10\n").is_err());
    assert_eq!(
        from_str::<FlatStr>("id: 1\nv: abc\n")
            .unwrap()
            .rest
            .get("v")
            .map(String::as_str),
        Some("abc")
    );
    #[derive(Debug, Deserialize)]
    #[serde(untagged)]
    enum U {
        #[allow(dead_code, reason = "constructed by serde only")]
        Text(String),
    }
    assert!(from_str::<U>("1.10").is_err());
    assert!(from_str::<U>("abc").is_ok());
    // The concrete type reads the same text as a string.
    assert_eq!(from_str::<String>("1.10").unwrap(), "1.10");
}

#[derive(Debug, PartialEq, Deserialize)]
enum Wrapper {
    Inner(Newtype),
}

#[derive(Debug, PartialEq, Deserialize)]
struct Newtype(String);

#[test]
fn newtype_and_nested_enum() {
    assert_eq!(
        from_str::<Wrapper>("Inner: x\n").unwrap(),
        Wrapper::Inner(Newtype("x".to_owned()))
    );
    assert_eq!(
        from_str::<Wrapper>("!Inner x").unwrap(),
        Wrapper::Inner(Newtype("x".to_owned()))
    );
}

#[test]
fn deny_unknown_fields_error_has_location() {
    #[derive(Debug, Deserialize)]
    struct Outer {
        #[allow(dead_code, reason = "read by serde only")]
        inner: Deny,
    }
    let e = from_str::<Outer>("inner:\n  a: 1\n  zz: 2\n").unwrap_err();
    assert!(matches!(e.kind(), Some(DataKind::UnknownField { .. })));
    assert!(e.location().is_some());
}

// ---- Multi-document ----

#[test]
fn from_str_all_reads_every_document() {
    let docs: Vec<i64> = from_str_all("1\n---\n2\n---\n3\n", &Options::new()).unwrap();
    assert_eq!(docs, vec![1, 2, 3]);
    let none: Vec<i64> = from_str_all("", &Options::new()).unwrap();
    assert!(none.is_empty());
}

// ---- Job-configuration examples ----

#[derive(Debug, PartialEq, Deserialize)]
struct Rule {
    #[serde(rename = "if")]
    cond: Option<String>,
    #[serde(default)]
    when: Option<String>,
    #[serde(default)]
    allow_failure: bool,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Job {
    stage: String,
    #[serde(default)]
    script: Vec<String>,
    #[serde(default)]
    rules: Vec<Rule>,
    #[serde(default)]
    needs: Vec<Need>,
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(untagged)]
enum Need {
    Name(String),
    Full {
        job: String,
        #[serde(default)]
        artifacts: bool,
    },
}

const GITLAB: &str = "\
.base: &base
  stage: test
  script:
    - cargo test
    - cargo clippy

build:
  <<: *base
  stage: build
  rules:
    - if: '$CI_COMMIT_BRANCH == \"dev\"'
      when: always
    - when: never
      allow_failure: true

test:
  <<: *base
  needs:
    - build
    - job: lint
      artifacts: true
";

fn jobs() -> BTreeMap<String, Job> {
    let mut all: BTreeMap<String, Job> = from_str(GITLAB).unwrap();
    all.remove(".base");
    all
}

#[test]
fn gitlab_shaped_jobs() {
    let jobs = jobs();
    let build = jobs.get("build").unwrap();
    assert_eq!(build.stage, "build");
    assert_eq!(build.script, vec!["cargo test", "cargo clippy"]);
    assert_eq!(build.rules.len(), 2);
    assert_eq!(
        build.rules[0].cond.as_deref(),
        Some("$CI_COMMIT_BRANCH == \"dev\"")
    );
    assert!(build.rules[1].allow_failure);
    let test = jobs.get("test").unwrap();
    assert_eq!(test.stage, "test");
    assert_eq!(
        test.needs,
        vec![
            Need::Name("build".to_owned()),
            Need::Full {
                job: "lint".to_owned(),
                artifacts: true
            }
        ]
    );
}

// ---- Origin equivalence ----

#[test]
fn from_value_matches_from_str() {
    for text in ["a: 1\nb: x\n", "{a: 2, b: y}", "a: &x 3\nb: z\n"] {
        let from_text: S = from_str(text).unwrap();
        let from_val: S = from_value(&pv(text)).unwrap();
        assert_eq!(format!("{from_text:?}"), format!("{from_val:?}"));
    }
    let a: BTreeMap<String, Job> = from_str(GITLAB).unwrap();
    let b: BTreeMap<String, Job> = from_value(&pv(GITLAB)).unwrap();
    assert_eq!(a, b);
    let e1: E = from_str("New: 5\n").unwrap();
    let e2: E = from_value(&pv("New: 5\n")).unwrap();
    assert_eq!(format!("{e1:?}"), format!("{e2:?}"));
}

#[test]
fn from_value_strictness() {
    // Value origin keeps no text: a number is never a string and an integer never a float.
    assert!(from_value::<String>(&pv("1.10")).is_err());
    assert!(from_value::<f64>(&pv("5")).is_err());
    assert!((from_str::<f64>("5").unwrap() - 5.0).abs() < f64::EPSILON);
}
