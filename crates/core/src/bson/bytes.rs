//! Binary (subtype 0) fields for serde.
//!
//! A plain `Vec<u8>` or `&[u8]` is a serde sequence and is written as an Array
//! of Int. To write Binary, add `#[serde(with = "pawells_core::bson::bytes")]` to a
//! `Vec<u8>`, or `#[serde(serialize_with = "pawells_core::bson::bytes::serialize")]` to a
//! `&[u8]`. On read, a borrowed `&'de [u8]` field of `from_slice` is filled from
//! Binary and needs no attribute.
//!
//! # Examples
//!
//! ```
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct Blob {
//!     // Stored as Binary (subtype 0), copied on read.
//!     #[serde(with = "pawells_core::bson::bytes")]
//!     owned: Vec<u8>,
//! }
//!
//! #[derive(Serialize, Deserialize)]
//! struct View<'a> {
//!     // Written as Binary through `serialize_with`; read borrowed from the
//!     // input slice, no read attribute needed.
//!     #[serde(serialize_with = "pawells_core::bson::bytes::serialize")]
//!     borrowed: &'a [u8],
//! }
//! ```

use core::fmt;

use serde::Serializer;
use serde::de::{self, Deserializer, Visitor};

/// Serializes `value` as Binary.
///
/// # Errors
///
/// The serializer's error.
pub fn serialize<S, T>(value: &T, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
    T: AsRef<[u8]> + ?Sized,
{
    serializer.serialize_bytes(value.as_ref())
}

struct BytesVisitor;

impl Visitor<'_> for BytesVisitor {
    type Value = Vec<u8>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("binary data")
    }

    fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Vec<u8>, E> {
        Ok(v.to_vec())
    }

    fn visit_borrowed_bytes<E: de::Error>(self, v: &[u8]) -> Result<Vec<u8>, E> {
        Ok(v.to_vec())
    }

    fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<Vec<u8>, E> {
        Ok(v)
    }
}

/// Deserializes Binary into a `Vec<u8>`.
///
/// # Errors
///
/// The deserializer's error, for example a type mismatch for a non-Binary
/// value.
pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    deserializer.deserialize_byte_buf(BytesVisitor)
}

#[cfg(test)]
mod tests {
    use serde::de::IntoDeserializer;
    use serde::de::value::{
        BorrowedBytesDeserializer, BytesDeserializer, Error as ValueError, I64Deserializer,
    };

    use super::*;

    #[test]
    fn accepts_borrowed_and_transient_bytes() {
        let borrowed = BorrowedBytesDeserializer::<ValueError>::new(&[1, 2, 3]);
        assert_eq!(deserialize(borrowed).unwrap(), vec![1, 2, 3]);
        let transient: BytesDeserializer<'_, ValueError> = [4_u8, 5][..].into_deserializer();
        assert_eq!(deserialize(transient).unwrap(), vec![4, 5]);
    }

    #[test]
    fn rejects_non_bytes() {
        let value: I64Deserializer<ValueError> = 7_i64.into_deserializer();
        assert!(deserialize(value).is_err());
    }
}
