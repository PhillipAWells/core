//! Stored typed vectors (`tests/data/bson_typed.txt`): every line is canonical under the core codec
//! and denotes the literal tree stored here. No serde, no feature gate.

#![cfg(feature = "bson")]

mod bson_support;

use bson_support::from_hex;
use pawells_core::bson::{BsonDocument, BsonValue, Limits, decode, encode, validate};

const TYPED: &str = include_str!("data/bson_typed.txt");
const VECTORS: &str = include_str!("data/bson_vectors.txt");

fn doc(fields: Vec<(&str, BsonValue)>) -> BsonValue {
    let mut document = BsonDocument::new();
    for (key, value) in fields {
        document.insert_field(key, value).unwrap();
    }
    BsonValue::Document(document)
}

fn int(value: i64) -> BsonValue {
    BsonValue::Int(value)
}

fn text(value: &str) -> BsonValue {
    BsonValue::String(value.to_owned())
}

fn array(items: Vec<BsonValue>) -> BsonValue {
    BsonValue::Array(items)
}

fn x_y() -> BsonValue {
    doc(vec![("m", doc(vec![("x", int(1)), ("y", int(2))]))])
}

fn a2_z1() -> BsonValue {
    doc(vec![("a", int(2)), ("z", int(1))])
}

/// The literal tree each case denotes, or `None` for an unknown case name.
fn expected(name: &str) -> Option<BsonValue> {
    Some(match name {
        "struct_scalars" => doc(vec![
            ("f", BsonValue::Double(1.5)),
            ("flag", BsonValue::Bool(true)),
            ("n", int(7)),
            ("s", text("hi")),
        ]),
        "struct_field_order" | "flatten_merged_sorted" => a2_z1(),
        "option_none" => doc(vec![("a", BsonValue::Null)]),
        "option_some" => doc(vec![("a", int(5))]),
        "skip_none" => doc(vec![("b", int(1))]),
        "unit_variant" => doc(vec![("k", text("A"))]),
        "newtype_variant" => doc(vec![("k", doc(vec![("N", int(3))]))]),
        "tuple_variant" => doc(vec![("k", doc(vec![("T", array(vec![int(1), int(2)]))]))]),
        "struct_variant" => doc(vec![("k", doc(vec![("S", doc(vec![("x", int(1))]))]))]),
        "tuple_field" => doc(vec![("t", array(vec![int(1), text("a")]))]),
        "vec_u8_is_array" => doc(vec![("v", array(vec![int(1), int(2)]))]),
        "bytes_with_is_binary" => doc(vec![("v", BsonValue::Binary(vec![1, 2]))]),
        "datetime" => doc(vec![("d", BsonValue::DateTime(1_700_000_000_000))]),
        "int_small_is_int32" => doc(vec![("a", int(1))]),
        "int_above_i32_is_int64" => doc(vec![("a", int(4_294_967_296))]),
        "u64_i64_max" => doc(vec![("a", int(i64::MAX))]),
        "btreemap" | "hashmap_same_bytes_as_btreemap" => x_y(),
        "nested_struct" => doc(vec![("outer", doc(vec![("inner", BsonValue::Bool(true))]))]),
        "char" => doc(vec![("c", text("é"))]),
        "unit_struct_is_null" => doc(vec![("u", BsonValue::Null)]),
        "newtype_struct_transparent" => doc(vec![("w", int(9))]),
        "embedded_bsonvalue" => doc(vec![(
            "v",
            array(vec![BsonValue::Null, BsonValue::Bool(true)]),
        )]),
        "borrowed_str_and_bytes" => doc(vec![
            ("b", BsonValue::Binary(vec![1, 2])),
            ("c", text("x")),
            ("s", text("hi")),
        ]),
        _ => return None,
    })
}

fn lines(source: &str) -> impl Iterator<Item = Vec<&str>> {
    source
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| l.splitn(3, " | ").collect())
}

#[test]
fn every_typed_vector_is_canonical_and_denotes_its_tree() {
    let limits = Limits::default();
    let mut seen = Vec::new();
    for parts in lines(TYPED) {
        assert_eq!(parts.len(), 3, "line shape: {parts:?}");
        let (name, hex) = (parts[0], parts[2].trim());
        let bytes = from_hex(hex);
        assert!(validate(&bytes, &limits).is_ok(), "{name}");
        let document = decode(&bytes, &limits).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(encode(&document, &limits).unwrap(), bytes, "{name}");
        let tree = expected(name).unwrap_or_else(|| panic!("unknown case {name}"));
        assert_eq!(BsonValue::Document(document), tree, "{name}");
        assert!(!seen.contains(&name), "duplicate case {name}");
        seen.push(name);
    }
    assert_eq!(seen.len(), 25, "catalogue size");
}

#[test]
fn every_literal_tree_has_a_line() {
    let names: Vec<&str> = lines(TYPED).map(|p| p[0]).collect();
    for name in names.iter().copied() {
        assert!(expected(name).is_some(), "{name}");
    }
    for name in ["struct_scalars", "datetime", "borrowed_str_and_bytes"] {
        assert!(names.contains(&name), "{name}");
    }
}

#[test]
fn datetime_case_equals_the_datetime_vector() {
    let hex_of = |source: &str, name: &str| {
        lines(source)
            .find(|p| p[0] == name)
            .map(|p| p[2].trim().to_owned())
            .unwrap()
    };
    assert_eq!(hex_of(TYPED, "datetime"), hex_of(VECTORS, "datetime"));
}

#[test]
fn map_cases_share_bytes() {
    let hex = |name: &str| lines(TYPED).find(|p| p[0] == name).map(|p| p[2]).unwrap();
    assert_eq!(hex("btreemap"), hex("hashmap_same_bytes_as_btreemap"));
    assert_eq!(hex("struct_field_order"), hex("flatten_merged_sorted"));
}
