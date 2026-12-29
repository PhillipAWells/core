//! Differential suite for the borrowing path: `from_slice` against `decode`, `validate` and
//! `from_document` over the stored vectors, seeded mutants and a boundary table.
#![cfg(feature = "bson-serde")]

mod bson_support;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Debug;
use std::mem::discriminant;

use bson_support::{Rng, from_hex, random_document};
use pawells_core::bson::{
    BsonDocument, BsonError, BsonValue, DateTime, Limits, decode, encode, from_document,
    from_slice, from_value, validate,
};
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

const VECTORS: &str = include_str!("data/bson_vectors.txt");
const TYPED: &str = include_str!("data/bson_typed.txt");

/// `(name, expectation, bytes)` for every line of a vector file.
fn parse(source: &str) -> Vec<(String, String, Vec<u8>)> {
    source
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|line| {
            let parts: Vec<&str> = line.splitn(3, " | ").collect();
            let hex = parts.get(2).copied().unwrap_or("").trim();
            (parts[0].to_owned(), parts[1].to_owned(), from_hex(hex))
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Typed targets, one per typed.txt case
// ---------------------------------------------------------------------------

#[derive(Debug, PartialEq, Deserialize)]
struct Scalars {
    s: String,
    n: i32,
    flag: bool,
    f: f64,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Az {
    a: i64,
    z: i64,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Opt {
    a: Option<i32>,
}
#[derive(Debug, PartialEq, Deserialize)]
struct B {
    b: i64,
}
#[derive(Debug, PartialEq, Deserialize)]
enum E {
    A,
    N(i32),
    T(i32, i32),
    S { x: i32 },
}
#[derive(Debug, PartialEq, Deserialize)]
struct K {
    k: E,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Tup {
    t: (i64, String),
}
#[derive(Debug, PartialEq, Deserialize)]
struct V {
    v: Vec<u8>,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Bytes {
    #[serde(with = "pawells_core::bson::bytes")]
    v: Vec<u8>,
}
#[derive(Debug, PartialEq, Deserialize)]
struct D {
    d: DateTime,
}
#[derive(Debug, PartialEq, Deserialize)]
struct I {
    a: i64,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Bt {
    m: BTreeMap<String, i64>,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Hm {
    m: HashMap<String, i64>,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Inner {
    inner: bool,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Outer {
    outer: Inner,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Ch {
    c: char,
}
#[derive(Debug, PartialEq, Deserialize)]
struct U {
    u: (),
}
#[derive(Debug, PartialEq, Deserialize)]
struct W(i32);
#[derive(Debug, PartialEq, Deserialize)]
struct Nt {
    w: W,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Emb {
    v: BsonValue,
}
#[derive(Debug, PartialEq, Deserialize)]
struct Borrowed<'a> {
    s: &'a str,
    b: &'a [u8],
    #[serde(borrow)]
    c: Cow<'a, str>,
}
/// A root enum with all four serde variant kinds.
#[derive(Debug, PartialEq, Deserialize)]
enum Kinds {
    U,
    N(i64),
    T(i64, i64),
    S { a: i64 },
}

/// One struct for every mutant: optional fields, unknown fields are skipped.
#[derive(Debug, PartialEq, Deserialize)]
struct Generic {
    #[serde(default)]
    a: Option<i64>,
    #[serde(default)]
    s: Option<String>,
    #[serde(default)]
    d: Option<DateTime>,
    #[serde(default)]
    v: Option<BsonValue>,
}

/// `decode` with the document wrapped as the root value, the input of `check_typed`.
fn decode_value(bytes: &[u8], limits: &Limits) -> Result<BsonValue, BsonError> {
    decode(bytes, limits).map(BsonValue::Document)
}

/// The contract for a typed target: a byte-invalid input fails with `decode`'s error; a valid one
/// agrees on the three paths `from_slice`, `from_document` and `from_value` of the document as a
/// value (equal values, or errors of the same variant).
fn check_typed<'de, T>(
    bytes: &'de [u8],
    decoded: &'de Result<BsonValue, BsonError>,
    limits: &Limits,
    context: &str,
) -> bool
where
    T: Deserialize<'de> + PartialEq + Debug,
{
    let slice = from_slice::<T>(bytes, limits);
    let slice_ok = slice.is_ok();
    match decoded {
        Err(error) => assert_eq!(slice.err(), Some(*error), "{context}: {bytes:02x?}"),
        Ok(value) => {
            let BsonValue::Document(document) = value else {
                panic!("{context}: decode_value returns a document");
            };
            let tree = from_document::<T>(document, limits);
            let from_tree_value = from_value::<T>(value, limits);
            for (label, other) in [("from_document", tree), ("from_value", from_tree_value)] {
                match (&slice, other) {
                    (Ok(a), Ok(b)) => assert_eq!(*a, b, "{context} {label}: {bytes:02x?}"),
                    (Err(a), Err(b)) => assert_eq!(
                        discriminant(a),
                        discriminant(&b),
                        "{context} {label}: {a:?} {b:?} for {bytes:02x?}"
                    ),
                    (a, b) => {
                        panic!("{context} {label}: slice {a:?} tree {b:?} for {bytes:02x?}")
                    }
                }
            }
        }
    }
    slice_ok
}

/// Runs the target of a typed.txt case; `None` for an unknown case name, else whether `from_slice` succeeded.
fn typed_check(name: &str, bytes: &[u8], limits: &Limits) -> Option<bool> {
    let decoded = decode_value(bytes, limits);
    let (b, d, l) = (bytes, &decoded, limits);
    let slice_ok = match name {
        "struct_scalars" => check_typed::<Scalars>(b, d, l, name),
        "struct_field_order" | "flatten_merged_sorted" => check_typed::<Az>(b, d, l, name),
        "option_none" | "option_some" => check_typed::<Opt>(b, d, l, name),
        "skip_none" => check_typed::<B>(b, d, l, name),
        "unit_variant" | "newtype_variant" | "tuple_variant" | "struct_variant" => {
            check_typed::<K>(b, d, l, name)
        }
        "tuple_field" => check_typed::<Tup>(b, d, l, name),
        "vec_u8_is_array" => check_typed::<V>(b, d, l, name),
        "bytes_with_is_binary" => check_typed::<Bytes>(b, d, l, name),
        "datetime" => check_typed::<D>(b, d, l, name),
        "int_small_is_int32" | "int_above_i32_is_int64" | "u64_i64_max" => {
            check_typed::<I>(b, d, l, name)
        }
        "btreemap" => check_typed::<Bt>(b, d, l, name),
        "hashmap_same_bytes_as_btreemap" => check_typed::<Hm>(b, d, l, name),
        "nested_struct" => check_typed::<Outer>(b, d, l, name),
        "char" => check_typed::<Ch>(b, d, l, name),
        "unit_struct_is_null" => check_typed::<U>(b, d, l, name),
        "newtype_struct_transparent" => check_typed::<Nt>(b, d, l, name),
        "embedded_bsonvalue" => check_typed::<Emb>(b, d, l, name),
        "borrowed_str_and_bytes" => check_typed::<Borrowed<'_>>(b, d, l, name),
        _ => return None,
    };
    Some(slice_ok)
}

// ---------------------------------------------------------------------------
// Verdict comparison
// ---------------------------------------------------------------------------

/// Compares the three untyped targets with `decode` and `validate`; returns whether it accepted.
fn compare(bytes: &[u8], limits: &Limits) -> bool {
    let decoded = decode(bytes, limits);
    let validated = validate(bytes, limits);
    assert_eq!(decoded.is_ok(), validated.is_ok(), "{bytes:02x?}");

    let document = from_slice::<BsonDocument>(bytes, limits);
    assert_eq!(document, decoded, "BsonDocument: {bytes:02x?}");

    let value = from_slice::<BsonValue>(bytes, limits);
    assert_eq!(
        value,
        decoded.clone().map(BsonValue::Document),
        "BsonValue: {bytes:02x?}"
    );

    let ignored = from_slice::<IgnoredAny>(bytes, limits).map(|_| ());
    assert_eq!(ignored, validated, "IgnoredAny: {bytes:02x?}");

    let tree = decoded.clone().map(BsonValue::Document);
    check_typed::<Generic>(bytes, &tree, limits, "generic");
    // Root-level targets: an externally tagged enum and a DateTime.
    check_typed::<Kinds>(bytes, &tree, limits, "root enum");
    check_typed::<DateTime>(bytes, &tree, limits, "root datetime");
    decoded.is_ok()
}

// ---------------------------------------------------------------------------
// Corpus and mutants
// ---------------------------------------------------------------------------

fn mutants(base: &[u8], other: &[u8], rng: &mut Rng, count: usize) -> Vec<Vec<u8>> {
    let interesting = [
        0x00u8, 0x01, 0x02, 0x03, 0x04, 0x05, 0x08, 0x09, 0x10, 0x12, 0x7f, 0x80, 0xff,
    ];
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let mut bytes = base.to_vec();
        match rng.below(6) {
            0 if !bytes.is_empty() => {
                let at = rng.below(bytes.len());
                bytes[at] = rng.below(256) as u8;
            }
            1 if !bytes.is_empty() => {
                let at = rng.below(bytes.len());
                bytes[at] = interesting[rng.below(interesting.len())];
            }
            2 if !bytes.is_empty() => {
                bytes.remove(rng.below(bytes.len()));
            }
            3 => {
                let at = rng.below(bytes.len() + 1);
                bytes.insert(at, rng.below(256) as u8);
            }
            4 => bytes.truncate(rng.below(bytes.len() + 1)),
            _ => {
                let cut = rng.below(bytes.len() + 1);
                let from = rng.below(other.len() + 1);
                bytes.truncate(cut);
                bytes.extend_from_slice(&other[from..]);
            }
        }
        out.push(bytes);
    }
    out
}

#[test]
fn stored_vectors_agree_on_every_path() {
    let limits = Limits::default();
    let (mut accepted, mut rejected) = (0, 0);
    for (name, expectation, bytes) in parse(VECTORS) {
        let ok = compare(&bytes, &limits);
        assert_eq!(ok, expectation == "accept", "{name}");
        if ok {
            accepted += 1;
        } else {
            rejected += 1;
        }
    }
    assert_eq!((accepted, rejected), (ACCEPTED_VECTORS, REJECTED_VECTORS));
}

#[test]
fn typed_vectors_agree_on_every_path() {
    let limits = Limits::default();
    let mut count = 0;
    for (name, _, bytes) in parse(TYPED) {
        assert!(compare(&bytes, &limits), "{name}");
        let slice_ok = typed_check(&name, &bytes, &limits);
        assert_eq!(slice_ok, Some(true), "{name}: from_slice must succeed");
        count += 1;
    }
    assert_eq!(count, 25);
}

#[test]
fn seeded_mutants_agree_on_every_path() {
    let limits = Limits::default();
    let mut rng = Rng::new(0x5EED_D1FF);
    let mut bases: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, expectation, bytes) in parse(VECTORS) {
        if expectation == "accept" {
            bases.push((name, bytes));
        }
    }
    for (name, _, bytes) in parse(TYPED) {
        bases.push((format!("typed:{name}"), bytes));
    }
    for index in 0..120 {
        let document = random_document(&mut rng);
        bases.push((
            format!("random:{index}"),
            encode(&document, &limits).unwrap(),
        ));
    }
    let (mut total, mut accepted, mut rejected) = (0usize, 0usize, 0usize);
    for index in 0..bases.len() {
        let other = bases[rng.below(bases.len())].1.clone();
        let (name, base) = &bases[index];
        let typed_case = name.strip_prefix("typed:");
        for mutant in mutants(base, &other, &mut rng, 40) {
            total += 1;
            if compare(&mutant, &limits) {
                accepted += 1;
            } else {
                rejected += 1;
            }
            if let Some(case) = typed_case {
                assert!(typed_check(case, &mutant, &limits).is_some(), "{case}");
            }
        }
    }
    assert!(total >= 5000, "{total}");
    assert_eq!(
        (total, accepted, rejected),
        (MUTANTS, MUTANT_ACCEPTED, MUTANT_REJECTED)
    );
}

const ACCEPTED_VECTORS: usize = 22;
const REJECTED_VECTORS: usize = 37;
const MUTANTS: usize = 6680;
const MUTANT_ACCEPTED: usize = 736;
const MUTANT_REJECTED: usize = 5944;

// ---------------------------------------------------------------------------
// Boundary table
// ---------------------------------------------------------------------------

/// A document nesting `levels` documents (the root counts as level 1).
fn nested(levels: usize) -> Vec<u8> {
    let mut bytes = vec![5, 0, 0, 0, 0];
    for _ in 1..levels {
        let mut outer = Vec::new();
        outer.extend_from_slice(&((bytes.len() + 4 + 1 + 2 + 1) as i32).to_le_bytes());
        outer.extend_from_slice(&[0x03, b'a', 0]);
        outer.extend_from_slice(&bytes);
        outer.push(0);
        bytes = outer;
    }
    bytes
}

fn ints(count: usize) -> Vec<u8> {
    let mut body = Vec::new();
    for index in 0..count {
        body.push(0x10);
        body.extend_from_slice(format!("k{index:03}").as_bytes());
        body.push(0);
        body.extend_from_slice(&1i32.to_le_bytes());
    }
    let mut bytes = ((body.len() + 5) as i32).to_le_bytes().to_vec();
    bytes.extend(body);
    bytes.push(0);
    bytes
}

#[test]
fn boundary_table_matches_walk() {
    let limits = Limits::default();
    assert!(compare(&nested(32), &limits));
    assert!(!compare(&nested(33), &limits));
    assert!(matches!(
        from_slice::<BsonDocument>(&nested(33), &limits),
        Err(BsonError::DepthExceeded { .. })
    ));
    assert!(from_slice::<BsonDocument>(&nested(32), &limits).is_ok());

    let shallow = limits.with_max_depth(1);
    assert!(compare(&ints(2), &shallow));
    assert!(!compare(&nested(2), &shallow));

    let doc = ints(3);
    for max_elements in 0..5 {
        let tight = limits.with_max_elements(max_elements);
        let ok = compare(&doc, &tight);
        assert_eq!(ok, max_elements >= 3, "{max_elements}");
        if !ok {
            assert!(matches!(
                from_slice::<BsonDocument>(&doc, &tight),
                Err(BsonError::SizeExceeded { .. })
            ));
        }
    }
    for max_bytes in [0, 4, 5, doc.len() - 1, doc.len(), doc.len() + 1] {
        let tight = limits.with_max_bytes(max_bytes);
        let ok = compare(&doc, &tight);
        assert_eq!(ok, max_bytes >= doc.len(), "{max_bytes}");
    }
    // Nested containers count as elements.
    for max_elements in 0..4 {
        let tight = limits.with_max_elements(max_elements);
        compare(&nested(3), &tight);
    }
    // Truncation at every length of a nested document.
    let full = nested(4);
    for end in 0..=full.len() {
        compare(&full[..end], &limits);
    }
}

// ---------------------------------------------------------------------------
// Zero-copy proofs
// ---------------------------------------------------------------------------

fn inside(slice: &[u8], part: &[u8]) -> bool {
    let range = slice.as_ptr_range();
    let inner = part.as_ptr_range();
    inner.start >= range.start && inner.end <= range.end
}

#[test]
fn borrowed_fields_point_into_the_input() {
    let limits = Limits::default();
    let (_, _, bytes) = parse(TYPED)
        .into_iter()
        .find(|(name, _, _)| name == "borrowed_str_and_bytes")
        .unwrap();
    let value: Borrowed<'_> = from_slice(&bytes, &limits).unwrap();
    assert_eq!(
        (value.s, value.b, value.c.as_ref()),
        ("hi", &[1u8, 2][..], "x")
    );
    assert!(inside(&bytes, value.s.as_bytes()));
    assert!(inside(&bytes, value.b));
    assert!(matches!(value.c, Cow::Borrowed(_)));
    assert!(inside(&bytes, value.c.as_bytes()));
    // Distinct, non-empty ranges: nothing was copied through a shared buffer.
    assert!(!value.s.is_empty() && !value.b.is_empty());

    #[derive(Deserialize, PartialEq, Debug)]
    struct Owned {
        s: String,
        #[serde(with = "pawells_core::bson::bytes")]
        b: Vec<u8>,
        c: String,
    }
    let owned: Owned = from_slice(&bytes, &limits).unwrap();
    assert_eq!(
        (owned.s.as_str(), owned.b.as_slice(), owned.c.as_str()),
        ("hi", &[1u8, 2][..], "x")
    );
}

// ---------------------------------------------------------------------------
// Early stop and unknown fields
// ---------------------------------------------------------------------------

struct Early;

struct EarlyVisitor;

impl<'de> Visitor<'de> for EarlyVisitor {
    type Value = Early;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a map")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Early, A::Error> {
        map.next_entry::<IgnoredAny, IgnoredAny>()?;
        Ok(Early)
    }
}

impl<'de> Deserialize<'de> for Early {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Early, D::Error> {
        deserializer.deserialize_map(EarlyVisitor)
    }
}

#[test]
fn early_stop_visitor_gets_invalid_length_on_both_paths() {
    let limits = Limits::default();
    let two = from_hex("1300000010610002000000107a000100000000"); // {a: 2, z: 1}
    let decoded = decode(&two, &limits).unwrap();
    assert_eq!(
        from_slice::<Early>(&two, &limits).err(),
        Some(BsonError::InvalidLength)
    );
    assert_eq!(
        from_document::<Early>(&decoded, &limits).err(),
        Some(BsonError::InvalidLength)
    );
    let one = from_hex("0c0000001061000500000000");
    let decoded = decode(&one, &limits).unwrap();
    assert!(from_slice::<Early>(&one, &limits).is_ok());
    assert!(from_document::<Early>(&decoded, &limits).is_ok());

    // A malformed entry the visitor never reads: the byte error wins over InvalidLength.
    let mut bad = two.clone();
    bad[11] = 0x7f; // type byte of the second element becomes unknown
    let expected = decode(&bad, &limits).unwrap_err();
    assert_eq!(from_slice::<Early>(&bad, &limits).err(), Some(expected));
}

#[test]
fn unknown_field_with_malformed_content_is_rejected_with_the_byte_error() {
    #[derive(Debug, Deserialize)]
    struct OnlyA {
        #[expect(dead_code, reason = "only the deserialization outcome is checked")]
        a: i32,
    }
    let limits = Limits::default();
    // {a: 1, b: "<0xff>"}: the string value is not UTF-8.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&21i32.to_le_bytes());
    bytes.extend_from_slice(&[0x10, b'a', 0, 1, 0, 0, 0]);
    bytes.extend_from_slice(&[0x02, b'b', 0, 2, 0, 0, 0, 0xff, 0]);
    bytes.push(0);
    let expected = decode(&bytes, &limits).unwrap_err();
    assert!(matches!(expected, BsonError::InvalidUtf8 { .. }));
    assert_eq!(from_slice::<OnlyA>(&bytes, &limits).err(), Some(expected));
    assert!(!compare(&bytes, &limits));

    // Same unknown field with valid content is skipped.
    let mut good = bytes.clone();
    good[18] = b'x';
    assert!(from_slice::<OnlyA>(&good, &limits).is_ok());
}

// ---------------------------------------------------------------------------
// DateTime through the borrowing deserializer
// ---------------------------------------------------------------------------

#[test]
fn datetime_agrees_on_both_read_paths() {
    let limits = Limits::default();
    let datetime = parse(TYPED)
        .into_iter()
        .find(|(name, _, _)| name == "datetime")
        .unwrap()
        .2;
    let decoded = decode(&datetime, &limits).unwrap();
    let slice: D = from_slice(&datetime, &limits).unwrap();
    let tree: D = from_document(&decoded, &limits).unwrap();
    assert_eq!(slice, tree);
    let as_value = BsonValue::Document(decoded.clone());
    let value_path: D = from_value(&as_value, &limits).unwrap();
    assert_eq!(slice, value_path);
    // The root document itself is never a DateTime, on all three paths.
    assert_eq!(
        from_slice::<DateTime>(&datetime, &limits),
        Err(BsonError::TypeMismatch)
    );
    assert_eq!(
        from_document::<DateTime>(&decoded, &limits),
        Err(BsonError::TypeMismatch)
    );
    assert_eq!(
        from_value::<DateTime>(&as_value, &limits),
        Err(BsonError::TypeMismatch)
    );
    assert_eq!(slice.d.millis(), 1_700_000_000_000);

    // As a bare BsonValue field and through an Option of DateTime.
    let value: Emb = from_slice(&datetime_in("v"), &limits).unwrap();
    assert_eq!(value.v, BsonValue::DateTime(1_700_000_000_000));
    #[derive(Debug, PartialEq, Deserialize)]
    struct Several {
        d: Option<DateTime>,
        e: Vec<DateTime>,
    }
    let mut doc = BsonDocument::new();
    doc.insert_field("d", BsonValue::DateTime(-5)).unwrap();
    doc.insert_field(
        "e",
        BsonValue::Array(vec![BsonValue::DateTime(1), BsonValue::DateTime(i64::MIN)]),
    )
    .unwrap();
    let bytes = encode(&doc, &limits).unwrap();
    let decoded = decode_value(&bytes, &limits);
    check_typed::<Several>(&bytes, &decoded, &limits, "several");
    let several: Several = from_slice(&bytes, &limits).unwrap();
    assert_eq!(several.d, Some(DateTime::from_millis(-5)));
    assert_eq!(several.e.len(), 2);

    // A non-DateTime value for a DateTime field fails the same way on both paths.
    let int = from_hex("0c0000001064000100000000");
    let decoded = decode_value(&int, &limits);
    check_typed::<D>(&int, &decoded, &limits, "int as datetime");
    assert!(from_slice::<D>(&int, &limits).is_err());
    // Mutants of the datetime vector.
    let mut rng = Rng::new(0xDA7E);
    for mutant in mutants(&datetime, &datetime, &mut rng, 300) {
        let decoded = decode_value(&mutant, &limits);
        check_typed::<D>(&mutant, &decoded, &limits, "datetime mutant");
        check_typed::<DateTime>(&mutant, &decoded, &limits, "root datetime mutant");
        check_typed::<Several>(&mutant, &decoded, &limits, "several mutant");
    }
}

#[test]
fn root_enum_targets_agree_on_every_path() {
    let limits = Limits::default();
    let one = |key: &str, value: BsonValue| BsonDocument::new().with_field(key, value).unwrap();
    let cases = [
        // Accepted: newtype, tuple and struct variants.
        (one("N", BsonValue::Int(1)), Ok(Kinds::N(1))),
        (
            one(
                "T",
                BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)]),
            ),
            Ok(Kinds::T(1, 2)),
        ),
        (
            one("S", BsonValue::Document(one("a", BsonValue::Int(1)))),
            Ok(Kinds::S { a: 1 }),
        ),
        // A unit variant has no document form, Null payload included.
        (one("U", BsonValue::Null), Err(BsonError::TypeMismatch)),
        (one("Z", BsonValue::Int(1)), Err(BsonError::UnknownVariant)),
        (BsonDocument::new(), Err(BsonError::InvalidLength)),
        (
            one("N", BsonValue::Int(1))
                .with_field("U", BsonValue::Null)
                .unwrap(),
            Err(BsonError::InvalidLength),
        ),
        (
            one("N", BsonValue::Double(1.0)),
            Err(BsonError::TypeMismatch),
        ),
        (one("T", BsonValue::Int(1)), Err(BsonError::TypeMismatch)),
        (one("S", BsonValue::Int(1)), Err(BsonError::TypeMismatch)),
    ];
    let mut rng = Rng::new(0xE7_0E);
    for (document, want) in cases {
        let bytes = encode(&document, &limits).unwrap();
        let value = BsonValue::Document(document.clone());
        assert_eq!(from_slice::<Kinds>(&bytes, &limits), want, "from_slice");
        assert_eq!(
            from_document::<Kinds>(&document, &limits),
            want,
            "from_document"
        );
        assert_eq!(from_value::<Kinds>(&value, &limits), want, "from_value");
        for mutant in mutants(&bytes, &bytes, &mut rng, 50) {
            let decoded = decode_value(&mutant, &limits);
            check_typed::<Kinds>(&mutant, &decoded, &limits, "root enum mutant");
        }
    }
}

fn datetime_in(key: &str) -> Vec<u8> {
    let mut doc = BsonDocument::new();
    doc.insert_field(key, BsonValue::DateTime(1_700_000_000_000))
        .unwrap();
    encode(&doc, &Limits::default()).unwrap()
}
