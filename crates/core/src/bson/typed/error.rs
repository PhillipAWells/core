//! `serde` error trait implementations for [`BsonError`].
//!
//! Every method discards its arguments: an arbitrary `Display`, a key, a type
//! name or an unexpected value can carry data, and `BsonError` stays `Copy`
//! and value-free.

use core::fmt::Display;

use serde::de::{Expected, Unexpected};
use serde::{de, ser};

use crate::bson::BsonError;

/// A `MapAccess` value was requested before a key (or twice for one key).
/// The same error on every map accessor of both read paths.
pub(crate) const ACCESS_ORDER: BsonError = BsonError::Conversion {
    reason: "map value requested without a key",
};

/// A document entry without a key; unreachable for a validated document.
pub(crate) const MISSING_KEY: BsonError = BsonError::Conversion {
    reason: "document entry without a key",
};

impl ser::Error for BsonError {
    fn custom<T: Display>(_msg: T) -> Self {
        Self::Custom
    }
}

impl de::Error for BsonError {
    fn custom<T: Display>(_msg: T) -> Self {
        Self::Custom
    }

    fn invalid_type(_unexpected: Unexpected<'_>, _expected: &dyn Expected) -> Self {
        Self::TypeMismatch
    }

    fn invalid_value(_unexpected: Unexpected<'_>, _expected: &dyn Expected) -> Self {
        Self::InvalidValue { offset: None }
    }

    fn invalid_length(_len: usize, _expected: &dyn Expected) -> Self {
        Self::InvalidLength
    }

    fn unknown_variant(_variant: &str, _expected: &'static [&'static str]) -> Self {
        Self::UnknownVariant
    }

    fn unknown_field(_field: &str, _expected: &'static [&'static str]) -> Self {
        Self::UnknownField
    }

    fn missing_field(field: &'static str) -> Self {
        Self::MissingField { field }
    }

    fn duplicate_field(field: &'static str) -> Self {
        Self::DuplicateField { field }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENTINEL: &str = "SENTINEL-KEY-9137";

    fn clean(error: BsonError) {
        assert!(!error.to_string().contains(SENTINEL), "{error}");
        assert!(!format!("{error:?}").contains(SENTINEL), "{error:?}");
    }

    #[test]
    fn no_argument_text_reaches_display_or_debug() {
        let expected = SENTINEL;
        clean(<BsonError as ser::Error>::custom(SENTINEL));
        clean(<BsonError as de::Error>::custom(SENTINEL));
        clean(<BsonError as de::Error>::invalid_type(
            Unexpected::Str(SENTINEL),
            &expected,
        ));
        clean(<BsonError as de::Error>::invalid_value(
            Unexpected::Str(SENTINEL),
            &expected,
        ));
        clean(<BsonError as de::Error>::invalid_length(7, &expected));
        clean(<BsonError as de::Error>::unknown_variant(SENTINEL, &["a"]));
        clean(<BsonError as de::Error>::unknown_field(SENTINEL, &["a"]));
        clean(<BsonError as de::Error>::missing_field("name"));
        clean(<BsonError as de::Error>::duplicate_field("name"));
    }

    #[test]
    fn mapping() {
        let expected = "x";
        assert_eq!(<BsonError as ser::Error>::custom("m"), BsonError::Custom);
        assert_eq!(<BsonError as de::Error>::custom("m"), BsonError::Custom);
        assert_eq!(
            <BsonError as de::Error>::invalid_type(Unexpected::Bool(true), &expected),
            BsonError::TypeMismatch
        );
        assert_eq!(
            <BsonError as de::Error>::invalid_value(Unexpected::Bool(true), &expected),
            BsonError::InvalidValue { offset: None }
        );
        assert_eq!(
            <BsonError as de::Error>::invalid_length(1, &expected),
            BsonError::InvalidLength
        );
        assert_eq!(
            <BsonError as de::Error>::unknown_variant("v", &[]),
            BsonError::UnknownVariant
        );
        assert_eq!(
            <BsonError as de::Error>::unknown_field("f", &[]),
            BsonError::UnknownField
        );
        assert_eq!(
            <BsonError as de::Error>::missing_field("f"),
            BsonError::MissingField { field: "f" }
        );
        assert_eq!(
            <BsonError as de::Error>::duplicate_field("f"),
            BsonError::DuplicateField { field: "f" }
        );
    }
}
