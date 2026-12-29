//! `Serialize` and `Deserialize` for `BsonValue` and `BsonDocument`.
//!
//! `DateTime` travels as the marker struct of [`crate::bson::typed::marker`]; a
//! deserializer that reports a map whose first key is `"$date"` yields a
//! `DateTime`, any other map yields a document.
//!
//! `Deserialize for BsonValue` holds the value model's rules for any input
//! format: a non-finite float is rejected with `invalid_value`, an invalid
//! document key with `invalid_value` and a repeated key with `custom` (through
//! `BsonError` these are `InvalidValue { offset: None }`, `InvalidValue {
//! offset: None }` and `Custom`). It does not count depth or elements: from a
//! foreign format, nesting and size are bounded only by that format's own
//! limits, while this crate's read paths bound them by `Limits`.

use core::fmt;
use std::collections::BTreeMap;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Unexpected, Visitor};
use serde::ser::{Serialize, SerializeMap, SerializeSeq, Serializer};

use crate::bson::typed::marker::DATETIME_FIELD;
use crate::bson::value::is_valid_key;
use crate::bson::{BsonDocument, BsonValue, DateTime};

/// Largest up-front capacity taken from a sequence's `size_hint`.
const SEQ_CAPACITY_CAP: usize = 256;

impl Serialize for BsonValue {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::Int(value) => serializer.serialize_i64(*value),
            Self::Double(value) => serializer.serialize_f64(*value),
            Self::String(value) => serializer.serialize_str(value),
            Self::Binary(value) => serializer.serialize_bytes(value),
            Self::DateTime(millis) => DateTime::from_millis(*millis).serialize(serializer),
            Self::Array(items) => {
                let mut seq = serializer.serialize_seq(Some(items.len()))?;
                for item in items {
                    seq.serialize_element(item)?;
                }
                seq.end()
            }
            Self::Document(document) => document.serialize(serializer),
        }
    }
}

impl Serialize for BsonDocument {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.len()))?;
        for (key, value) in self {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

/// Adds one entry to `fields`, enforcing the key rules and uniqueness.
fn insert_entry<E: de::Error>(
    fields: &mut BTreeMap<String, BsonValue>,
    key: String,
    value: BsonValue,
) -> Result<(), E> {
    if !is_valid_key(&key) {
        return Err(E::invalid_value(
            Unexpected::Other("document key"),
            &"a valid document key",
        ));
    }
    if fields.insert(key, value).is_some() {
        return Err(E::custom("duplicate document key"));
    }
    Ok(())
}

/// Reads the remaining entries of `map` into a document.
fn fill_document<'de, A: MapAccess<'de>>(
    mut fields: BTreeMap<String, BsonValue>,
    map: &mut A,
) -> Result<BsonDocument, A::Error> {
    while let Some((key, value)) = map.next_entry::<String, BsonValue>()? {
        insert_entry(&mut fields, key, value)?;
    }
    Ok(BsonDocument::from_valid(fields))
}

struct ValueVisitor;

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = BsonValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a BSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<BsonValue, E> {
        Ok(BsonValue::Null)
    }

    fn visit_none<E: de::Error>(self) -> Result<BsonValue, E> {
        Ok(BsonValue::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<BsonValue, D::Error> {
        BsonValue::deserialize(deserializer)
    }

    fn visit_bool<E: de::Error>(self, v: bool) -> Result<BsonValue, E> {
        Ok(BsonValue::Bool(v))
    }

    fn visit_i64<E: de::Error>(self, v: i64) -> Result<BsonValue, E> {
        Ok(BsonValue::Int(v))
    }

    fn visit_u64<E: de::Error>(self, v: u64) -> Result<BsonValue, E> {
        match i64::try_from(v) {
            Ok(number) => Ok(BsonValue::Int(number)),
            Err(_) => Err(E::invalid_value(
                Unexpected::Unsigned(v),
                &"an integer that fits in i64",
            )),
        }
    }

    fn visit_f64<E: de::Error>(self, v: f64) -> Result<BsonValue, E> {
        if v.is_finite() {
            Ok(BsonValue::Double(v))
        } else {
            Err(E::invalid_value(Unexpected::Float(v), &"a finite double"))
        }
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<BsonValue, E> {
        Ok(BsonValue::String(v.to_owned()))
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<BsonValue, E> {
        Ok(BsonValue::String(v))
    }

    fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<BsonValue, E> {
        Ok(BsonValue::Binary(v.to_vec()))
    }

    fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<BsonValue, E> {
        Ok(BsonValue::Binary(v))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<BsonValue, A::Error> {
        // The hint comes from the input format, so it is capped: a lying
        // hint cannot make this allocate more than `SEQ_CAPACITY_CAP` up front.
        let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(SEQ_CAPACITY_CAP));
        while let Some(item) = seq.next_element::<BsonValue>()? {
            items.push(item);
        }
        Ok(BsonValue::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<BsonValue, A::Error> {
        let Some(first) = map.next_key::<String>()? else {
            return Ok(BsonValue::Document(BsonDocument::new()));
        };
        if first == DATETIME_FIELD {
            let millis = map.next_value::<i64>()?;
            if map.next_key::<String>()?.is_some() {
                return Err(de::Error::invalid_length(2, &"a datetime marker map"));
            }
            return Ok(BsonValue::DateTime(millis));
        }
        let mut fields = BTreeMap::new();
        let value = map.next_value::<BsonValue>()?;
        insert_entry(&mut fields, first, value)?;
        Ok(BsonValue::Document(fill_document(fields, &mut map)?))
    }
}

impl<'de> Deserialize<'de> for BsonValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ValueVisitor)
    }
}

struct DocumentVisitor;

impl<'de> Visitor<'de> for DocumentVisitor {
    type Value = BsonDocument;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a BSON document")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<BsonDocument, A::Error> {
        fill_document(BTreeMap::new(), &mut map)
    }
}

impl<'de> Deserialize<'de> for BsonDocument {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(DocumentVisitor)
    }
}

#[cfg(test)]
mod tests {
    use serde::de::IntoDeserializer;
    use serde::de::value::{
        Error as ValueError, I64Deserializer, MapDeserializer, SeqDeserializer, StrDeserializer,
        U8Deserializer, U64Deserializer, UnitDeserializer,
    };
    use serde::ser::{Impossible, SerializeStruct};

    use super::*;
    use crate::bson::BsonError;

    /// Records the serializer calls as text.
    struct Rec<'a>(&'a mut Vec<String>);

    macro_rules! unsupported {
        ($($name:ident($($arg:ty),*);)*) => {$(
            fn $name(self, $(_: $arg),*) -> Result<(), BsonError> {
                Err(BsonError::Custom)
            }
        )*};
    }

    impl Serializer for Rec<'_> {
        type Ok = ();
        type Error = BsonError;
        type SerializeSeq = Self;
        type SerializeTuple = Impossible<(), BsonError>;
        type SerializeTupleStruct = Impossible<(), BsonError>;
        type SerializeTupleVariant = Impossible<(), BsonError>;
        type SerializeMap = Self;
        type SerializeStruct = Self;
        type SerializeStructVariant = Impossible<(), BsonError>;

        unsupported! {
            serialize_i8(i8); serialize_i16(i16); serialize_i32(i32);
            serialize_u8(u8); serialize_u16(u16); serialize_u32(u32); serialize_u64(u64);
            serialize_f32(f32); serialize_char(char); serialize_none();
            serialize_unit_struct(&'static str);
            serialize_unit_variant(&'static str, u32, &'static str);
        }

        fn serialize_some<T: Serialize + ?Sized>(self, _: &T) -> Result<(), BsonError> {
            Err(BsonError::Custom)
        }

        fn serialize_newtype_struct<T: Serialize + ?Sized>(
            self,
            _: &'static str,
            _: &T,
        ) -> Result<(), BsonError> {
            Err(BsonError::Custom)
        }

        fn serialize_newtype_variant<T: Serialize + ?Sized>(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: &T,
        ) -> Result<(), BsonError> {
            Err(BsonError::Custom)
        }

        fn serialize_bool(self, v: bool) -> Result<(), BsonError> {
            self.0.push(format!("bool {v}"));
            Ok(())
        }

        fn serialize_i64(self, v: i64) -> Result<(), BsonError> {
            self.0.push(format!("i64 {v}"));
            Ok(())
        }

        fn serialize_f64(self, v: f64) -> Result<(), BsonError> {
            self.0.push(format!("f64 {v}"));
            Ok(())
        }

        fn serialize_str(self, v: &str) -> Result<(), BsonError> {
            self.0.push(format!("str {v}"));
            Ok(())
        }

        fn serialize_bytes(self, v: &[u8]) -> Result<(), BsonError> {
            self.0.push(format!("bytes {v:?}"));
            Ok(())
        }

        fn serialize_unit(self) -> Result<(), BsonError> {
            self.0.push("unit".to_owned());
            Ok(())
        }

        fn serialize_seq(self, _: Option<usize>) -> Result<Self, BsonError> {
            self.0.push("seq".to_owned());
            Ok(self)
        }

        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, BsonError> {
            Err(BsonError::Custom)
        }

        fn serialize_tuple_struct(
            self,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleStruct, BsonError> {
            Err(BsonError::Custom)
        }

        fn serialize_tuple_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeTupleVariant, BsonError> {
            Err(BsonError::Custom)
        }

        fn serialize_map(self, _: Option<usize>) -> Result<Self, BsonError> {
            self.0.push("map".to_owned());
            Ok(self)
        }

        fn serialize_struct(self, name: &'static str, _: usize) -> Result<Self, BsonError> {
            self.0.push(format!("struct {name}"));
            Ok(self)
        }

        fn serialize_struct_variant(
            self,
            _: &'static str,
            _: u32,
            _: &'static str,
            _: usize,
        ) -> Result<Self::SerializeStructVariant, BsonError> {
            Err(BsonError::Custom)
        }
    }

    impl SerializeSeq for Rec<'_> {
        type Ok = ();
        type Error = BsonError;

        fn serialize_element<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), BsonError> {
            v.serialize(Rec(&mut *self.0))
        }

        fn end(self) -> Result<(), BsonError> {
            Ok(())
        }
    }

    impl SerializeMap for Rec<'_> {
        type Ok = ();
        type Error = BsonError;

        fn serialize_key<T: Serialize + ?Sized>(&mut self, k: &T) -> Result<(), BsonError> {
            k.serialize(Rec(&mut *self.0))
        }

        fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> Result<(), BsonError> {
            v.serialize(Rec(&mut *self.0))
        }

        fn end(self) -> Result<(), BsonError> {
            Ok(())
        }
    }

    impl SerializeStruct for Rec<'_> {
        type Ok = ();
        type Error = BsonError;

        fn serialize_field<T: Serialize + ?Sized>(
            &mut self,
            key: &'static str,
            v: &T,
        ) -> Result<(), BsonError> {
            self.0.push(format!("field {key}"));
            v.serialize(Rec(&mut *self.0))
        }

        fn end(self) -> Result<(), BsonError> {
            Ok(())
        }
    }

    fn record<T: Serialize + ?Sized>(value: &T) -> Vec<String> {
        let mut events = Vec::new();
        value.serialize(Rec(&mut events)).unwrap();
        events
    }

    fn map_of<'a, V>(
        entries: &'a [(&'a str, V)],
    ) -> MapDeserializer<'a, core::iter::Cloned<core::slice::Iter<'a, (&'a str, V)>>, ValueError>
    where
        V: Clone + IntoDeserializer<'a, ValueError>,
    {
        MapDeserializer::new(entries.iter().cloned())
    }

    #[test]
    fn serializes_each_variant() {
        assert_eq!(record(&BsonValue::Null), ["unit"]);
        assert_eq!(record(&BsonValue::Bool(true)), ["bool true"]);
        assert_eq!(record(&BsonValue::Int(-3)), ["i64 -3"]);
        assert_eq!(record(&BsonValue::Double(1.5)), ["f64 1.5"]);
        assert_eq!(record(&BsonValue::String("a".into())), ["str a"]);
        assert_eq!(record(&BsonValue::Binary(vec![1, 2])), ["bytes [1, 2]"]);
        assert_eq!(
            record(&BsonValue::DateTime(9)),
            ["struct $pawells-bson::DateTime", "field $date", "i64 9"]
        );
        assert_eq!(
            record(&BsonValue::Array(vec![BsonValue::Null, BsonValue::Int(1)])),
            ["seq", "unit", "i64 1"]
        );
        let document = BsonDocument::new()
            .with_field("b", BsonValue::Int(2))
            .unwrap()
            .with_field("a", BsonValue::Null)
            .unwrap();
        assert_eq!(
            record(&BsonValue::Document(document.clone())),
            ["map", "str a", "unit", "str b", "i64 2"]
        );
        assert_eq!(record(&document), record(&BsonValue::Document(document)));
    }

    #[test]
    fn deserializes_scalars_and_seq() {
        let int: I64Deserializer<ValueError> = 5_i64.into_deserializer();
        assert_eq!(BsonValue::deserialize(int).unwrap(), BsonValue::Int(5));
        let small: U8Deserializer<ValueError> = 5_u8.into_deserializer();
        assert_eq!(BsonValue::deserialize(small).unwrap(), BsonValue::Int(5));
        let unit: UnitDeserializer<ValueError> = ().into_deserializer();
        assert_eq!(BsonValue::deserialize(unit).unwrap(), BsonValue::Null);
        let text: StrDeserializer<ValueError> = "x".into_deserializer();
        assert_eq!(
            BsonValue::deserialize(text).unwrap(),
            BsonValue::String("x".to_owned())
        );
        let seq = SeqDeserializer::<_, ValueError>::new([1_i64, 2].into_iter());
        assert_eq!(
            BsonValue::deserialize(seq).unwrap(),
            BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)])
        );
    }

    #[test]
    fn u64_above_i64_max_is_invalid_value() {
        let big: U64Deserializer<ValueError> = u64::MAX.into_deserializer();
        assert!(BsonValue::deserialize(big).is_err());
        let edge: U64Deserializer<ValueError> =
            u64::try_from(i64::MAX).unwrap().into_deserializer();
        assert_eq!(
            BsonValue::deserialize(edge).unwrap(),
            BsonValue::Int(i64::MAX)
        );
    }

    #[test]
    fn date_marker_map_is_datetime() {
        assert_eq!(
            BsonValue::deserialize(map_of(&[("$date", 7_i64)])).unwrap(),
            BsonValue::DateTime(7)
        );
        assert!(BsonValue::deserialize(map_of(&[("$date", 7_i64), ("a", 1)])).is_err());
        assert!(BsonValue::deserialize(map_of(&[("$date", "x")])).is_err());
    }

    #[test]
    fn map_becomes_document_with_key_checks() {
        let value = BsonValue::deserialize(map_of(&[("a", 1_i64), ("b", 2)])).unwrap();
        let expected = BsonDocument::new()
            .with_field("a", BsonValue::Int(1))
            .unwrap()
            .with_field("b", BsonValue::Int(2))
            .unwrap();
        assert_eq!(value, BsonValue::Document(expected));
        assert_eq!(
            BsonValue::deserialize(map_of::<i64>(&[])).unwrap(),
            BsonValue::Document(BsonDocument::new())
        );
        for bad in ["", "$x", "a.b", "a\0b"] {
            assert!(
                BsonValue::deserialize(map_of(&[(bad, 1_i64)])).is_err(),
                "{bad:?}"
            );
            assert!(
                BsonDocument::deserialize(map_of(&[("ok", 0_i64), (bad, 1_i64)])).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn duplicate_keys_are_rejected() {
        assert!(BsonValue::deserialize(map_of(&[("a", 1_i64), ("a", 2)])).is_err());
        assert!(BsonDocument::deserialize(map_of(&[("a", 1_i64), ("a", 2)])).is_err());
    }

    #[test]
    fn document_only_from_map() {
        let int: I64Deserializer<ValueError> = 1_i64.into_deserializer();
        assert!(BsonDocument::deserialize(int).is_err());
        assert_eq!(
            BsonDocument::deserialize(map_of(&[("a", 1_i64)]))
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn non_finite_floats_are_rejected() {
        use serde::de::value::F64Deserializer;
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let de: F64Deserializer<BsonError> = bad.into_deserializer();
            assert_eq!(
                BsonValue::deserialize(de),
                Err(BsonError::InvalidValue { offset: None })
            );
        }
        let de: F64Deserializer<BsonError> = 1.5_f64.into_deserializer();
        assert_eq!(BsonValue::deserialize(de), Ok(BsonValue::Double(1.5)));
    }

    #[test]
    fn key_errors_map_to_fixed_variants() {
        let entries = |pairs: &'static [(&'static str, i64)]| {
            MapDeserializer::<_, BsonError>::new(pairs.iter().copied())
        };
        assert_eq!(
            BsonValue::deserialize(entries(&[("$x", 1)])),
            Err(BsonError::InvalidValue { offset: None })
        );
        assert_eq!(
            BsonValue::deserialize(entries(&[("a", 1), ("a", 2)])),
            Err(BsonError::Custom)
        );
        assert_eq!(
            BsonDocument::deserialize(entries(&[("a", 1), ("a", 2)])),
            Err(BsonError::Custom)
        );
    }
}
