//! Wire mapping of the typed layer: every case of `tests/data/bson_typed.txt` is a derived Rust type
//! that must serialize to the stored bytes (`to_vec`) and tree (`to_value`) and read back through
//! both read paths (`from_slice`, borrowing; `from_document` over `decode`, tree). Cross-format
//! checks use `serde_json` with literal strings only.
#![cfg(feature = "bson-serde")]

mod bson_support;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Debug;

use bson_support::from_hex;
use pawells_core::bson::{
    BsonDocument, BsonValue, DateTime, Limits, decode, from_document, from_slice, to_value, to_vec,
};
use serde::{Deserialize, Serialize};

const TYPED: &str = include_str!("data/bson_typed.txt");

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Scalars {
    s: String,
    n: i32,
    flag: bool,
    f: f64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct ZA {
    z: i64,
    a: i64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct OptA {
    a: Option<i32>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Skip {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    a: Option<i32>,
    b: i64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
enum E {
    A,
    N(i64),
    T(i64, i64),
    S { x: i64 },
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct K {
    k: E,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Tup {
    t: (i64, String),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct PlainVec {
    v: Vec<u8>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct WithBytes {
    #[serde(with = "pawells_core::bson::bytes")]
    v: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Dt {
    d: DateTime,
}

impl PartialEq for Dt {
    fn eq(&self, other: &Self) -> bool {
        self.d == other.d
    }
}

impl Debug for Dt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dt({})", self.d.millis())
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct A64 {
    a: i64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct AU64 {
    a: u64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct BMap {
    m: BTreeMap<String, i64>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct HMap {
    m: HashMap<String, i64>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Inner {
    inner: bool,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Outer {
    outer: Inner,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Ch {
    c: char,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Unit;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct HasUnit {
    u: Unit,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct W(i64);

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct HasW {
    w: W,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct R {
    a: i64,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Flat {
    z: i64,
    #[serde(flatten)]
    rest: R,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Embedded {
    v: BsonValue,
}

fn borrowed_bytes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<&'de [u8], D::Error> {
    <&'de [u8]>::deserialize(d)
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Borrowed<'a> {
    #[serde(borrow)]
    s: &'a str,
    #[serde(
        serialize_with = "pawells_core::bson::bytes::serialize",
        deserialize_with = "borrowed_bytes"
    )]
    b: &'a [u8],
    #[serde(borrow)]
    c: Cow<'a, str>,
}

/// Loads the stored vectors and records the cases that ran.
struct Runner {
    entries: Vec<(String, Vec<u8>)>,
    done: RefCell<Vec<String>>,
    limits: Limits,
}

impl Runner {
    fn new() -> Self {
        let entries = TYPED
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| {
                let parts: Vec<&str> = l.splitn(3, " | ").collect();
                assert_eq!(parts.len(), 3, "line shape: {l}");
                (parts[0].to_owned(), from_hex(parts[2].trim()))
            })
            .collect();
        Self {
            entries,
            done: RefCell::new(Vec::new()),
            limits: Limits::default(),
        }
    }

    fn bytes(&self, name: &str) -> &[u8] {
        &self
            .entries
            .iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("no vector {name}"))
            .1
    }

    /// Runs one catalogue case through all four entry points.
    fn case<'a, T>(&'a self, name: &str, value: &T)
    where
        T: Serialize + Deserialize<'a> + PartialEq + Debug,
    {
        let bytes = self.bytes(name);
        let stored = decode(bytes, &self.limits).unwrap_or_else(|e| panic!("{name}: {e}"));
        let tree = BsonValue::Document(stored.clone());

        assert_eq!(
            to_vec(value, &self.limits).unwrap(),
            bytes,
            "{name}: to_vec"
        );
        assert_eq!(
            to_value(value, &self.limits).unwrap(),
            tree,
            "{name}: to_value"
        );

        let borrowed: T = from_slice(bytes, &self.limits).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(&borrowed, value, "{name}: from_slice");

        // The tree path borrows the decoded document; leak it so the borrow lives for `'a`.
        let doc: &'a BsonDocument = Box::leak(Box::new(stored));
        let from_tree: T =
            from_document(doc, &self.limits).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(&from_tree, value, "{name}: from_document");

        self.done.borrow_mut().push(name.to_owned());
    }
}

#[test]
fn every_catalogue_case_maps_to_its_stored_bytes_and_tree() {
    let r = Runner::new();

    r.case(
        "struct_scalars",
        &Scalars {
            s: "hi".into(),
            n: 7,
            flag: true,
            f: 1.5,
        },
    );
    r.case("struct_field_order", &ZA { z: 1, a: 2 });
    r.case("option_none", &OptA { a: None });
    r.case("option_some", &OptA { a: Some(5) });
    r.case("skip_none", &Skip { a: None, b: 1 });
    r.case("unit_variant", &K { k: E::A });
    r.case("newtype_variant", &K { k: E::N(3) });
    r.case("tuple_variant", &K { k: E::T(1, 2) });
    r.case("struct_variant", &K { k: E::S { x: 1 } });
    r.case("tuple_field", &Tup { t: (1, "a".into()) });
    r.case("vec_u8_is_array", &PlainVec { v: vec![1, 2] });
    r.case("bytes_with_is_binary", &WithBytes { v: vec![1, 2] });
    r.case(
        "datetime",
        &Dt {
            d: DateTime::from_millis(1_700_000_000_000),
        },
    );
    r.case("int_small_is_int32", &A64 { a: 1 });
    r.case("int_above_i32_is_int64", &A64 { a: 4_294_967_296 });
    r.case("u64_i64_max", &AU64 { a: i64::MAX as u64 });
    r.case(
        "btreemap",
        &BMap {
            m: BTreeMap::from([("x".to_owned(), 1), ("y".to_owned(), 2)]),
        },
    );
    r.case(
        "hashmap_same_bytes_as_btreemap",
        &HMap {
            m: HashMap::from([("y".to_owned(), 2), ("x".to_owned(), 1)]),
        },
    );
    r.case(
        "nested_struct",
        &Outer {
            outer: Inner { inner: true },
        },
    );
    r.case("char", &Ch { c: '\u{e9}' });
    r.case("unit_struct_is_null", &HasUnit { u: Unit });
    r.case("newtype_struct_transparent", &HasW { w: W(9) });
    r.case(
        "flatten_merged_sorted",
        &Flat {
            z: 1,
            rest: R { a: 2 },
        },
    );
    r.case(
        "embedded_bsonvalue",
        &Embedded {
            v: BsonValue::Array(vec![BsonValue::Null, BsonValue::Bool(true)]),
        },
    );
    r.case(
        "borrowed_str_and_bytes",
        &Borrowed {
            s: "hi",
            b: &[1, 2],
            c: Cow::Borrowed("x"),
        },
    );

    let done = r.done.borrow();
    let mut ran: Vec<&str> = done.iter().map(String::as_str).collect();
    let mut stored: Vec<&str> = r.entries.iter().map(|(n, _)| n.as_str()).collect();
    ran.sort_unstable();
    stored.sort_unstable();
    assert_eq!(ran, stored, "cases executed equal the typed.txt lines");
}

#[test]
fn borrowed_case_borrows_from_the_input() {
    let r = Runner::new();
    let bytes = r.bytes("borrowed_str_and_bytes");
    let got: Borrowed<'_> = from_slice(bytes, &r.limits).unwrap();
    let range = bytes.as_ptr_range();
    assert!(range.contains(&got.s.as_ptr()));
    assert!(range.contains(&got.b.as_ptr()));
    assert!(matches!(got.c, Cow::Borrowed(_)));
}

#[test]
fn json_datetime_marker_round_trips_with_literals() {
    let value = BsonValue::DateTime(1_700_000_000_000);
    let json = serde_json::to_string(&value).unwrap();
    assert_eq!(json, r#"{"$date":1700000000000}"#);
    let back: BsonValue = serde_json::from_str(r#"{"$date":1700000000000}"#).unwrap();
    assert_eq!(back, value);

    let dt = DateTime::from_millis(5);
    assert_eq!(serde_json::to_string(&dt).unwrap(), r#"{"$date":5}"#);
    let back: DateTime = serde_json::from_str(r#"{"$date":5}"#).unwrap();
    assert_eq!(back, dt);
}

#[test]
fn json_plain_vec_u8_is_an_array() {
    let json = serde_json::to_string(&PlainVec { v: vec![1, 2] }).unwrap();
    assert_eq!(json, r#"{"v":[1,2]}"#);
    let back: PlainVec = serde_json::from_str(r#"{"v":[1,2]}"#).unwrap();
    assert_eq!(back, PlainVec { v: vec![1, 2] });
    let tree: BsonValue = serde_json::from_str("[1,2]").unwrap();
    assert_eq!(
        tree,
        BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)])
    );
}
