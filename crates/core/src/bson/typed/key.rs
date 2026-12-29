//! The serializer for map keys: only strings are accepted.

use serde::Serialize;
use serde::ser::{self, Impossible};

use crate::bson::BsonError;

const NOT_A_STRING: BsonError = BsonError::Conversion {
    reason: "map key must be a string",
};

/// Serializes a map key to its string form.
///
/// Accepts `str`, `char`, a unit-variant name and a newtype struct of those.
/// The key rules (length, forbidden characters) are checked by the caller.
///
/// # Errors
///
/// `Conversion` for every other key kind.
pub(crate) fn serialize_key<T: Serialize + ?Sized>(key: &T) -> Result<String, BsonError> {
    key.serialize(KeySer)
}

/// The key serializer; every non-string kind is `NOT_A_STRING`.
struct KeySer;

impl ser::Serializer for KeySer {
    type Ok = String;
    type Error = BsonError;
    type SerializeSeq = Impossible<String, BsonError>;
    type SerializeTuple = Impossible<String, BsonError>;
    type SerializeTupleStruct = Impossible<String, BsonError>;
    type SerializeTupleVariant = Impossible<String, BsonError>;
    type SerializeMap = Impossible<String, BsonError>;
    type SerializeStruct = Impossible<String, BsonError>;
    type SerializeStructVariant = Impossible<String, BsonError>;

    fn serialize_bool(self, _v: bool) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_i8(self, _v: i8) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_i16(self, _v: i16) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_i32(self, _v: i32) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_i64(self, _v: i64) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_i128(self, _v: i128) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_u8(self, _v: u8) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_u16(self, _v: u16) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_u32(self, _v: u32) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_u64(self, _v: u64) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_u128(self, _v: u128) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_f32(self, _v: f32) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_f64(self, _v: f64) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_char(self, v: char) -> Result<String, BsonError> {
        Ok(v.to_string())
    }
    fn serialize_str(self, v: &str) -> Result<String, BsonError> {
        Ok(v.to_owned())
    }
    fn serialize_bytes(self, _v: &[u8]) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_none(self) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, _value: &T) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_unit(self) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<String, BsonError> {
        Ok(variant.to_owned())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<String, BsonError> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _value: &T,
    ) -> Result<String, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleStruct, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeTupleVariant, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, BsonError> {
        Err(NOT_A_STRING)
    }
    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStructVariant, BsonError> {
        Err(NOT_A_STRING)
    }
    fn is_human_readable(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Serialize)]
    struct Name(&'static str);

    #[derive(Serialize)]
    enum Kind {
        Alpha,
        Beta(u8),
    }

    #[test]
    fn accepted_kinds() {
        assert_eq!(serialize_key("a"), Ok("a".to_owned()));
        assert_eq!(serialize_key(&'c'), Ok("c".to_owned()));
        assert_eq!(serialize_key(&Name("n")), Ok("n".to_owned()));
        assert_eq!(serialize_key(&Kind::Alpha), Ok("Alpha".to_owned()));
    }

    #[test]
    fn rejected_kinds() {
        assert_eq!(serialize_key(&1_u8), Err(NOT_A_STRING));
        assert_eq!(serialize_key(&1.5_f64), Err(NOT_A_STRING));
        assert_eq!(serialize_key(&true), Err(NOT_A_STRING));
        assert_eq!(serialize_key(&()), Err(NOT_A_STRING));
        assert_eq!(serialize_key(&Some("a")), Err(NOT_A_STRING));
        assert_eq!(serialize_key(&Kind::Beta(1)), Err(NOT_A_STRING));
        assert_eq!(serialize_key(&vec![1_u8]), Err(NOT_A_STRING));
        assert_eq!(serialize_key(&BTreeMap::<u8, u8>::new()), Err(NOT_A_STRING));
        assert_eq!(serialize_key(&(1_u8, 2_u8)), Err(NOT_A_STRING));
    }
}
