//! The serializer to the value model and the `to_*` functions.

use std::collections::BTreeMap;

use serde::Serialize;
use serde::ser::{
    self, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant,
};

use crate::bson::typed::budget::Budget;
use crate::bson::typed::key::serialize_key;
use crate::bson::typed::marker::{DATETIME_FIELD, DATETIME_STRUCT};
use crate::bson::value::is_valid_key;
use crate::bson::{BsonDocument, BsonError, BsonValue, Limits, encode};

const INT_RANGE: BsonError = BsonError::Conversion {
    reason: "integer does not fit in i64",
};
const BAD_DATETIME: BsonError = BsonError::Conversion {
    reason: "malformed DateTime marker",
};
const NO_KEY: BsonError = BsonError::Conversion {
    reason: "map value without a key",
};
const NO_VALUE: BsonError = BsonError::Conversion {
    reason: "map key without a value",
};

/// Serializes `value` to a [`BsonValue`].
///
/// Integers become `Int`, floats `Double` (non-finite is rejected), maps and
/// structs `Document` (keys sorted), sequences `Array`; see the typed layer
/// section of `SPEC.md` for the full mapping.
///
/// # Examples
///
/// ```
/// use std::collections::BTreeMap;
/// use pawells_core::bson::{BsonValue, Limits, to_value};
///
/// let mut map = BTreeMap::new();
/// map.insert("n", 7_u8);
/// let value = to_value(&map, &Limits::default()).unwrap();
/// assert!(matches!(value, BsonValue::Document(_)));
/// ```
///
/// # Errors
///
/// A [`BsonError`] when the value cannot be represented (an integer outside
/// `i64`, a non-finite float, a non-string map key, an invalid or duplicate
/// key) or exceeds `limits`.
pub fn to_value<T: Serialize + ?Sized>(value: &T, limits: &Limits) -> Result<BsonValue, BsonError> {
    let mut budget = Budget::new(limits);
    value.serialize(ValueSer {
        budget: &mut budget,
    })
}

/// Serializes `value` to a [`BsonDocument`]; the root must be a map, struct or
/// struct-like variant.
///
/// # Examples
///
/// ```
/// use std::collections::BTreeMap;
/// use pawells_core::bson::{Limits, to_document};
///
/// let mut map = BTreeMap::new();
/// map.insert("n", 7_u8);
/// let doc = to_document(&map, &Limits::default()).unwrap();
/// assert_eq!(doc.len(), 1);
/// assert!(to_document(&7_u8, &Limits::default()).is_err());
/// ```
///
/// # Errors
///
/// A [`BsonError`] when the value cannot be represented, the root is not a
/// document (`Conversion`), or `limits` are exceeded.
pub fn to_document<T: Serialize + ?Sized>(
    value: &T,
    limits: &Limits,
) -> Result<BsonDocument, BsonError> {
    match to_value(value, limits)? {
        BsonValue::Document(document) => Ok(document),
        _ => Err(BsonError::Conversion {
            reason: "root must be a document",
        }),
    }
}

/// Serializes `value` to canonical BSON bytes.
///
/// Equal to [`encode`] applied to [`to_document`].
///
/// # Examples
///
/// ```
/// use std::collections::BTreeMap;
/// use pawells_core::bson::{Limits, to_vec};
///
/// let mut map = BTreeMap::new();
/// map.insert("n", 7_u8);
/// let bytes = to_vec(&map, &Limits::default()).unwrap();
/// assert_eq!(bytes, [12, 0, 0, 0, 0x10, b'n', 0, 7, 0, 0, 0, 0]);
/// ```
///
/// # Errors
///
/// A [`BsonError`] from [`to_document`] or from the encoder.
pub fn to_vec<T: Serialize + ?Sized>(value: &T, limits: &Limits) -> Result<Vec<u8>, BsonError> {
    encode(&to_document(value, limits)?, limits)
}

/// Inserts a key the caller has already checked against the key rules
/// (`MapSer::put` and `check_variant`); duplicates are enforced here.
fn insert(
    map: &mut BTreeMap<String, BsonValue>,
    key: String,
    value: BsonValue,
) -> Result<(), BsonError> {
    debug_assert!(is_valid_key(&key), "insert received an unchecked key");
    match map.insert(key, value) {
        None => Ok(()),
        Some(_) => Err(BsonError::DuplicateKey { offset: None }),
    }
}

/// A document with exactly one entry: the externally tagged variant form.
fn single(variant: &str, value: BsonValue) -> Result<BsonValue, BsonError> {
    let mut map = BTreeMap::new();
    insert(&mut map, variant.to_owned(), value)?;
    Ok(BsonValue::Document(BsonDocument::from_valid(map)))
}

fn double(v: f64) -> Result<BsonValue, BsonError> {
    if v.is_finite() {
        Ok(BsonValue::Double(v))
    } else {
        Err(BsonError::InvalidValue { offset: None })
    }
}

fn check_variant(variant: &str) -> Result<(), BsonError> {
    if is_valid_key(variant) {
        Ok(())
    } else {
        Err(BsonError::InvalidKey { offset: None })
    }
}

/// Bytes of a string or binary payload: a 4-byte length prefix, the bytes
/// and a terminator or subtype byte.
fn payload(len: usize) -> usize {
    len.saturating_add(5)
}

/// Enters a container: one level, and its length prefix and terminator
/// (5 bytes) in the byte estimate.
fn open(budget: &mut Budget) -> Result<(), BsonError> {
    budget.enter()?;
    budget.bytes(5)
}

/// Serializes one nested value, counting it as an element first: its type
/// byte and key terminator go into the byte estimate (the key bytes are
/// added by the caller that knows them).
fn element<T: Serialize + ?Sized>(budget: &mut Budget, value: &T) -> Result<BsonValue, BsonError> {
    budget.element()?;
    budget.bytes(2)?;
    value.serialize(ValueSer { budget })
}

/// The serializer building a [`BsonValue`].
struct ValueSer<'a> {
    budget: &'a mut Budget,
}

impl<'a> ser::Serializer for ValueSer<'a> {
    type Ok = BsonValue;
    type Error = BsonError;
    type SerializeSeq = SeqSer<'a>;
    type SerializeTuple = SeqSer<'a>;
    type SerializeTupleStruct = SeqSer<'a>;
    type SerializeTupleVariant = TupleVariantSer<'a>;
    type SerializeMap = MapSer<'a>;
    type SerializeStruct = StructSer<'a>;
    type SerializeStructVariant = StructVariantSer<'a>;

    fn serialize_bool(self, v: bool) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Bool(v))
    }
    fn serialize_i8(self, v: i8) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Int(i64::from(v)))
    }
    fn serialize_i16(self, v: i16) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Int(i64::from(v)))
    }
    fn serialize_i32(self, v: i32) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Int(i64::from(v)))
    }
    fn serialize_i64(self, v: i64) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Int(v))
    }
    fn serialize_i128(self, v: i128) -> Result<BsonValue, BsonError> {
        i64::try_from(v).map(BsonValue::Int).map_err(|_| INT_RANGE)
    }
    fn serialize_u8(self, v: u8) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Int(i64::from(v)))
    }
    fn serialize_u16(self, v: u16) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Int(i64::from(v)))
    }
    fn serialize_u32(self, v: u32) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Int(i64::from(v)))
    }
    fn serialize_u64(self, v: u64) -> Result<BsonValue, BsonError> {
        i64::try_from(v).map(BsonValue::Int).map_err(|_| INT_RANGE)
    }
    fn serialize_u128(self, v: u128) -> Result<BsonValue, BsonError> {
        i64::try_from(v).map(BsonValue::Int).map_err(|_| INT_RANGE)
    }
    fn serialize_f32(self, v: f32) -> Result<BsonValue, BsonError> {
        double(f64::from(v))
    }
    fn serialize_f64(self, v: f64) -> Result<BsonValue, BsonError> {
        double(v)
    }
    fn serialize_char(self, v: char) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::String(v.to_string()))
    }
    fn serialize_str(self, v: &str) -> Result<BsonValue, BsonError> {
        self.budget.bytes(payload(v.len()))?;
        Ok(BsonValue::String(v.to_owned()))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<BsonValue, BsonError> {
        self.budget.bytes(payload(v.len()))?;
        Ok(BsonValue::Binary(v.to_vec()))
    }
    fn serialize_none(self) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Null)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<BsonValue, BsonError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Null)
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::Null)
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<BsonValue, BsonError> {
        Ok(BsonValue::String(variant.to_owned()))
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<BsonValue, BsonError> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<BsonValue, BsonError> {
        check_variant(variant)?;
        open(self.budget)?;
        let inner = element(self.budget, value)?;
        let wrapped = single(variant, inner)?;
        self.budget.leave();
        Ok(wrapped)
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<SeqSer<'a>, BsonError> {
        open(self.budget)?;
        Ok(SeqSer {
            budget: self.budget,
            items: Vec::with_capacity(len.unwrap_or(0).min(1024)),
        })
    }
    fn serialize_tuple(self, len: usize) -> Result<SeqSer<'a>, BsonError> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> Result<SeqSer<'a>, BsonError> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<TupleVariantSer<'a>, BsonError> {
        check_variant(variant)?;
        // The wrapper document is one level; the array is the next.
        open(self.budget)?;
        let seq = self.serialize_seq(Some(len))?;
        Ok(TupleVariantSer { variant, seq })
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<MapSer<'a>, BsonError> {
        open(self.budget)?;
        Ok(MapSer {
            budget: self.budget,
            map: BTreeMap::new(),
            pending: None,
        })
    }
    fn serialize_struct(self, name: &'static str, _len: usize) -> Result<StructSer<'a>, BsonError> {
        if name == DATETIME_STRUCT {
            return Ok(StructSer::DateTime {
                millis: None,
                budget: self.budget,
            });
        }
        Ok(StructSer::Doc(self.serialize_map(None)?))
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        _len: usize,
    ) -> Result<StructVariantSer<'a>, BsonError> {
        check_variant(variant)?;
        open(self.budget)?;
        let map = self.serialize_map(None)?;
        Ok(StructVariantSer { variant, map })
    }
    fn is_human_readable(&self) -> bool {
        false
    }
}

/// Sequence, tuple and tuple-struct serializer.
struct SeqSer<'a> {
    budget: &'a mut Budget,
    items: Vec<BsonValue>,
}

impl SeqSer<'_> {
    fn push<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), BsonError> {
        let item = element(self.budget, value)?;
        self.items.push(item);
        Ok(())
    }

    fn finish(self) -> BsonValue {
        self.budget.leave();
        BsonValue::Array(self.items)
    }
}

impl SerializeSeq for SeqSer<'_> {
    type Ok = BsonValue;
    type Error = BsonError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), BsonError> {
        self.push(value)
    }
    fn end(self) -> Result<BsonValue, BsonError> {
        Ok(self.finish())
    }
}

impl SerializeTuple for SeqSer<'_> {
    type Ok = BsonValue;
    type Error = BsonError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), BsonError> {
        self.push(value)
    }
    fn end(self) -> Result<BsonValue, BsonError> {
        Ok(self.finish())
    }
}

impl SerializeTupleStruct for SeqSer<'_> {
    type Ok = BsonValue;
    type Error = BsonError;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), BsonError> {
        self.push(value)
    }
    fn end(self) -> Result<BsonValue, BsonError> {
        Ok(self.finish())
    }
}

/// Tuple-variant serializer: an array inside a one-key document.
struct TupleVariantSer<'a> {
    variant: &'static str,
    seq: SeqSer<'a>,
}

impl SerializeTupleVariant for TupleVariantSer<'_> {
    type Ok = BsonValue;
    type Error = BsonError;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), BsonError> {
        self.seq.push(value)
    }
    fn end(self) -> Result<BsonValue, BsonError> {
        let budget = &mut *self.seq.budget;
        // The array is the single element of the wrapping document.
        budget.element()?;
        let wrapped = single(self.variant, BsonValue::Array(self.seq.items))?;
        // Leave the array level, then the wrapper level.
        budget.leave();
        budget.leave();
        Ok(wrapped)
    }
}

/// Map serializer.
struct MapSer<'a> {
    budget: &'a mut Budget,
    map: BTreeMap<String, BsonValue>,
    pending: Option<String>,
}

impl MapSer<'_> {
    fn put<T: Serialize + ?Sized>(&mut self, key: String, value: &T) -> Result<(), BsonError> {
        // The one key-rule check of the map path; `insert` relies on it.
        if !is_valid_key(&key) {
            return Err(BsonError::InvalidKey { offset: None });
        }
        self.budget.bytes(key.len())?;
        let item = element(self.budget, value)?;
        insert(&mut self.map, key, item)
    }

    fn finish(self) -> BsonValue {
        self.budget.leave();
        BsonValue::Document(BsonDocument::from_valid(self.map))
    }
}

impl SerializeMap for MapSer<'_> {
    type Ok = BsonValue;
    type Error = BsonError;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), BsonError> {
        if self.pending.is_some() {
            return Err(NO_VALUE);
        }
        self.pending = Some(serialize_key(key)?);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), BsonError> {
        let key = self.pending.take().ok_or(NO_KEY)?;
        self.put(key, value)
    }
    fn end(self) -> Result<BsonValue, BsonError> {
        if self.pending.is_some() {
            return Err(NO_VALUE);
        }
        Ok(self.finish())
    }
}

/// Struct serializer: a document, or the `DateTime` marker.
enum StructSer<'a> {
    Doc(MapSer<'a>),
    DateTime {
        millis: Option<i64>,
        budget: &'a mut Budget,
    },
}

impl SerializeStruct for StructSer<'_> {
    type Ok = BsonValue;
    type Error = BsonError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), BsonError> {
        match self {
            Self::Doc(map) => map.put(key.to_owned(), value),
            Self::DateTime { millis, budget } => {
                if key != DATETIME_FIELD || millis.is_some() {
                    return Err(BAD_DATETIME);
                }
                match value.serialize(ValueSer { budget })? {
                    BsonValue::Int(v) => {
                        *millis = Some(v);
                        Ok(())
                    }
                    _ => Err(BAD_DATETIME),
                }
            }
        }
    }
    fn end(self) -> Result<BsonValue, BsonError> {
        match self {
            Self::Doc(map) => Ok(map.finish()),
            Self::DateTime { millis, .. } => millis.map(BsonValue::DateTime).ok_or(BAD_DATETIME),
        }
    }
}

/// Struct-variant serializer: a document inside a one-key document.
struct StructVariantSer<'a> {
    variant: &'static str,
    map: MapSer<'a>,
}

impl SerializeStructVariant for StructVariantSer<'_> {
    type Ok = BsonValue;
    type Error = BsonError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), BsonError> {
        self.map.put(key.to_owned(), value)
    }
    fn end(self) -> Result<BsonValue, BsonError> {
        let budget = &mut *self.map.budget;
        budget.element()?;
        let wrapped = single(
            self.variant,
            BsonValue::Document(BsonDocument::from_valid(self.map.map)),
        )?;
        budget.leave();
        budget.leave();
        Ok(wrapped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const LIMITS: Limits = Limits {
        max_bytes: 1 << 20,
        max_depth: 32,
        max_elements: 65_536,
    };

    #[derive(Serialize)]
    struct Plain {
        b: u8,
        a: Option<String>,
    }

    #[derive(Serialize)]
    enum E {
        Unit,
        New(i32),
        Tup(u8, bool),
        Rec { x: f64 },
    }

    #[derive(Serialize)]
    #[serde(rename = "$pawells-bson::DateTime")]
    struct Marker {
        #[serde(rename = "$date")]
        d: i64,
    }

    #[derive(Serialize)]
    #[serde(rename = "$pawells-bson::DateTime")]
    struct BadMarker {
        other: i64,
    }

    #[derive(Serialize)]
    #[serde(rename = "$pawells-bson::DateTime")]
    struct WrongTypeMarker {
        #[serde(rename = "$date")]
        d: &'static str,
    }

    fn doc(fields: Vec<(&str, BsonValue)>) -> BsonValue {
        let mut map = BTreeMap::new();
        for (k, v) in fields {
            map.insert(k.to_owned(), v);
        }
        BsonValue::Document(BsonDocument::from_valid(map))
    }

    #[test]
    fn scalars() {
        assert_eq!(to_value(&true, &LIMITS), Ok(BsonValue::Bool(true)));
        assert_eq!(to_value(&-3_i8, &LIMITS), Ok(BsonValue::Int(-3)));
        assert_eq!(
            to_value(&u32::MAX, &LIMITS),
            Ok(BsonValue::Int(4_294_967_295))
        );
        assert_eq!(to_value(&1.5_f32, &LIMITS), Ok(BsonValue::Double(1.5)));
        assert_eq!(to_value(&'x', &LIMITS), Ok(BsonValue::String("x".into())));
        assert_eq!(to_value(&(), &LIMITS), Ok(BsonValue::Null));
        assert_eq!(to_value(&i64::MAX, &LIMITS), Ok(BsonValue::Int(i64::MAX)));
    }

    #[test]
    fn integer_range() {
        assert_eq!(to_value(&u64::MAX, &LIMITS), Err(INT_RANGE));
        assert_eq!(
            to_value(&u64::try_from(i64::MAX).unwrap(), &LIMITS),
            Ok(BsonValue::Int(i64::MAX))
        );
        assert_eq!(to_value(&i128::MIN, &LIMITS), Err(INT_RANGE));
        assert_eq!(to_value(&u128::MAX, &LIMITS), Err(INT_RANGE));
        assert_eq!(to_value(&5_i128, &LIMITS), Ok(BsonValue::Int(5)));
    }

    #[test]
    fn non_finite_rejected() {
        let bad = BsonError::InvalidValue { offset: None };
        assert_eq!(to_value(&f64::NAN, &LIMITS), Err(bad));
        assert_eq!(to_value(&f32::INFINITY, &LIMITS), Err(bad));
    }

    #[test]
    fn options_and_structs() {
        let value = to_value(&Plain { b: 1, a: None }, &LIMITS);
        assert_eq!(
            value,
            Ok(doc(vec![("a", BsonValue::Null), ("b", BsonValue::Int(1))]))
        );
        assert_eq!(to_value(&Some(4_u8), &LIMITS), Ok(BsonValue::Int(4)));
    }

    #[test]
    fn enums() {
        assert_eq!(
            to_value(&E::Unit, &LIMITS),
            Ok(BsonValue::String("Unit".into()))
        );
        assert_eq!(
            to_value(&E::New(2), &LIMITS),
            Ok(doc(vec![("New", BsonValue::Int(2))]))
        );
        assert_eq!(
            to_value(&E::Tup(1, true), &LIMITS),
            Ok(doc(vec![(
                "Tup",
                BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Bool(true)])
            )]))
        );
        assert_eq!(
            to_value(&E::Rec { x: 0.5 }, &LIMITS),
            Ok(doc(vec![("Rec", doc(vec![("x", BsonValue::Double(0.5))]))]))
        );
    }

    #[test]
    fn bytes_vec_is_array_and_serialize_bytes_is_binary() {
        assert_eq!(
            to_value(&vec![1_u8, 2], &LIMITS),
            Ok(BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)]))
        );
        struct Raw;
        impl Serialize for Raw {
            fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_bytes(&[9])
            }
        }
        assert_eq!(to_value(&Raw, &LIMITS), Ok(BsonValue::Binary(vec![9])));
    }

    #[test]
    fn maps_and_keys() {
        let mut hash = HashMap::new();
        hash.insert("k".to_owned(), 1_u8);
        assert_eq!(
            to_value(&hash, &LIMITS),
            Ok(doc(vec![("k", BsonValue::Int(1))]))
        );

        let mut bad = BTreeMap::new();
        bad.insert(1_u8, 1_u8);
        assert_eq!(
            to_value(&bad, &LIMITS),
            Err(BsonError::Conversion {
                reason: "map key must be a string"
            })
        );
        for key in ["", "$x", "a.b", "a\0b", &"k".repeat(257)] {
            let mut map = BTreeMap::new();
            map.insert(key.to_owned(), 1_u8);
            assert_eq!(
                to_value(&map, &LIMITS),
                Err(BsonError::InvalidKey { offset: None })
            );
        }
        let mut map = BTreeMap::new();
        map.insert("k".repeat(256), 1_u8);
        assert!(to_value(&map, &LIMITS).is_ok());
    }

    #[test]
    fn duplicate_key() {
        struct Pairs;
        impl Serialize for Pairs {
            fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_map([("a", 1_u8), ("a", 2_u8)])
            }
        }
        assert_eq!(
            to_value(&Pairs, &LIMITS),
            Err(BsonError::DuplicateKey { offset: None })
        );
    }

    #[test]
    fn datetime_marker() {
        assert_eq!(
            to_value(&Marker { d: 5 }, &LIMITS),
            Ok(BsonValue::DateTime(5))
        );
        assert_eq!(
            to_value(&BadMarker { other: 5 }, &LIMITS),
            Err(BAD_DATETIME)
        );
        assert_eq!(
            to_value(&WrongTypeMarker { d: "x" }, &LIMITS),
            Err(BAD_DATETIME)
        );
        assert_eq!(
            to_value(&vec![Marker { d: -1 }], &LIMITS),
            Ok(BsonValue::Array(vec![BsonValue::DateTime(-1)]))
        );
    }

    #[test]
    fn root_must_be_document() {
        let err = BsonError::Conversion {
            reason: "root must be a document",
        };
        assert_eq!(to_document(&1_u8, &LIMITS), Err(err));
        assert_eq!(to_document(&vec![1_u8], &LIMITS), Err(err));
        assert_eq!(to_vec(&E::Unit, &LIMITS), Err(err));
        assert!(to_document(&E::New(1), &LIMITS).is_ok());
    }

    #[test]
    fn to_vec_matches_encode() {
        let value = Plain {
            b: 3,
            a: Some("s".into()),
        };
        let document = to_document(&value, &LIMITS).unwrap();
        assert_eq!(to_vec(&value, &LIMITS), encode(&document, &LIMITS));
    }

    struct Deep(usize);
    impl Serialize for Deep {
        fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            match self.0 {
                0 => s.serialize_unit(),
                n => {
                    let mut seq = s.serialize_seq(Some(1))?;
                    seq.serialize_element(&Deep(n - 1))?;
                    seq.end()
                }
            }
        }
    }

    #[test]
    fn depth_boundary() {
        assert!(to_value(&Deep(32), &LIMITS).is_ok());
        assert_eq!(
            to_value(&Deep(33), &LIMITS),
            Err(BsonError::DepthExceeded { offset: None })
        );
    }

    #[test]
    fn element_limit() {
        let limits = Limits {
            max_elements: 2,
            ..LIMITS
        };
        assert!(to_value(&vec![1_u8, 2], &limits).is_ok());
        assert_eq!(
            to_value(&vec![1_u8, 2, 3], &limits),
            Err(BsonError::SizeExceeded { offset: None })
        );
    }

    #[test]
    fn variant_depth() {
        let limits = Limits {
            max_depth: 1,
            ..LIMITS
        };
        assert_eq!(
            to_value(&E::New(1), &limits),
            Ok(doc(vec![("New", BsonValue::Int(1))]))
        );
        assert_eq!(
            to_value(&E::Tup(1, true), &limits),
            Err(BsonError::DepthExceeded { offset: None })
        );
    }

    #[test]
    fn oversized_string_or_bytes_fails_before_the_copy() {
        let limits = Limits {
            max_bytes: 64,
            ..LIMITS
        };
        let too_big = BsonError::SizeExceeded { offset: None };
        let mut map = BTreeMap::new();
        map.insert("s", "x".repeat(64));
        assert_eq!(to_vec(&map, &limits), Err(too_big));
        assert_eq!(to_value(&map, &limits), Err(too_big));
        struct Raw;
        impl Serialize for Raw {
            fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_bytes(&[0; 64])
            }
        }
        assert_eq!(to_value(&Raw, &limits), Err(too_big));
        // A long key counts too.
        let mut keyed = BTreeMap::new();
        keyed.insert("k".repeat(60), ());
        assert_eq!(to_vec(&keyed, &limits), Err(too_big));
    }

    #[test]
    fn byte_estimate_never_rejects_what_encode_accepts() {
        // {"s": "xx"} is 5 + 1 + 2 + 5 + 2 = 15 bytes.
        let mut map = BTreeMap::new();
        map.insert("s", "xx");
        let exact = Limits {
            max_bytes: 15,
            ..LIMITS
        };
        assert_eq!(to_vec(&map, &exact).map(|bytes| bytes.len()), Ok(15));
        let short = Limits {
            max_bytes: 14,
            ..LIMITS
        };
        assert_eq!(
            to_vec(&map, &short),
            Err(BsonError::SizeExceeded { offset: None })
        );
    }

    #[test]
    fn max_bytes_enforced_by_encode() {
        let limits = Limits {
            max_bytes: 8,
            ..LIMITS
        };
        let mut map = BTreeMap::new();
        map.insert("key", 1_u8);
        assert!(matches!(
            to_vec(&map, &limits),
            Err(BsonError::SizeExceeded { .. })
        ));
    }

    /// A map whose `Serialize` writes keys and values as listed.
    struct Raw(&'static [(bool, &'static str)]);

    impl Serialize for Raw {
        fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            let mut map = s.serialize_map(None)?;
            for (is_key, text) in self.0 {
                if *is_key {
                    map.serialize_key(text)?;
                } else {
                    map.serialize_value(text)?;
                }
            }
            map.end()
        }
    }

    #[test]
    fn a_key_without_a_value_is_rejected() {
        // A dangling key at the end of the map.
        assert_eq!(to_value(&Raw(&[(true, "a")]), &LIMITS), Err(NO_VALUE));
        // A second key before the value of the first.
        assert_eq!(
            to_value(&Raw(&[(true, "a"), (true, "b"), (false, "x")]), &LIMITS),
            Err(NO_VALUE)
        );
        // A value without a key.
        assert_eq!(to_value(&Raw(&[(false, "x")]), &LIMITS), Err(NO_KEY));
        // Well-formed pairs still work.
        assert!(to_value(&Raw(&[(true, "a"), (false, "x")]), &LIMITS).is_ok());
    }
}
