//! Strictness, limits and value-free errors of the typed (serde) layer, on
//! both read paths: the borrowing `from_slice` and the tree `from_document` /
//! `from_value`.
#![cfg(feature = "bson-serde")]

mod bson_support;

use std::collections::BTreeMap;
use std::fmt;

use bson_support::from_hex;
use pawells_core::bson::{
    BsonDocument, BsonError, BsonValue, DateTime, Limits, decode, encode, from_document,
    from_slice, from_value, to_document, to_value, to_vec, validate,
};
use serde::de::{self, DeserializeOwned, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

const VECTORS: &str = include_str!("data/bson_vectors.txt");

fn lim() -> Limits {
    Limits::default()
}

fn variant_name(error: &impl fmt::Debug) -> String {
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

/// The outcome of one target on the three read paths.
type Paths<T> = (
    Result<T, BsonError>,
    Result<T, BsonError>,
    Result<T, BsonError>,
);

/// Runs `T` over the encoded bytes (borrowing path), over the document
/// (`from_document`) and over the document as a value (`from_value`).
fn all_paths<T: DeserializeOwned>(document: &BsonDocument) -> Paths<T> {
    let bytes = encode(document, &lim()).unwrap();
    let value = BsonValue::Document(document.clone());
    (
        from_slice(&bytes, &lim()),
        from_document(document, &lim()),
        from_value(&value, &lim()),
    )
}

/// Every read path accepts `document` as `T` with the same result.
fn accepts<T: DeserializeOwned + fmt::Debug + PartialEq>(document: &BsonDocument) -> T {
    let (slice, tree, value) = all_paths::<T>(document);
    let slice = slice.expect("from_slice");
    assert_eq!(tree.as_ref(), Ok(&slice), "from_document");
    assert_eq!(value.as_ref(), Ok(&slice), "from_value");
    slice
}

/// Every read path rejects `document` as `T` with exactly `want`.
fn rejects<T: DeserializeOwned + fmt::Debug>(document: &BsonDocument, want: BsonError) {
    let (slice, tree, value) = all_paths::<T>(document);
    assert_eq!(slice.unwrap_err(), want, "from_slice");
    assert_eq!(tree.unwrap_err(), want, "from_document");
    assert_eq!(value.unwrap_err(), want, "from_value");
}

// ---------------------------------------------------------------- strictness

#[derive(Debug, Deserialize)]
struct F {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: f64,
}

#[derive(Debug, Deserialize)]
struct I {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: i64,
}

#[derive(Debug, Deserialize)]
struct U {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: u32,
}

#[derive(Debug, Deserialize)]
struct D {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: DateTime,
}

#[derive(Debug, Deserialize)]
struct Pair {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: (i64, i64),
}

#[derive(Debug, Deserialize)]
enum E {
    X(#[expect(dead_code, reason = "only the deserialization outcome is checked")] i64),
    Y(#[expect(dead_code, reason = "only the deserialization outcome is checked")] i64),
}

#[derive(Debug, Deserialize)]
struct WithEnum {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: E,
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

/// Reads one element of an array and returns, leaving the rest unconsumed.
#[derive(Debug)]
struct PartialSeq;

impl<'de> Deserialize<'de> for PartialSeq {
    fn deserialize<De: Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = PartialSeq;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an array")
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<PartialSeq, A::Error> {
                let _ = seq.next_element::<IgnoredAny>()?;
                Ok(PartialSeq)
            }
        }
        d.deserialize_seq(V)
    }
}

#[test]
fn matching_kinds_are_accepted() {
    let (s, t, v) = all_paths::<I>(&doc1("a", int(1)));
    assert!(s.is_ok() && t.is_ok() && v.is_ok());
    let (s, t, v) = all_paths::<F>(&doc1("a", BsonValue::Double(1.5)));
    assert!(s.is_ok() && t.is_ok() && v.is_ok());
    let (s, t, v) = all_paths::<D>(&doc1("a", BsonValue::DateTime(5)));
    assert!(s.is_ok() && t.is_ok() && v.is_ok());
}

#[test]
fn numeric_typing_is_strict_in_both_directions() {
    rejects::<F>(&doc1("a", int(1)), BsonError::TypeMismatch);
    rejects::<I>(&doc1("a", BsonValue::Double(1.0)), BsonError::TypeMismatch);
    rejects::<U>(
        &doc1("a", BsonValue::String("7".to_owned())),
        BsonError::TypeMismatch,
    );
}

#[test]
fn datetime_and_int_never_substitute() {
    rejects::<D>(&doc1("a", int(5)), BsonError::TypeMismatch);
    rejects::<I>(&doc1("a", BsonValue::DateTime(5)), BsonError::TypeMismatch);
}

#[test]
fn enum_document_needs_exactly_one_key() {
    let two = BsonValue::Document(
        BsonDocument::new()
            .with_field("X", int(1))
            .unwrap()
            .with_field("Y", int(2))
            .unwrap(),
    );
    rejects::<WithEnum>(&doc1("a", two), BsonError::InvalidLength);
    let none = BsonValue::Document(BsonDocument::new());
    rejects::<WithEnum>(&doc1("a", none), BsonError::InvalidLength);
}

#[test]
fn tuple_of_the_wrong_length_is_rejected() {
    let three = BsonValue::Array(vec![int(1), int(2), int(3)]);
    rejects::<Pair>(&doc1("a", three), BsonError::InvalidLength);
    let one = BsonValue::Array(vec![int(1)]);
    rejects::<Pair>(&doc1("a", one), BsonError::InvalidLength);
    let two = BsonValue::Array(vec![int(1), int(2)]);
    let (s, t, v) = all_paths::<Pair>(&doc1("a", two));
    assert!(s.is_ok() && t.is_ok() && v.is_ok());
}

#[test]
fn entries_a_visitor_left_are_an_error() {
    let two = BsonDocument::new()
        .with_field("a", int(1))
        .unwrap()
        .with_field("b", int(2))
        .unwrap();
    rejects::<Partial>(&two, BsonError::InvalidLength);
    let nested = doc1("a", BsonValue::Array(vec![int(1), int(2)]));
    #[derive(Debug, Deserialize)]
    struct Holder {
        #[expect(dead_code, reason = "only the deserialization outcome is checked")]
        a: PartialSeq,
    }
    rejects::<Holder>(&nested, BsonError::InvalidLength);
}

#[test]
fn document_target_required_for_other_shapes() {
    // A scalar target given a document root is a type mismatch on both paths.
    let document = doc1("a", int(1));
    let bytes = encode(&document, &lim()).unwrap();
    assert_eq!(
        from_slice::<i64>(&bytes, &lim()).unwrap_err(),
        BsonError::TypeMismatch
    );
    assert_eq!(
        from_value::<i64>(&BsonValue::Document(document), &lim()).unwrap_err(),
        BsonError::TypeMismatch
    );
}

// ------------------------------------------------------ unsupported serialize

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

#[derive(Serialize)]
struct Renamed1 {
    #[serde(rename = "$x")]
    a: i64,
}

#[derive(Serialize)]
struct Renamed2 {
    #[serde(rename = "")]
    a: i64,
}

#[derive(Serialize)]
struct Renamed3 {
    #[serde(rename = "a.b")]
    a: i64,
}

#[test]
fn unrepresentable_integers_are_conversion_errors() {
    let l = lim();
    let big = Num { a: u64::MAX };
    assert!(matches!(
        to_value(&big, &l),
        Err(BsonError::Conversion { .. })
    ));
    assert!(matches!(
        to_vec(&big, &l),
        Err(BsonError::Conversion { .. })
    ));
    let wide = Num { a: i128::MAX };
    assert!(matches!(
        to_value(&wide, &l),
        Err(BsonError::Conversion { .. })
    ));
    let wide = Num { a: u128::MAX };
    assert!(matches!(
        to_value(&wide, &l),
        Err(BsonError::Conversion { .. })
    ));
    // The boundary itself is fine.
    assert!(to_value(&Num { a: i64::MAX as u64 }, &l).is_ok());
    assert!(
        to_value(
            &Num {
                a: i64::MIN as i128
            },
            &l
        )
        .is_ok()
    );
}

#[test]
fn non_string_map_keys_are_conversion_errors() {
    let mut map = BTreeMap::new();
    map.insert(1_i32, 1_i32);
    assert!(matches!(
        to_value(&map, &lim()),
        Err(BsonError::Conversion { .. })
    ));
}

#[test]
fn non_finite_doubles_are_rejected() {
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            to_value(&Num { a: value }, &lim()).unwrap_err(),
            BsonError::InvalidValue { offset: None }
        );
    }
    assert_eq!(
        to_value(&Num { a: f32::NAN }, &lim()).unwrap_err(),
        BsonError::InvalidValue { offset: None }
    );
}

#[test]
fn root_must_be_a_document() {
    let l = lim();
    for result in [
        to_document(&7_i64, &l).map(|_| ()),
        to_document(&vec![1_i64], &l).map(|_| ()),
        to_vec(&"text", &l).map(|_| ()),
        to_vec(&(), &l).map(|_| ()),
    ] {
        assert!(matches!(result, Err(BsonError::Conversion { .. })));
    }
}

#[test]
fn flatten_duplicates_are_rejected() {
    let mut rest = BTreeMap::new();
    rest.insert("a".to_owned(), 2_i64);
    assert_eq!(
        to_value(&Flat { a: 1, rest }, &lim()).unwrap_err(),
        BsonError::DuplicateKey { offset: None }
    );
}

#[test]
fn invalid_keys_are_rejected() {
    let l = lim();
    let invalid = BsonError::InvalidKey { offset: None };
    assert_eq!(to_value(&Renamed1 { a: 1 }, &l).unwrap_err(), invalid);
    assert_eq!(to_value(&Renamed2 { a: 1 }, &l).unwrap_err(), invalid);
    assert_eq!(to_value(&Renamed3 { a: 1 }, &l).unwrap_err(), invalid);
    for key in [
        "$x".to_owned(),
        String::new(),
        "a.b".to_owned(),
        "a\0b".to_owned(),
        "a".repeat(257),
    ] {
        let mut map = BTreeMap::new();
        map.insert(key, 1_i64);
        assert_eq!(to_value(&map, &l).unwrap_err(), invalid);
        assert_eq!(to_vec(&map, &l).unwrap_err(), invalid);
    }
    let mut ok = BTreeMap::new();
    ok.insert("a".repeat(256), 1_i64);
    assert!(to_value(&ok, &l).is_ok());
}

// -------------------------------------------------------------------- limits

/// `{"a": [[...[null]...]]}` with `levels` arrays below the root document.
fn nested(levels: usize) -> BsonValue {
    let mut inner = BsonValue::Null;
    for _ in 0..levels {
        inner = BsonValue::Array(vec![inner]);
    }
    BsonValue::Document(doc1("a", inner))
}

fn deep_limits() -> Limits {
    Limits::default().with_max_depth(128)
}

fn nested_bytes(levels: usize) -> Vec<u8> {
    match nested(levels) {
        BsonValue::Document(document) => encode(&document, &deep_limits()).unwrap(),
        _ => unreachable!(),
    }
}

#[test]
fn depth_boundary_on_every_path() {
    let l = lim();
    // The root document is level 1: 31 arrays below it make level 32.
    let ok = nested(31);
    let too_deep = nested(32);

    // Write side.
    assert!(to_value(&ok, &l).is_ok());
    assert_eq!(
        to_value(&too_deep, &l).unwrap_err(),
        BsonError::DepthExceeded { offset: None }
    );

    // Tree read side.
    assert_eq!(from_value::<BsonValue>(&ok, &l).unwrap(), ok);
    assert_eq!(
        from_value::<BsonValue>(&too_deep, &l).unwrap_err(),
        BsonError::DepthExceeded { offset: None }
    );
    if let BsonValue::Document(document) = &too_deep {
        assert_eq!(
            from_document::<BsonValue>(document, &l).unwrap_err(),
            BsonError::DepthExceeded { offset: None }
        );
    }

    // Borrowing read side: the real offset, the same error as `decode`.
    let good_bytes = nested_bytes(31);
    assert_eq!(from_slice::<BsonValue>(&good_bytes, &l).unwrap(), ok);
    let bad_bytes = nested_bytes(32);
    let expected = decode(&bad_bytes, &l).unwrap_err();
    assert!(matches!(expected, BsonError::DepthExceeded { .. }));
    assert_eq!(
        from_slice::<BsonValue>(&bad_bytes, &l).unwrap_err(),
        expected
    );
    assert_eq!(validate(&bad_bytes, &l).unwrap_err(), expected);
    // A target that ignores the content still enforces the limit.
    assert_eq!(
        from_slice::<IgnoredAny>(&bad_bytes, &l).unwrap_err(),
        expected
    );
}

fn three_fields() -> BsonDocument {
    BsonDocument::new()
        .with_field("a", int(1))
        .unwrap()
        .with_field("b", int(2))
        .unwrap()
        .with_field("c", int(3))
        .unwrap()
}

#[test]
fn element_count_boundary_on_every_path() {
    let tight = Limits::default().with_max_elements(2);
    let exact = Limits::default().with_max_elements(3);
    let document = three_fields();
    let value = BsonValue::Document(document.clone());
    let map: BTreeMap<String, i64> = [("a", 1), ("b", 2), ("c", 3)]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect();
    let bytes = encode(&document, &lim()).unwrap();

    // Write side.
    assert!(to_value(&map, &exact).is_ok());
    assert_eq!(
        to_value(&map, &tight).unwrap_err(),
        BsonError::SizeExceeded { offset: None }
    );
    // Tree read side.
    assert!(from_value::<BTreeMap<String, i64>>(&value, &exact).is_ok());
    assert_eq!(
        from_value::<BTreeMap<String, i64>>(&value, &tight).unwrap_err(),
        BsonError::SizeExceeded { offset: None }
    );
    assert_eq!(
        from_document::<BTreeMap<String, i64>>(&document, &tight).unwrap_err(),
        BsonError::SizeExceeded { offset: None }
    );
    // Borrowing read side: same verdict as `validate`, with the real offset.
    assert!(from_slice::<BTreeMap<String, i64>>(&bytes, &exact).is_ok());
    let expected = validate(&bytes, &tight).unwrap_err();
    assert!(matches!(expected, BsonError::SizeExceeded { .. }));
    assert_eq!(
        from_slice::<BTreeMap<String, i64>>(&bytes, &tight).unwrap_err(),
        expected
    );
}

#[test]
fn byte_size_boundary_on_every_path() {
    let document = doc1("a", int(1));
    let bytes = encode(&document, &lim()).unwrap();
    assert_eq!(bytes.len(), 12);
    let exact = Limits::default().with_max_bytes(12);
    let tight = Limits::default().with_max_bytes(11);
    let mut map = BTreeMap::new();
    map.insert("a", 1_i64);

    assert_eq!(to_vec(&map, &exact).unwrap(), bytes);
    assert!(matches!(
        to_vec(&map, &tight),
        Err(BsonError::SizeExceeded { .. })
    ));

    assert!(from_slice::<BTreeMap<String, i64>>(&bytes, &exact).is_ok());
    let expected = validate(&bytes, &tight).unwrap_err();
    assert!(matches!(expected, BsonError::SizeExceeded { .. }));
    assert_eq!(
        from_slice::<BTreeMap<String, i64>>(&bytes, &tight).unwrap_err(),
        expected
    );
}

// ------------------------------------------ from_slice agrees with validate

#[test]
fn from_slice_agrees_with_validate_on_every_vector() {
    let l = lim();
    let mut seen = 0;
    for line in VECTORS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
    {
        let parts: Vec<&str> = line.splitn(3, " | ").collect();
        let (name, expectation) = (parts[0], parts[1]);
        let bytes = from_hex(parts.get(2).copied().unwrap_or("").trim());
        match expectation.strip_prefix("reject:") {
            None => {
                let document = decode(&bytes, &l).unwrap();
                let value: BsonValue = from_slice(&bytes, &l).unwrap_or_else(|e| {
                    panic!("{name}: {e}");
                });
                assert_eq!(value, BsonValue::Document(document.clone()), "{name}");
                let again: BsonDocument = from_slice(&bytes, &l).unwrap();
                assert_eq!(again, document, "{name}");
                from_slice::<IgnoredAny>(&bytes, &l).unwrap();
            }
            Some(kind) => {
                let expected = decode(&bytes, &l).unwrap_err();
                assert_eq!(variant_name(&expected), kind, "{name}");
                assert_eq!(validate(&bytes, &l).unwrap_err(), expected, "{name}");
                // Every kind of target reports the byte error, with its offset.
                assert_eq!(
                    from_slice::<BsonValue>(&bytes, &l).unwrap_err(),
                    expected,
                    "{name}"
                );
                assert_eq!(
                    from_slice::<BsonDocument>(&bytes, &l).unwrap_err(),
                    expected,
                    "{name}"
                );
                assert_eq!(
                    from_slice::<IgnoredAny>(&bytes, &l).unwrap_err(),
                    expected,
                    "{name}"
                );
                assert_eq!(
                    from_slice::<i64>(&bytes, &l).unwrap_err(),
                    expected,
                    "{name}"
                );
                assert_eq!(
                    from_slice::<BTreeMap<String, String>>(&bytes, &l).unwrap_err(),
                    expected,
                    "{name}"
                );
            }
        }
        seen += 1;
    }
    assert!(seen > 50);
}

// ------------------------------------------------------ integer type ranges

#[derive(Debug, Deserialize)]
struct Holder<T> {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: T,
}

#[test]
fn integer_narrowing_out_of_range_is_invalid_value_without_offset() {
    // serde's primitive visitors report a range error through
    // `invalid_value`; it has no byte position on either path.
    let range = BsonError::InvalidValue { offset: None };
    for value in [256, -1, i64::MAX, i64::MIN] {
        rejects::<Holder<u8>>(&doc1("a", int(value)), range);
    }
    for value in [128, -129] {
        rejects::<Holder<i8>>(&doc1("a", int(value)), range);
    }
    for value in [-1, 1 << 32] {
        rejects::<Holder<u32>>(&doc1("a", int(value)), range);
    }
    for value in [i64::from(i32::MAX) + 1, i64::from(i32::MIN) - 1] {
        rejects::<Holder<i32>>(&doc1("a", int(value)), range);
    }
    rejects::<Holder<u64>>(&doc1("a", int(-1)), range);
    rejects::<Holder<u16>>(&doc1("a", int(65_536)), range);

    // The boundaries themselves fit.
    for (value, ok) in [(255, true), (0, true)] {
        let (s, t, v) = all_paths::<Holder<u8>>(&doc1("a", int(value)));
        assert_eq!((s.is_ok(), t.is_ok(), v.is_ok()), (ok, ok, ok));
    }
    let (s, t, v) = all_paths::<Holder<i8>>(&doc1("a", int(-128)));
    assert!(s.is_ok() && t.is_ok() && v.is_ok());
}

// ------------------------------------------------------- root enum elements

#[derive(Debug, PartialEq, Deserialize)]
enum Root {
    N(i64),
}

#[test]
fn root_enum_entry_counts_as_an_element_on_every_path() {
    let document = doc1("N", int(5));
    let value = BsonValue::Document(document.clone());
    let bytes = encode(&document, &lim()).unwrap();
    let with = |max_elements| Limits::default().with_max_elements(max_elements);

    let one = with(1);
    assert_eq!(from_value::<Root>(&value, &one), Ok(Root::N(5)));
    assert_eq!(from_document::<Root>(&document, &one), Ok(Root::N(5)));
    assert_eq!(from_slice::<Root>(&bytes, &one), Ok(Root::N(5)));

    let zero = with(0);
    let tree = BsonError::SizeExceeded { offset: None };
    assert_eq!(from_value::<Root>(&value, &zero), Err(tree));
    assert_eq!(from_document::<Root>(&document, &zero), Err(tree));
    assert_eq!(
        from_slice::<Root>(&bytes, &zero),
        Err(validate(&bytes, &zero).unwrap_err())
    );
}

/// A root enum with all four serde variant kinds.
#[derive(Debug, PartialEq, Deserialize)]
enum Kinds {
    U,
    N(i64),
    T(i64, i64),
    S { a: i64 },
}

#[test]
fn root_enums_of_every_variant_kind_agree_on_every_path() {
    assert_eq!(accepts::<Kinds>(&doc1("N", int(1))), Kinds::N(1));
    let pair = BsonValue::Array(vec![int(1), int(2)]);
    assert_eq!(accepts::<Kinds>(&doc1("T", pair)), Kinds::T(1, 2));
    let fields = BsonValue::Document(doc1("a", int(1)));
    assert_eq!(accepts::<Kinds>(&doc1("S", fields)), Kinds::S { a: 1 });
    // A unit variant is a String; its one-key document form carries a payload
    // the variant does not have, Null included, on every path.
    rejects::<Kinds>(&doc1("U", BsonValue::Null), BsonError::TypeMismatch);
}

#[test]
fn root_unit_variant_as_a_bare_string_needs_a_value_path() {
    // A document root cannot be a bare string; only `from_value` can be given
    // one, and it reads the unit variant from it.
    let bare = BsonValue::String("U".to_owned());
    assert_eq!(from_value::<Kinds>(&bare, &lim()), Ok(Kinds::U));
}

#[test]
fn root_enum_rejections_agree_on_every_path() {
    rejects::<Kinds>(&doc1("Z", int(1)), BsonError::UnknownVariant);
    rejects::<Kinds>(&BsonDocument::new(), BsonError::InvalidLength);
    let two = doc1("N", int(1)).with_field("U", BsonValue::Null).unwrap();
    rejects::<Kinds>(&two, BsonError::InvalidLength);
    // The variant name and the payload are read before the entry count is
    // checked, on every path: an unknown name or a bad payload wins over the
    // extra entry, at the root and nested.
    let unknown_first = doc1("A", int(1)).with_field("N", int(1)).unwrap();
    rejects::<Kinds>(&unknown_first, BsonError::UnknownVariant);
    let bad_payload = doc1("N", BsonValue::Null).with_field("T", int(1)).unwrap();
    rejects::<Kinds>(&bad_payload, BsonError::TypeMismatch);
    rejects::<WithEnum>(
        &doc1("a", BsonValue::Document(unknown_first)),
        BsonError::UnknownVariant,
    );
    // Wrong payload types for each kind.
    rejects::<Kinds>(&doc1("N", BsonValue::Double(1.0)), BsonError::TypeMismatch);
    rejects::<Kinds>(&doc1("T", int(1)), BsonError::TypeMismatch);
    rejects::<Kinds>(&doc1("S", int(1)), BsonError::TypeMismatch);
    rejects::<Kinds>(&doc1("U", int(1)), BsonError::TypeMismatch);
    let short = BsonValue::Array(vec![int(1)]);
    rejects::<Kinds>(&doc1("T", short), BsonError::InvalidLength);
}

#[test]
fn root_datetime_targets_agree_on_every_path() {
    rejects::<DateTime>(&BsonDocument::new(), BsonError::TypeMismatch);
    rejects::<DateTime>(&doc1("date", int(5)), BsonError::TypeMismatch);
    rejects::<DateTime>(&doc1("a", BsonValue::DateTime(5)), BsonError::TypeMismatch);
    let nested = doc1("a", BsonValue::Document(doc1("b", BsonValue::DateTime(5))));
    rejects::<DateTime>(&nested, BsonError::TypeMismatch);
    // A DateTime inside a document is read on every path.
    #[derive(Debug, PartialEq, Deserialize)]
    struct Stamp {
        a: DateTime,
    }
    assert_eq!(
        accepts::<Stamp>(&doc1("a", BsonValue::DateTime(-7))),
        Stamp {
            a: DateTime::from_millis(-7)
        }
    );
}

// --------------------------------------------- limits on ignored subtrees

#[derive(Debug, Deserialize)]
struct OnlyA {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    a: i64,
}

#[test]
fn ignored_subtrees_count_against_the_limits_on_both_paths() {
    // `z` is an unknown field: 1 (a) + 1 (z) + 3 items = 5 elements.
    let document = doc1("a", int(1))
        .with_field("z", BsonValue::Array(vec![BsonValue::Null; 3]))
        .unwrap();
    let bytes = encode(&document, &lim()).unwrap();
    let with = |max_elements| Limits::default().with_max_elements(max_elements);
    assert!(from_slice::<OnlyA>(&bytes, &with(5)).is_ok());
    assert!(from_document::<OnlyA>(&document, &with(5)).is_ok());
    assert!(from_document::<IgnoredAny>(&document, &with(5)).is_ok());
    assert_eq!(
        from_slice::<OnlyA>(&bytes, &with(4)).map(|_| ()),
        Err(validate(&bytes, &with(4)).unwrap_err())
    );
    let tree = Err(BsonError::SizeExceeded { offset: None });
    assert_eq!(
        from_document::<OnlyA>(&document, &with(4)).map(|_| ()),
        tree
    );
    assert_eq!(
        from_document::<IgnoredAny>(&document, &with(4)).map(|_| ()),
        tree
    );

    // Depth: `z` nests two levels below the root.
    let deep = doc1("a", int(1))
        .with_field("z", BsonValue::Array(vec![BsonValue::Array(vec![])]))
        .unwrap();
    let bytes = encode(&deep, &lim()).unwrap();
    let depth = |max_depth| Limits::default().with_max_depth(max_depth);
    assert!(from_document::<OnlyA>(&deep, &depth(3)).is_ok());
    assert!(from_slice::<OnlyA>(&bytes, &depth(3)).is_ok());
    assert_eq!(
        from_document::<OnlyA>(&deep, &depth(2)).map(|_| ()),
        Err(BsonError::DepthExceeded { offset: None })
    );
    assert_eq!(
        from_slice::<OnlyA>(&bytes, &depth(2)).map(|_| ()),
        Err(validate(&bytes, &depth(2)).unwrap_err())
    );
}

// ------------------------------------- limits on entries a target leaves unread

/// How a [`Unread`] target treats a document.
#[derive(Clone, Copy)]
enum Read {
    /// Reads the first entry and returns.
    First,
    /// Reads the first key only and returns.
    FirstKey,
    /// Reads every entry, each value as a string, swallowing the errors.
    SwallowAll,
}

/// A document target that leaves entries unread or swallows errors.
struct Unread<const MODE: u8>;

impl<const MODE: u8> Unread<MODE> {
    const READ: Read = match MODE {
        0 => Read::First,
        1 => Read::FirstKey,
        _ => Read::SwallowAll,
    };
}

impl<'de, const MODE: u8> Deserialize<'de> for Unread<MODE> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V<const MODE: u8>;
        impl<'de, const MODE: u8> Visitor<'de> for V<MODE> {
            type Value = Unread<MODE>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a document")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                match Unread::<MODE>::READ {
                    Read::First => {
                        map.next_entry::<IgnoredAny, IgnoredAny>()?;
                    }
                    Read::FirstKey => {
                        map.next_key::<IgnoredAny>()?;
                    }
                    Read::SwallowAll => {
                        while map.next_key::<IgnoredAny>()?.is_some() {
                            let _ = map.next_value::<String>();
                        }
                    }
                }
                Ok(Unread)
            }
        }
        deserializer.deserialize_map(V::<MODE>)
    }
}

/// The variant each read path reports for `T` over `document` under
/// `limits`, or `"Ok"`.
fn outcomes<T: DeserializeOwned>(document: &BsonDocument, limits: &Limits) -> [String; 3] {
    let bytes = encode(document, &lim()).unwrap();
    let value = BsonValue::Document(document.clone());
    let name = |result: Result<T, BsonError>| match result {
        Ok(_) => "Ok".to_owned(),
        Err(error) => variant_name(&error),
    };
    [
        name(from_slice(&bytes, limits)),
        name(from_document(document, limits)),
        name(from_value(&value, limits)),
    ]
}

#[test]
fn unread_entries_count_against_the_limits_on_every_path() {
    let elements = |max_elements| Limits::default().with_max_elements(max_elements);
    let depth = |max_depth| Limits::default().with_max_depth(max_depth);
    let same = |name: &str| [name.to_owned(), name.to_owned(), name.to_owned()];

    // Leftover entries: within the limits they are `InvalidLength`; counted,
    // they exceed `max_elements`, and the limit error wins.
    let wide = doc1("a", int(1))
        .with_field("b", int(2))
        .unwrap()
        .with_field("c", int(3))
        .unwrap();
    assert_eq!(outcomes::<Unread<0>>(&wide, &lim()), same("InvalidLength"));
    assert_eq!(
        outcomes::<Unread<0>>(&wide, &elements(2)),
        same("SizeExceeded")
    );

    // A deep leftover entry, and a deep value whose key was read but not the
    // value, exceed `max_depth`.
    let nested = BsonValue::Array(vec![BsonValue::Array(vec![])]);
    let deep_rest = doc1("a", int(1)).with_field("z", nested.clone()).unwrap();
    assert_eq!(
        outcomes::<Unread<0>>(&deep_rest, &depth(3)),
        same("InvalidLength")
    );
    assert_eq!(
        outcomes::<Unread<0>>(&deep_rest, &depth(2)),
        same("DepthExceeded")
    );
    let deep_value = doc1("a", nested.clone());
    assert_eq!(
        outcomes::<Unread<1>>(&deep_value, &depth(3)),
        same("InvalidLength")
    );
    assert_eq!(
        outcomes::<Unread<1>>(&deep_value, &depth(2)),
        same("DepthExceeded")
    );

    // A target error loses to a limit error anywhere in the input.
    let mistyped = doc1("a", int(1)).with_field("b", nested.clone()).unwrap();
    assert_eq!(outcomes::<F>(&mistyped, &lim()), same("TypeMismatch"));
    assert_eq!(outcomes::<F>(&mistyped, &depth(2)), same("DepthExceeded"));
    assert_eq!(outcomes::<F>(&wide, &elements(2)), same("SizeExceeded"));

    // A target that swallows its errors returns `Ok` only within the limits.
    assert_eq!(outcomes::<Unread<2>>(&mistyped, &lim()), same("Ok"));
    assert_eq!(
        outcomes::<Unread<2>>(&mistyped, &depth(2)),
        same("DepthExceeded")
    );
    assert_eq!(
        outcomes::<Unread<2>>(&mistyped, &elements(2)),
        same("SizeExceeded")
    );
}

// ---------------------------------------------------- dropped enum variants

/// An enum target that drops its variant: with `NAME` it reads the variant
/// name and drops the payload accessor, without it it reads nothing.
#[derive(Debug)]
struct Dropped<const NAME: bool>;

impl<'de, const NAME: bool> Deserialize<'de> for Dropped<NAME> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V<const NAME: bool>;
        impl<'de, const NAME: bool> Visitor<'de> for V<NAME> {
            type Value = Dropped<NAME>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an enum")
            }
            fn visit_enum<A: de::EnumAccess<'de>>(self, data: A) -> Result<Self::Value, A::Error> {
                if NAME {
                    data.variant::<IgnoredAny>()?;
                }
                Ok(Dropped)
            }
        }
        deserializer.deserialize_enum("E", &[], V::<NAME>)
    }
}

/// [`Dropped`] below a field, with an entry after it.
#[derive(Debug, Deserialize)]
struct DroppedHolder<const NAME: bool> {
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    e: Dropped<NAME>,
    #[expect(dead_code, reason = "only the deserialization outcome is checked")]
    z: i64,
}

fn dropped_variant_agrees<const NAME: bool>() {
    let same = |name: &str| [name.to_owned(), name.to_owned(), name.to_owned()];
    let nested = BsonValue::Document(doc1("x", int(1)));
    for payload in [int(1), nested, BsonValue::Array(vec![int(1)])] {
        let one = doc1("A", payload);
        let two = one.clone().with_field("B", int(2)).unwrap();
        assert_eq!(outcomes::<Dropped<NAME>>(&one, &lim()), same("Ok"));
        assert_eq!(
            outcomes::<Dropped<NAME>>(&two, &lim()),
            same("InvalidLength")
        );
        let held = |wrapper: &BsonDocument| {
            doc1("e", BsonValue::Document(wrapper.clone()))
                .with_field("z", int(3))
                .unwrap()
        };
        assert_eq!(
            outcomes::<DroppedHolder<NAME>>(&held(&one), &lim()),
            same("Ok")
        );
        assert_eq!(
            outcomes::<DroppedHolder<NAME>>(&held(&two), &lim()),
            same("InvalidLength")
        );
        // Over the element limit, the limit error wins over the leftover.
        let limits = Limits::default().with_max_elements(2);
        assert_eq!(
            outcomes::<DroppedHolder<NAME>>(&held(&two), &limits),
            same("SizeExceeded")
        );
    }
}

#[test]
fn a_dropped_enum_variant_has_one_outcome_on_every_path() {
    dropped_variant_agrees::<true>();
    dropped_variant_agrees::<false>();
}

// --------------------------------------------- DateTime root and map misuse

#[test]
fn a_root_document_is_never_a_datetime() {
    let document = doc1("a", int(1));
    rejects::<DateTime>(&document, BsonError::TypeMismatch);
    let marker_like = doc1("b", BsonValue::DateTime(5));
    rejects::<DateTime>(&marker_like, BsonError::TypeMismatch);
}

/// How a [`Misuse`] visitor drives its map.
const VALUE_FIRST: u8 = 0;
const KEY_ONLY: u8 = 1;
const TWO_KEYS: u8 = 2;

/// A map visitor that breaks the `MapAccess` protocol in the given way.
#[derive(Debug)]
struct Misuse<const MODE: u8>;

impl<'de, const MODE: u8> Deserialize<'de> for Misuse<MODE> {
    fn deserialize<De: Deserializer<'de>>(d: De) -> Result<Self, De::Error> {
        struct V<const MODE: u8>;
        impl<'de, const MODE: u8> Visitor<'de> for V<MODE> {
            type Value = Misuse<MODE>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a map")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Misuse<MODE>, A::Error> {
                match MODE {
                    VALUE_FIRST => {
                        map.next_value::<IgnoredAny>()?;
                    }
                    KEY_ONLY => {
                        map.next_key::<IgnoredAny>()?;
                    }
                    _ => {
                        map.next_key::<IgnoredAny>()?;
                        map.next_key::<IgnoredAny>()?;
                    }
                }
                Ok(Misuse)
            }
        }
        d.deserialize_map(V::<MODE>)
    }
}

#[test]
fn map_access_misuse_has_one_error_per_condition_on_both_paths() {
    let access_order = BsonError::Conversion {
        reason: "map value requested without a key",
    };
    let two = doc1("a", int(1)).with_field("b", int(2)).unwrap();
    let one = doc1("a", int(1));

    // A value requested before any key.
    rejects::<Misuse<VALUE_FIRST>>(&one, access_order);
    rejects::<Holder<Misuse<VALUE_FIRST>>>(
        &doc1("a", BsonValue::Document(one.clone())),
        access_order,
    );
    // A key whose value is never read, at the end or before the next key.
    rejects::<Misuse<KEY_ONLY>>(&one, BsonError::InvalidLength);
    rejects::<Holder<Misuse<KEY_ONLY>>>(
        &doc1("a", BsonValue::Document(one.clone())),
        BsonError::InvalidLength,
    );
    rejects::<Misuse<TWO_KEYS>>(&two, BsonError::InvalidLength);
    rejects::<Holder<Misuse<TWO_KEYS>>>(
        &doc1("a", BsonValue::Document(two.clone())),
        BsonError::InvalidLength,
    );
}
