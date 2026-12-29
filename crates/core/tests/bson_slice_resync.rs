//! `from_slice` stays in step with the input when a target leaves a container
//! unread or partly read: a seed that never uses its deserializer, a seed that
//! swallows a type error before or inside the container, and a root map
//! visitor that asks for two keys in a row. Every case is differential:
//! `from_slice` agrees with `from_document` on valid input and returns the
//! error of `validate` on invalid input.
#![cfg(feature = "bson-serde")]

use std::fmt::{self, Debug};

use pawells_core::bson::{BsonError, Limits, decode, from_document, from_slice, validate};
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

// ------------------------------------------------------------------- bytes

fn element(ty: u8, key: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![ty];
    out.extend_from_slice(key.as_bytes());
    out.push(0);
    out.extend_from_slice(payload);
    out
}

fn int(key: &str, value: i32) -> Vec<u8> {
    element(0x10, key, &value.to_le_bytes())
}

fn text(key: &str, value: &str) -> Vec<u8> {
    let mut payload = (i32::try_from(value.len()).unwrap() + 1)
        .to_le_bytes()
        .to_vec();
    payload.extend_from_slice(value.as_bytes());
    payload.push(0);
    element(0x02, key, &payload)
}

fn document(elements: &[Vec<u8>]) -> Vec<u8> {
    let body = elements.concat();
    let mut out = (i32::try_from(body.len()).unwrap() + 5)
        .to_le_bytes()
        .to_vec();
    out.extend_from_slice(&body);
    out.push(0);
    out
}

fn sub_doc(key: &str, elements: &[Vec<u8>]) -> Vec<u8> {
    element(0x03, key, &document(elements))
}

/// An Array element; the caller writes the `"0"`, `"1"`, ... keys.
fn sub_arr(key: &str, elements: &[Vec<u8>]) -> Vec<u8> {
    element(0x04, key, &document(elements))
}

/// `{"y": 1, "x": 2}`: unsorted keys, so not canonical.
fn unsorted(key: &str) -> Vec<u8> {
    sub_doc(key, &[int("y", 1), int("x", 2)])
}

// ----------------------------------------------------------------- targets

/// Succeeds without using its deserializer.
#[derive(Debug, PartialEq)]
struct Untouched;

impl<'de> Deserialize<'de> for Untouched {
    fn deserialize<D: Deserializer<'de>>(_: D) -> Result<Self, D::Error> {
        Ok(Self)
    }
}

/// Deserializes a `T` and swallows its error.
#[derive(Debug, PartialEq)]
struct Swallowed<T>(Option<T>);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Swallowed<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self(T::deserialize(deserializer).ok()))
    }
}

#[derive(Debug, PartialEq, Deserialize)]
struct Pair {
    p: i64,
    q: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
struct IgnoredFields {
    a: Untouched,
    b: Untouched,
    z: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
struct IgnoredElements {
    a: Vec<Untouched>,
    z: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
enum Variant {
    N(Untouched),
    P(Swallowed<Pair>),
}

#[derive(Debug, PartialEq, Deserialize)]
struct Nested {
    e: Variant,
    z: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
struct HintSwallowed {
    a: Swallowed<i64>,
    z: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
struct MidwaySwallowed {
    a: Swallowed<Pair>,
    z: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
struct ElementsSwallowed {
    a: Vec<Swallowed<Pair>>,
    z: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
struct OnlyA {
    a: i64,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Crafted {
    a: Swallowed<OnlyA>,
}

/// A root map visitor that asks for two keys in a row and swallows the
/// error of the second call; `rest` is the outcome of asking once more.
#[derive(Debug, PartialEq)]
struct TwoKeys {
    rest: Result<Option<String>, BsonError>,
}

impl<'de> Deserialize<'de> for TwoKeys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(TwoKeysVisitor)
    }
}

struct TwoKeysVisitor;

impl<'de> Visitor<'de> for TwoKeysVisitor {
    type Value = TwoKeys;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<TwoKeys, A::Error> {
        map.next_key::<String>()?;
        // Swallowed: the visitor goes on as if nothing happened.
        let _ = map.next_key::<String>();
        let rest = map
            .next_key::<String>()
            .map_err(|_| BsonError::InvalidLength);
        Ok(TwoKeys { rest })
    }
}

// ------------------------------------------------------------------ checks

/// `from_slice` agrees with `from_document` on valid input and returns the
/// error of `validate` on invalid input; returns the `from_slice` result.
fn agree<T: DeserializeOwned + Debug + PartialEq>(bytes: &[u8]) -> Result<T, BsonError> {
    let limits = Limits::default();
    let slice = from_slice::<T>(bytes, &limits);
    match decode(bytes, &limits) {
        Ok(document) => assert_eq!(slice, from_document::<T>(&document, &limits)),
        Err(error) => assert_eq!(slice, Err(error)),
    }
    slice
}

fn rejects_like_validate<T: DeserializeOwned + Debug + PartialEq>(bytes: &[u8]) {
    let error = validate(bytes, &Limits::default()).unwrap_err();
    assert_eq!(agree::<T>(bytes), Err(error));
}

#[test]
fn map_value_seed_that_ignores_its_deserializer_keeps_the_parent_in_step() {
    let bytes = document(&[
        sub_doc(
            "a",
            &[int("x", 1), sub_arr("y", &[int("0", 1), int("1", 2)])],
        ),
        sub_arr("b", &[sub_doc("0", &[int("q", 1)])]),
        int("z", 5),
    ]);
    let got = agree::<IgnoredFields>(&bytes);
    assert_eq!(
        got,
        Ok(IgnoredFields {
            a: Untouched,
            b: Untouched,
            z: 5
        })
    );
    rejects_like_validate::<IgnoredFields>(&document(&[
        unsorted("a"),
        sub_arr("b", &[]),
        int("z", 5),
    ]));
}

#[test]
fn seq_element_seed_that_ignores_its_deserializer_keeps_the_parent_in_step() {
    let elements = [
        sub_doc("0", &[int("x", 1)]),
        sub_arr("1", &[int("0", 1)]),
        int("2", 3),
    ];
    let bytes = document(&[sub_arr("a", &elements), int("z", 5)]);
    let got = agree::<IgnoredElements>(&bytes).unwrap();
    assert_eq!(got.a.len(), 3);
    assert_eq!(got.z, 5);
    rejects_like_validate::<IgnoredElements>(&document(&[
        sub_arr("a", &[unsorted("0")]),
        int("z", 5),
    ]));
}

#[test]
fn variant_payload_left_unread_keeps_the_parent_in_step() {
    let payload = sub_doc("N", &[int("x", 1), sub_arr("y", &[int("0", 1)])]);
    let bytes = document(&[sub_doc("e", std::slice::from_ref(&payload)), int("z", 1)]);
    assert_eq!(
        agree::<Nested>(&bytes),
        Ok(Nested {
            e: Variant::N(Untouched),
            z: 1
        })
    );
    assert_eq!(
        agree::<Variant>(&document(&[payload])),
        Ok(Variant::N(Untouched))
    );
    rejects_like_validate::<Nested>(&document(&[sub_doc("e", &[unsorted("N")]), int("z", 1)]));
    rejects_like_validate::<Variant>(&document(&[unsorted("N")]));
}

#[test]
fn swallowed_hint_error_before_the_container_opens_keeps_the_parent_in_step() {
    let bytes = document(&[sub_doc("a", &[int("x", 1)]), int("z", 2)]);
    assert_eq!(
        agree::<HintSwallowed>(&bytes),
        Ok(HintSwallowed {
            a: Swallowed(None),
            z: 2
        })
    );
    rejects_like_validate::<HintSwallowed>(&document(&[unsorted("a"), int("z", 2)]));
}

#[test]
fn swallowed_error_inside_the_container_keeps_the_parent_in_step() {
    let child = [text("p", "x"), sub_doc("q", &[int("r", 1)])];
    let bytes = document(&[sub_doc("a", &child), int("z", 3)]);
    assert_eq!(
        agree::<MidwaySwallowed>(&bytes),
        Ok(MidwaySwallowed {
            a: Swallowed(None),
            z: 3
        })
    );
    let bad = [text("p", "x"), unsorted("q")];
    rejects_like_validate::<MidwaySwallowed>(&document(&[sub_doc("a", &bad), int("z", 3)]));

    // The same inside a sequence and a variant payload.
    let elements = [
        sub_doc("0", &child),
        sub_doc("1", &[int("p", 1), int("q", 2)]),
    ];
    let bytes = document(&[sub_arr("a", &elements), int("z", 4)]);
    assert_eq!(
        agree::<ElementsSwallowed>(&bytes),
        Ok(ElementsSwallowed {
            a: vec![Swallowed(None), Swallowed(Some(Pair { p: 1, q: 2 }))],
            z: 4
        })
    );
    let bytes = document(&[sub_doc("P", &child)]);
    assert_eq!(agree::<Variant>(&bytes), Ok(Variant::P(Swallowed(None))));
}

/// `{"a": {"a": "x", "b": <string whose NUL is the terminator of "a">}}`.
///
/// Read as `"a"`'s own entries, the string `"b"` runs past the document's
/// end, so the input is invalid. Read as entries of the root, starting after
/// `"a"."a"`, the string `"b"` ends exactly at the root's end.
fn crafted() -> Vec<u8> {
    let first = text("a", "x");
    // Type, key "b", length 2, then "y"; the child's terminator is the NUL.
    let mut second = element(0x02, "b", &2_i32.to_le_bytes());
    second.push(b'y');
    let body = [first, second].concat();
    let mut child = (i32::try_from(body.len()).unwrap() + 5)
        .to_le_bytes()
        .to_vec();
    child.extend_from_slice(&body);
    child.push(0);
    document(&[element(0x03, "a", &child)])
}

#[test]
fn child_bytes_never_parse_as_siblings_after_a_swallowed_error() {
    let bytes = crafted();
    assert!(matches!(
        validate(&bytes, &Limits::default()),
        Err(BsonError::Truncated { .. })
    ));
    rejects_like_validate::<Crafted>(&bytes);
}

#[test]
fn root_map_two_keys_in_a_row_skip_the_unread_value() {
    let bytes = document(&[
        sub_doc("a", &[int("x", 1), sub_arr("y", &[int("0", 1)])]),
        sub_doc("b", &[int("x", 1)]),
        int("c", 3),
    ]);
    // The map stays failed after the second key, and the unread value is a
    // leftover entry when the visitor returns, on every path.
    assert_eq!(agree::<TwoKeys>(&bytes), Err(BsonError::InvalidLength));
    // The unread value is validated, so its byte error wins.
    rejects_like_validate::<TwoKeys>(&document(&[unsorted("a"), int("c", 3)]));
    // So is everything after it.
    rejects_like_validate::<TwoKeys>(&document(&[int("a", 1), int("c", 3), unsorted("d")]));
}
