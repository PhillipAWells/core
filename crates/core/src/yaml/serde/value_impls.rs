//! `Serialize` and `Deserialize` for `Value`, `Number`, `Mapping`, `Tag` and `Tagged`.
//!
//! The contract is R332, R334 and R335 of `docs/spec-serde.md`. A `Value::Tagged`
//! travels through a foreign format as the marker struct
//! `TAGGED_STRUCT` with the single field `TAGGED_FIELD`, whose value is the
//! pair `(tag, value)`. `Value::deserialize` recognizes the marker only as the
//! first and only key of a map. No derive is used here.

use std::fmt;

use ::serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use ::serde::ser::{SerializeStruct, Serializer};
use ::serde::{Deserialize, Serialize};

use super::marker::{TAGGED_FIELD, TAGGED_STRUCT};
use crate::yaml::value::{Mapping, Number, Tag, Tagged, Value};

/// Largest capacity reserved from an untrusted size hint.
const MAX_PREALLOC: usize = 1024;

impl Serialize for Number {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if let Some(value) = self.as_i64() {
            serializer.serialize_i64(value)
        } else if let Some(value) = self.as_u64() {
            serializer.serialize_u64(value)
        } else {
            serializer.serialize_f64(self.as_f64().unwrap_or(f64::NAN))
        }
    }
}

impl Serialize for Tag {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl Serialize for Mapping {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter())
    }
}

impl Serialize for Tagged {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut marker = serializer.serialize_struct(TAGGED_STRUCT, 1)?;
        marker.serialize_field(TAGGED_FIELD, &(self.tag(), self.value()))?;
        marker.end()
    }
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Null => serializer.serialize_unit(),
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::Number(number) => number.serialize(serializer),
            Self::String(text) => serializer.serialize_str(text),
            Self::Sequence(items) => serializer.collect_seq(items),
            Self::Mapping(mapping) => mapping.serialize(serializer),
            Self::Tagged(tagged) => tagged.serialize(serializer),
        }
    }
}

/// Reads the rest of a map whose first key (if any) is already read.
fn fill_mapping<'de, A: MapAccess<'de>>(
    mut map: A,
    first: Option<Value>,
) -> Result<Mapping, A::Error> {
    let hint = map.size_hint().unwrap_or(0).min(MAX_PREALLOC);
    let mut out = Mapping::with_capacity(hint);
    let mut next = match first {
        Some(key) => Some(key),
        None => map.next_key::<Value>()?,
    };
    while let Some(key) = next {
        let value = map.next_value::<Value>()?;
        if out.insert(key, value).is_some() {
            return Err(<A::Error as de::Error>::custom("duplicate mapping key"));
        }
        next = map.next_key::<Value>()?;
    }
    Ok(out)
}

struct ValueVisitor;

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a YAML value")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(Number::from_i64(value)))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(Number::from_u64(value)))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
        Ok(Value::Number(Number::from_f64(value)))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.to_owned()))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }

    fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_none<E: de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        Value::deserialize(deserializer)
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Value, D::Error> {
        Value::deserialize(deserializer)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(MAX_PREALLOC));
        while let Some(item) = seq.next_element::<Value>()? {
            items.push(item);
        }
        Ok(Value::Sequence(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let Some(first) = map.next_key::<Value>()? else {
            return Ok(Value::Mapping(Mapping::new()));
        };
        if matches!(&first, Value::String(text) if text == TAGGED_FIELD) {
            let (tag, value) = map.next_value::<(Tag, Value)>()?;
            if map.next_key::<IgnoredAny>()?.is_some() {
                return Err(<A::Error as de::Error>::custom(
                    "tagged marker with extra entries",
                ));
            }
            return Ok(Value::Tagged(Box::new(Tagged::new(tag, value))));
        }
        fill_mapping(map, Some(first)).map(Value::Mapping)
    }
}

impl<'de> Deserialize<'de> for Value {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ValueVisitor)
    }
}

struct NumberVisitor;

impl Visitor<'_> for NumberVisitor {
    type Value = Number;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a number")
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Number, E> {
        Ok(Number::from_i64(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Number, E> {
        Ok(Number::from_u64(value))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Number, E> {
        Ok(Number::from_f64(value))
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(NumberVisitor)
    }
}

struct TagVisitor;

impl Visitor<'_> for TagVisitor {
    type Value = Tag;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a tag string")
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Tag, E> {
        Ok(Tag::new(value))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Tag, E> {
        Ok(Tag::new(value))
    }
}

impl<'de> Deserialize<'de> for Tag {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_string(TagVisitor)
    }
}

struct MappingVisitor;

impl<'de> Visitor<'de> for MappingVisitor {
    type Value = Mapping;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a mapping")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Mapping, A::Error> {
        fill_mapping(map, None)
    }
}

impl<'de> Deserialize<'de> for Mapping {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(MappingVisitor)
    }
}

struct TaggedVisitor;

impl<'de> Visitor<'de> for TaggedVisitor {
    type Value = Tagged;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a tagged value")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Tagged, A::Error> {
        let Some(key) = map.next_key::<String>()? else {
            return Err(<A::Error as de::Error>::missing_field(TAGGED_FIELD));
        };
        if key != TAGGED_FIELD {
            return Err(<A::Error as de::Error>::custom(
                "unexpected tagged marker key",
            ));
        }
        let (tag, value) = map.next_value::<(Tag, Value)>()?;
        if map.next_key::<IgnoredAny>()?.is_some() {
            return Err(<A::Error as de::Error>::custom(
                "tagged marker with extra entries",
            ));
        }
        Ok(Tagged::new(tag, value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Tagged, A::Error> {
        let Some((tag, value)) = seq.next_element::<(Tag, Value)>()? else {
            return Err(<A::Error as de::Error>::invalid_length(0, &self));
        };
        if seq.next_element::<IgnoredAny>()?.is_some() {
            return Err(<A::Error as de::Error>::custom(
                "tagged marker with extra entries",
            ));
        }
        Ok(Tagged::new(tag, value))
    }
}

impl<'de> Deserialize<'de> for Tagged {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_struct(TAGGED_STRUCT, &[TAGGED_FIELD], TaggedVisitor)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use ::serde::de::IntoDeserializer;
    use ::serde::de::value::{
        BoolDeserializer, Error, F64Deserializer, I64Deserializer, MapDeserializer,
        SeqDeserializer, StrDeserializer, U64Deserializer, UnitDeserializer,
    };
    use ::serde::ser::{Impossible, SerializeSeq, SerializeStruct, SerializeTuple, Serializer};

    use super::*;

    // ---- Deserialize half ----

    #[test]
    fn scalars() {
        let unit = Value::deserialize(UnitDeserializer::<Error>::new()).unwrap();
        assert_eq!(unit, Value::Null);
        let flag = Value::deserialize(BoolDeserializer::<Error>::new(true)).unwrap();
        assert_eq!(flag, Value::Bool(true));
        let int = Value::deserialize(I64Deserializer::<Error>::new(-3)).unwrap();
        assert_eq!(int, Value::Number(Number::from_i64(-3)));
        let big = Value::deserialize(U64Deserializer::<Error>::new(u64::MAX)).unwrap();
        assert_eq!(big.as_number().and_then(Number::as_u64), Some(u64::MAX));
        let float = Value::deserialize(F64Deserializer::<Error>::new(1.0)).unwrap();
        assert!(float.as_number().is_some_and(Number::is_float));
        let text = Value::deserialize(StrDeserializer::<Error>::new("hi")).unwrap();
        assert_eq!(text, Value::from("hi"));
    }

    #[test]
    fn sequence_and_mapping() {
        let seq = SeqDeserializer::<_, Error>::new([1_i64, 2].into_iter());
        assert_eq!(
            Value::deserialize(seq).unwrap(),
            Value::Sequence(vec![Value::from(1_i64), Value::from(2_i64)])
        );
        let map = MapDeserializer::<_, Error>::new([("a", 1_i64), ("b", 2)].into_iter());
        let value = Value::deserialize(map).unwrap();
        let mapping = value.as_mapping().unwrap();
        assert_eq!(mapping.len(), 2);
        assert_eq!(mapping.get_str("b"), Some(&Value::from(2_i64)));
        let empty = MapDeserializer::<_, Error>::new(Vec::<(&str, i64)>::new().into_iter());
        assert_eq!(
            Value::deserialize(empty).unwrap(),
            Value::Mapping(Mapping::new())
        );
    }

    #[test]
    fn repeated_key_is_an_error() {
        let map = MapDeserializer::<_, Error>::new([("a", 1_i64), ("a", 2)].into_iter());
        assert!(Value::deserialize(map).is_err());
        let map = MapDeserializer::<_, Error>::new([("a", 1_i64), ("a", 2)].into_iter());
        assert!(Mapping::deserialize(map).is_err());
    }

    #[test]
    fn marker_map_is_tagged() {
        let pair = vec!["!t".to_owned(), "five".to_owned()];
        let map = MapDeserializer::<_, Error>::new([(TAGGED_FIELD, pair)].into_iter());
        let value = Value::deserialize(map).unwrap();
        let tagged = value.as_tagged().unwrap();
        assert_eq!(tagged.tag().as_str(), "!t");
        assert_eq!(tagged.value(), &Value::from("five"));
    }

    #[test]
    fn marker_needs_exactly_one_entry() {
        let pair = vec!["!t".to_owned(), "five".to_owned()];
        let map = MapDeserializer::<_, Error>::new(
            [
                (TAGGED_FIELD.to_owned(), pair.clone()),
                ("x".to_owned(), pair),
            ]
            .into_iter(),
        );
        assert!(Value::deserialize(map).is_err());
    }

    #[test]
    fn marker_key_not_first_is_a_plain_key() {
        let map =
            MapDeserializer::<_, Error>::new([("a", 1_i64), (TAGGED_FIELD, 2_i64)].into_iter());
        let value = Value::deserialize(map).unwrap();
        assert_eq!(value.as_mapping().unwrap().len(), 2);
    }

    #[test]
    fn marker_with_wrong_payload_is_an_error() {
        let map = MapDeserializer::<_, Error>::new([(TAGGED_FIELD, 5_i64)].into_iter());
        assert!(Value::deserialize(map).is_err());
    }

    #[test]
    fn number_tag_mapping_tagged() {
        assert_eq!(
            Number::deserialize(I64Deserializer::<Error>::new(4)).unwrap(),
            Number::from_i64(4)
        );
        assert!(Number::deserialize(StrDeserializer::<Error>::new("4")).is_err());
        assert!(Number::deserialize(BoolDeserializer::<Error>::new(true)).is_err());
        assert_eq!(
            Tag::deserialize(StrDeserializer::<Error>::new("!x"))
                .unwrap()
                .as_str(),
            "!x"
        );
        assert!(Tag::deserialize(I64Deserializer::<Error>::new(1)).is_err());
        let seq = SeqDeserializer::<_, Error>::new([1_i64].into_iter());
        assert!(Mapping::deserialize(seq).is_err());
        let pair = vec!["!t".to_owned(), "v".to_owned()];
        let map = MapDeserializer::<_, Error>::new([(TAGGED_FIELD, pair)].into_iter());
        let tagged = Tagged::deserialize(map).unwrap();
        assert_eq!(tagged.value(), &Value::from("v"));
        assert!(Tagged::deserialize(StrDeserializer::<Error>::new("x")).is_err());
        let bad = MapDeserializer::<_, Error>::new([("other", 1_i64)].into_iter());
        assert!(Tagged::deserialize(bad).is_err());
    }

    #[test]
    fn nested_value_through_into_deserializer() {
        let inner: SeqDeserializer<_, Error> = vec![true, false].into_deserializer();
        let value = Value::deserialize(inner).unwrap();
        assert_eq!(
            value,
            Value::Sequence(vec![Value::Bool(true), Value::Bool(false)])
        );
    }

    // ---- Serialize half: a recording serializer ----

    struct Rec<'a>(&'a RefCell<Vec<String>>);

    impl Rec<'_> {
        fn log(&self, entry: impl Into<String>) {
            self.0.borrow_mut().push(entry.into());
        }
    }

    fn unsupported<T>() -> Result<T, Error> {
        Err(<Error as ::serde::ser::Error>::custom("unsupported"))
    }

    macro_rules! unsupported_methods {
        ($($name:ident($($arg:ident: $ty:ty),*);)*) => {
            $(
                fn $name(self, $($arg: $ty),*) -> Result<(), Error> {
                    let _ = ($($arg),*);
                    unsupported()
                }
            )*
        };
    }

    impl<'a> Serializer for Rec<'a> {
        type Ok = ();
        type Error = Error;
        type SerializeSeq = Rec<'a>;
        type SerializeTuple = Rec<'a>;
        type SerializeTupleStruct = Impossible<(), Error>;
        type SerializeTupleVariant = Impossible<(), Error>;
        type SerializeMap = Impossible<(), Error>;
        type SerializeStruct = Rec<'a>;
        type SerializeStructVariant = Impossible<(), Error>;

        fn serialize_bool(self, v: bool) -> Result<(), Error> {
            self.log(format!("bool {v}"));
            Ok(())
        }
        fn serialize_i64(self, v: i64) -> Result<(), Error> {
            self.log(format!("i64 {v}"));
            Ok(())
        }
        fn serialize_u64(self, v: u64) -> Result<(), Error> {
            self.log(format!("u64 {v}"));
            Ok(())
        }
        fn serialize_f64(self, v: f64) -> Result<(), Error> {
            self.log(format!("f64 {v}"));
            Ok(())
        }
        fn serialize_str(self, v: &str) -> Result<(), Error> {
            self.log(format!("str {v}"));
            Ok(())
        }
        fn serialize_unit(self) -> Result<(), Error> {
            self.log("unit");
            Ok(())
        }
        fn serialize_seq(self, len: Option<usize>) -> Result<Rec<'a>, Error> {
            self.log(format!("seq {len:?}"));
            Ok(self)
        }
        fn serialize_tuple(self, len: usize) -> Result<Rec<'a>, Error> {
            self.log(format!("tuple {len}"));
            Ok(self)
        }
        fn serialize_struct(self, name: &'static str, len: usize) -> Result<Rec<'a>, Error> {
            self.log(format!("struct {name} {len}"));
            Ok(self)
        }

        unsupported_methods! {
            serialize_i8(v: i8);
            serialize_i16(v: i16);
            serialize_i32(v: i32);
            serialize_i128(v: i128);
            serialize_u8(v: u8);
            serialize_u16(v: u16);
            serialize_u32(v: u32);
            serialize_u128(v: u128);
            serialize_f32(v: f32);
            serialize_char(v: char);
            serialize_bytes(v: &[u8]);
            serialize_none();
            serialize_unit_struct(name: &'static str);
            serialize_unit_variant(name: &'static str, index: u32, variant: &'static str);
        }

        fn serialize_some<T: Serialize + ?Sized>(self, _value: &T) -> Result<(), Error> {
            unsupported()
        }
        fn serialize_newtype_struct<T: Serialize + ?Sized>(
            self,
            _name: &'static str,
            _value: &T,
        ) -> Result<(), Error> {
            unsupported()
        }
        fn serialize_newtype_variant<T: Serialize + ?Sized>(
            self,
            _name: &'static str,
            _index: u32,
            _variant: &'static str,
            _value: &T,
        ) -> Result<(), Error> {
            unsupported()
        }
        fn serialize_tuple_struct(
            self,
            _name: &'static str,
            _len: usize,
        ) -> Result<Impossible<(), Error>, Error> {
            unsupported()
        }
        fn serialize_tuple_variant(
            self,
            _name: &'static str,
            _index: u32,
            _variant: &'static str,
            _len: usize,
        ) -> Result<Impossible<(), Error>, Error> {
            unsupported()
        }
        fn serialize_map(self, _len: Option<usize>) -> Result<Impossible<(), Error>, Error> {
            unsupported()
        }
        fn serialize_struct_variant(
            self,
            _name: &'static str,
            _index: u32,
            _variant: &'static str,
            _len: usize,
        ) -> Result<Impossible<(), Error>, Error> {
            unsupported()
        }
    }

    impl SerializeSeq for Rec<'_> {
        type Ok = ();
        type Error = Error;
        fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
            value.serialize(Rec(self.0))
        }
        fn end(self) -> Result<(), Error> {
            Ok(())
        }
    }

    impl SerializeTuple for Rec<'_> {
        type Ok = ();
        type Error = Error;
        fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
            value.serialize(Rec(self.0))
        }
        fn end(self) -> Result<(), Error> {
            Ok(())
        }
    }

    impl SerializeStruct for Rec<'_> {
        type Ok = ();
        type Error = Error;
        fn serialize_field<T: Serialize + ?Sized>(
            &mut self,
            key: &'static str,
            value: &T,
        ) -> Result<(), Error> {
            self.log(format!("field {key}"));
            value.serialize(Rec(self.0))
        }
        fn end(self) -> Result<(), Error> {
            Ok(())
        }
    }

    fn record(value: &impl Serialize) -> Vec<String> {
        let log = RefCell::new(Vec::new());
        value.serialize(Rec(&log)).unwrap();
        log.into_inner()
    }

    #[test]
    fn serialize_scalars_keep_number_kinds() {
        assert_eq!(record(&Value::Null), ["unit"]);
        assert_eq!(record(&Value::Bool(false)), ["bool false"]);
        assert_eq!(record(&Value::from(7_i64)), ["i64 7"]);
        assert_eq!(
            record(&Value::from(u64::MAX)),
            [format!("u64 {}", u64::MAX)]
        );
        assert_eq!(record(&Value::from(1.5_f64)), ["f64 1.5"]);
        assert_eq!(record(&Value::from(1.0_f64)), ["f64 1"]);
        assert_eq!(record(&Value::from("s")), ["str s"]);
        assert_eq!(record(&Tag::new("!x")), ["str !x"]);
        assert_eq!(
            record(&Value::Sequence(vec![Value::Null])),
            ["seq Some(1)", "unit"]
        );
    }

    #[test]
    fn serialize_tagged_is_the_marker_struct() {
        let tagged = Tagged::new(Tag::new("!t"), Value::from(1_i64));
        let expected = [
            "struct $pawells-yaml::Tagged 1",
            "field $pawells-yaml::tagged",
            "tuple 2",
            "str !t",
            "i64 1",
        ];
        assert_eq!(record(&tagged), expected);
        assert_eq!(record(&Value::Tagged(Box::new(tagged))), expected);
    }
}
