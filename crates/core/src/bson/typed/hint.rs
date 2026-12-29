//! The strict deserialization hint table, shared by both read paths.

use crate::bson::BsonError;

/// The kind of a BSON value, one per variant of the value model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Null,
    Bool,
    Int,
    Double,
    String,
    Binary,
    DateTime,
    Array,
    Document,
}

/// What a `Deserializer::deserialize_*` method asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hint {
    /// `deserialize_bool`.
    Bool,
    /// `deserialize_i*` and `deserialize_u*`.
    Integer,
    /// `deserialize_f32` and `deserialize_f64`.
    Float,
    /// `deserialize_str`, `deserialize_string` and `deserialize_identifier`.
    Text,
    /// `deserialize_char` (the caller also checks for exactly one scalar).
    Char,
    /// `deserialize_bytes` and `deserialize_byte_buf`.
    Bytes,
    /// `deserialize_option`: Null is none, anything else is some.
    Option,
    /// `deserialize_unit` and `deserialize_unit_struct`.
    Unit,
    /// `deserialize_seq`, `deserialize_tuple` and `deserialize_tuple_struct`.
    Seq,
    /// `deserialize_map` and `deserialize_struct`.
    Map,
    /// `deserialize_struct` under the `DateTime` marker name.
    DateTime,
    /// `deserialize_enum`: a String or a Document.
    Enum,
}

/// Checks that `kind` satisfies `hint`. Nothing is coerced.
///
/// # Errors
///
/// `TypeMismatch` when the kind does not satisfy the hint.
pub(crate) fn expect(hint: Hint, kind: Kind) -> Result<(), BsonError> {
    let ok = match hint {
        Hint::Option => true,
        Hint::Bool => kind == Kind::Bool,
        Hint::Integer => kind == Kind::Int,
        Hint::Float => kind == Kind::Double,
        Hint::Text | Hint::Char => kind == Kind::String,
        Hint::Bytes => kind == Kind::Binary,
        Hint::Unit => kind == Kind::Null,
        Hint::Seq => kind == Kind::Array,
        Hint::Map => kind == Kind::Document,
        Hint::DateTime => kind == Kind::DateTime,
        Hint::Enum => matches!(kind, Kind::String | Kind::Document),
    };
    if ok {
        Ok(())
    } else {
        Err(BsonError::TypeMismatch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [Kind; 9] = [
        Kind::Null,
        Kind::Bool,
        Kind::Int,
        Kind::Double,
        Kind::String,
        Kind::Binary,
        Kind::DateTime,
        Kind::Array,
        Kind::Document,
    ];

    fn accepted(hint: Hint) -> Vec<Kind> {
        KINDS
            .iter()
            .copied()
            .filter(|kind| expect(hint, *kind).is_ok())
            .collect()
    }

    #[test]
    fn every_hint_against_every_kind() {
        assert_eq!(accepted(Hint::Bool), [Kind::Bool]);
        assert_eq!(accepted(Hint::Integer), [Kind::Int]);
        assert_eq!(accepted(Hint::Float), [Kind::Double]);
        assert_eq!(accepted(Hint::Text), [Kind::String]);
        assert_eq!(accepted(Hint::Char), [Kind::String]);
        assert_eq!(accepted(Hint::Bytes), [Kind::Binary]);
        assert_eq!(accepted(Hint::Unit), [Kind::Null]);
        assert_eq!(accepted(Hint::Seq), [Kind::Array]);
        assert_eq!(accepted(Hint::Map), [Kind::Document]);
        assert_eq!(accepted(Hint::DateTime), [Kind::DateTime]);
        assert_eq!(accepted(Hint::Enum), [Kind::String, Kind::Document]);
        assert_eq!(accepted(Hint::Option), KINDS);
    }

    #[test]
    fn mismatch_is_type_mismatch() {
        assert_eq!(expect(Hint::Float, Kind::Int), Err(BsonError::TypeMismatch));
        assert_eq!(
            expect(Hint::Integer, Kind::Double),
            Err(BsonError::TypeMismatch)
        );
        assert_eq!(
            expect(Hint::Integer, Kind::DateTime),
            Err(BsonError::TypeMismatch)
        );
    }
}
