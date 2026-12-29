//! Every `BsonError` variant is produced, and none carries a key or value.
//!
//! A unit test rather than an integration test because it checks the produced
//! variants against [`crate::bson::error::variant_names`], a `cfg(test)` list built
//! on an exhaustive match: a new variant fails to compile until it is listed,
//! then fails this test until some path here produces it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::de::{self, DeserializeOwned, IgnoredAny, MapAccess, Unexpected, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer, ser};

use crate::bson::error::variant_names;
use crate::bson::{
    BsonDocument, BsonError, BsonValue, DateTime, Limits, PathSet, encode, from_document,
    from_slice, to_value,
};

const VECTORS: &str = include_str!("../../../tests/data/bson_vectors.txt");
const SENTINEL_KEY: &str = "SENTINEL_KEY_9137";
const SENTINEL_VALUE: &str = "SENTINEL_VALUE_4471";

fn lim() -> Limits {
    Limits::default()
}

fn from_hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn variant_name(error: &BsonError) -> String {
    format!("{error:?}")
        .split([' ', '{', '('])
        .next()
        .unwrap()
        .to_owned()
}

fn doc1(key: &str, value: BsonValue) -> BsonDocument {
    BsonDocument::new().with_field(key, value).unwrap()
}

fn int(n: i64) -> BsonValue {
    BsonValue::Int(n)
}

fn three_fields() -> BsonDocument {
    doc1("a", int(1))
        .with_field("b", int(2))
        .unwrap()
        .with_field("c", int(3))
        .unwrap()
}

/// Runs `T` over the encoded bytes (borrowing path) and over the tree.
fn both<T: DeserializeOwned>(
    document: &BsonDocument,
) -> (Result<T, BsonError>, Result<T, BsonError>) {
    let bytes = encode(document, &lim()).unwrap();
    (from_slice(&bytes, &lim()), from_document(document, &lim()))
}

#[derive(Serialize)]
struct Num<T> {
    a: T,
}

#[derive(Serialize)]
struct Flat {
    a: i64,
    #[serde(flatten)]
    rest: BTreeMap<String, i64>,
}

/// Reads one entry of a document and returns, leaving the rest unconsumed.
#[derive(Debug)]
struct Partial;

impl<'de> Deserialize<'de> for Partial {
    fn deserialize<De: Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Partial;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a document")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Partial, A::Error> {
                let _ = map.next_entry::<IgnoredAny, IgnoredAny>()?;
                Ok(Partial)
            }
        }
        d.deserialize_map(V)
    }
}

/// Fails deserialization through `custom` with the sentinel value.
#[derive(Debug)]
struct Boom;

impl<'de> Deserialize<'de> for Boom {
    fn deserialize<De: Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        let _ = IgnoredAny::deserialize(d)?;
        Err(de::Error::custom(SENTINEL_VALUE))
    }
}

/// Fails deserialization through `invalid_value` with the sentinel value.
#[derive(Debug)]
struct BadValue;

impl<'de> Deserialize<'de> for BadValue {
    fn deserialize<De: Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        let _ = IgnoredAny::deserialize(d)?;
        Err(de::Error::invalid_value(
            Unexpected::Str(SENTINEL_VALUE),
            &SENTINEL_VALUE,
        ))
    }
}

/// Fails deserialization through `invalid_length`.
#[derive(Debug)]
struct BadLength;

impl<'de> Deserialize<'de> for BadLength {
    fn deserialize<De: Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        let _ = IgnoredAny::deserialize(d)?;
        Err(de::Error::invalid_length(3, &SENTINEL_VALUE))
    }
}

/// Fails serialization through `custom` with the sentinel value.
struct BadSer;

impl Serialize for BadSer {
    fn serialize<S: Serializer>(&self, _s: S) -> Result<S::Ok, S::Error> {
        Err(ser::Error::custom(SENTINEL_VALUE))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Strict {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: i64,
}

#[derive(Debug, Deserialize)]
struct Needs {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    needed: i64,
}

#[derive(Debug, Deserialize)]
enum Kind {
    A,
    B,
}

#[derive(Debug, Deserialize)]
struct Alias {
    #[serde(alias = "b")]
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: i64,
}

#[derive(Debug, Deserialize)]
struct Holder<T> {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: T,
}

fn sentinel_doc() -> BsonDocument {
    doc1(SENTINEL_KEY, BsonValue::String(SENTINEL_VALUE.to_owned()))
}

#[test]
fn every_variant_is_exercised_and_value_free() {
    let mut errors: Vec<BsonError> = Vec::new();

    // Reads: every shape of failure, on both paths, with the same variant.
    macro_rules! both_errors {
        ($ty:ty, $doc:expr) => {{
            let document: BsonDocument = $doc;
            let (s, t) = both::<$ty>(&document);
            let s = s
                .err()
                .expect(concat!("from_slice must fail for ", stringify!($ty)));
            let t = t
                .err()
                .expect(concat!("from_document must fail for ", stringify!($ty)));
            assert_eq!(variant_name(&s), variant_name(&t));
            errors.extend([s, t]);
        }};
    }

    let sentinel_string = || BsonValue::String(SENTINEL_VALUE.to_owned());
    both_errors!(Boom, sentinel_doc());
    both_errors!(BadValue, sentinel_doc());
    both_errors!(BadLength, sentinel_doc());
    both_errors!(Strict, sentinel_doc());
    both_errors!(Needs, sentinel_doc());
    both_errors!(Holder<Kind>, doc1("a", sentinel_string()));
    both_errors!(
        Holder<Kind>,
        doc1(
            "a",
            BsonValue::Document(doc1(SENTINEL_KEY, BsonValue::Null))
        )
    );
    both_errors!(Holder<u32>, doc1("a", sentinel_string()));
    both_errors!(
        Holder<(i64, i64)>,
        doc1("a", BsonValue::Array(vec![int(1)]))
    );
    both_errors!(Holder<char>, doc1("a", sentinel_string()));
    both_errors!(Alias, doc1("a", int(1)).with_field("b", int(2)).unwrap());
    both_errors!(Partial, three_fields());

    // Writes.
    let l = lim();
    let mut write = |result: Result<BsonValue, BsonError>| errors.push(result.unwrap_err());
    write(to_value(&BadSer, &l));
    let mut map = BTreeMap::new();
    map.insert(format!("${SENTINEL_KEY}"), SENTINEL_VALUE);
    write(to_value(&map, &l));
    let mut wrong = BTreeMap::new();
    wrong.insert(SENTINEL_VALUE.len(), SENTINEL_VALUE);
    write(to_value(&wrong, &l));
    let mut rest = BTreeMap::new();
    rest.insert("a".to_owned(), 1_i64);
    write(to_value(&Flat { a: 1, rest }, &l));
    write(to_value(&Num { a: f64::NAN }, &l));
    write(to_value(&Num { a: u64::MAX }, &l));
    write(to_value(
        &Num { a: vec![1_i64] },
        &Limits { max_depth: 1, ..l },
    ));
    write(to_value(
        &three_fields(),
        &Limits {
            max_elements: 1,
            ..l
        },
    ));

    // The core codec's byte-level errors, from the stored reject vectors.
    for line in VECTORS
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
    {
        let parts: Vec<&str> = line.splitn(3, " | ").collect();
        if parts[1].starts_with("reject:") {
            let bytes = from_hex(parts.get(2).copied().unwrap_or("").trim());
            errors.push(from_slice::<BsonValue>(&bytes, &l).unwrap_err());
        }
    }
    errors.push(
        PathSet::new()
            .insert(&format!("{SENTINEL_KEY}..x"))
            .unwrap_err(),
    );
    errors.push(
        BsonDocument::new()
            .with_field(format!("{SENTINEL_KEY}.x"), BsonValue::Null)
            .unwrap_err(),
    );

    // Nothing printed contains the sentinel key or value.
    for error in &errors {
        for text in [error.to_string(), format!("{error:?}")] {
            assert!(!text.contains(SENTINEL_KEY), "{text}");
            assert!(!text.contains(SENTINEL_VALUE), "{text}");
            assert!(!text.contains("SENTINEL"), "{text}");
        }
    }
    let date = DateTime::from_millis(1_234_567_891);
    assert!(!format!("{date:?}").contains("1234567891"));

    // Every declared variant was produced, and nothing else.
    let produced: BTreeSet<String> = errors.iter().map(variant_name).collect();
    let declared: BTreeSet<String> = variant_names().into_iter().map(str::to_owned).collect();
    let missing: Vec<&String> = declared.difference(&produced).collect();
    assert!(missing.is_empty(), "variants never exercised: {missing:?}");
    let unknown: Vec<&String> = produced.difference(&declared).collect();
    assert!(unknown.is_empty(), "undeclared variants: {unknown:?}");
}
