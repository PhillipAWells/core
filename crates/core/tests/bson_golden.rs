//! Stored golden vectors (`tests/data/bson_vectors.txt`), usable by any codec.

#![cfg(feature = "bson")]

mod bson_support;

use bson_support::from_hex;
use pawells_core::bson::{BsonValue, Limits, decode, encode, validate};

const VECTORS: &str = include_str!("data/bson_vectors.txt");

fn variant(error: &impl std::fmt::Debug) -> String {
    let text = format!("{error:?}");
    text.split([' ', '{']).next().unwrap().to_owned()
}

#[test]
fn every_vector_behaves_as_stored() {
    let limits = Limits::default();
    let mut seen = 0;
    for line in VECTORS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let parts: Vec<&str> = line.splitn(3, " | ").collect();
        let (name, expectation, hex) = (parts[0], parts[1], parts.get(2).copied().unwrap_or(""));
        let bytes = from_hex(hex.trim());
        match expectation.strip_prefix("reject:") {
            None => {
                assert_eq!(expectation, "accept", "{name}");
                assert!(validate(&bytes, &limits).is_ok(), "{name}");
                let document = decode(&bytes, &limits).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(encode(&document, &limits).unwrap(), bytes, "{name}");
            }
            Some(kind) => {
                let error = decode(&bytes, &limits).expect_err(name);
                assert_eq!(variant(&error), kind, "{name}");
                assert_eq!(validate(&bytes, &limits).unwrap_err(), error, "{name}");
            }
        }
        seen += 1;
    }
    assert!(seen > 50);
}

#[test]
fn accepted_vectors_decode_to_the_expected_values() {
    let limits = Limits::default();
    let value = |name: &str, field: &str| {
        let line = VECTORS
            .lines()
            .find(|l| l.starts_with(&format!("{name} | ")))
            .unwrap();
        let bytes = from_hex(line.rsplit(" | ").next().unwrap());
        decode(&bytes, &limits).unwrap().get(field).cloned()
    };
    assert_eq!(value("int32", "a"), Some(BsonValue::Int(1)));
    assert_eq!(
        value("int32_min", "a"),
        Some(BsonValue::Int(i64::from(i32::MIN)))
    );
    assert_eq!(
        value("int64_above_int32", "a"),
        Some(BsonValue::Int(1 << 31))
    );
    assert_eq!(value("double", "d"), Some(BsonValue::Double(1.5)));
    assert_eq!(
        value("double_negative_zero", "d"),
        Some(BsonValue::Double(-0.0))
    );
    assert_ne!(
        value("double_negative_zero", "d"),
        Some(BsonValue::Double(0.0))
    );
    assert_eq!(value("string", "s"), Some(BsonValue::String("hi".into())));
    assert_eq!(value("binary", "b"), Some(BsonValue::Binary(vec![1, 2])));
    assert_eq!(value("bool_true", "t"), Some(BsonValue::Bool(true)));
    assert_eq!(
        value("datetime", "d"),
        Some(BsonValue::DateTime(1_700_000_000_000))
    );
    assert_eq!(value("null", "n"), Some(BsonValue::Null));
    assert_eq!(
        value("array", "a"),
        Some(BsonValue::Array(vec![
            BsonValue::Int(1),
            BsonValue::String("x".into())
        ]))
    );
}
