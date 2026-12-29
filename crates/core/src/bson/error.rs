//! The error type of the codec.

use core::fmt;

use thiserror::Error;

/// A coded, value-free error.
///
/// Every variant carries a fixed reason. The variants of the byte rules carry
/// an `offset`: `Some` byte position in the input (or, for the encoder, in the
/// output written so far), or `None` where no byte position exists (the typed
/// layer's tree and write paths, `BsonDocument` key checks and serde's
/// `invalid_value`). `Display` names the byte only when there is one. No
/// variant carries a key, a value or any input byte, and neither `Display` nor
/// `Debug` output contains one.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{decode, BsonDocument, BsonError, BsonValue, Limits};
///
/// let error = decode(&[1, 2], &Limits::default()).unwrap_err();
/// assert_eq!(error, BsonError::Truncated { offset: Some(0) });
/// assert_eq!(error.to_string(), "input is truncated at byte 0");
///
/// let error = BsonDocument::new().with_field("$a", BsonValue::Null).unwrap_err();
/// assert_eq!(error, BsonError::InvalidKey { offset: None });
/// assert_eq!(error.to_string(), "invalid key");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum BsonError {
    /// The input ends before the structure it declares does.
    #[error("input is truncated{}", At(.offset))]
    Truncated {
        /// Byte offset of the failing read.
        offset: Option<usize>,
    },
    /// Bytes follow the end of the document.
    #[error("trailing bytes after the document{}", At(.offset))]
    TrailingBytes {
        /// Byte offset of the first trailing byte.
        offset: Option<usize>,
    },
    /// A length prefix, terminator, boolean byte or element type byte is wrong.
    #[error("malformed structure{}", At(.offset))]
    Malformed {
        /// Byte offset of the malformed item.
        offset: Option<usize>,
    },
    /// A BSON type or binary subtype outside the accepted table.
    #[error("unsupported type{}", At(.offset))]
    UnsupportedType {
        /// Byte offset of the type byte (or the binary subtype byte).
        offset: Option<usize>,
    },
    /// A valid but non-canonical form: a 64-bit integer holding a 32-bit
    /// value, or an array whose keys are not `"0"`, `"1"`, ... in order.
    #[error("non-canonical encoding{}", At(.offset))]
    NonCanonical {
        /// Byte offset of the offending item.
        offset: Option<usize>,
    },
    /// A document key equals the key before it.
    #[error("duplicate key{}", At(.offset))]
    DuplicateKey {
        /// Byte offset of the key.
        offset: Option<usize>,
    },
    /// A document key sorts before the key before it.
    #[error("key out of order{}", At(.offset))]
    UnsortedKey {
        /// Byte offset of the key.
        offset: Option<usize>,
    },
    /// A key that breaks the field-name rules.
    #[error("invalid key{}", At(.offset))]
    InvalidKey {
        /// Byte offset of the key (`None` when no input position exists).
        offset: Option<usize>,
    },
    /// A key or string that is not valid UTF-8.
    #[error("invalid UTF-8{}", At(.offset))]
    InvalidUtf8 {
        /// Byte offset of the text.
        offset: Option<usize>,
    },
    /// A value that cannot be represented, such as a non-finite double.
    #[error("invalid value{}", At(.offset))]
    InvalidValue {
        /// Byte offset of the value.
        offset: Option<usize>,
    },
    /// Containers are nested deeper than `Limits::max_depth`.
    #[error("nesting depth exceeded{}", At(.offset))]
    DepthExceeded {
        /// Byte offset of the container that is too deep.
        offset: Option<usize>,
    },
    /// The document is larger than `Limits::max_bytes` or has more than
    /// `Limits::max_elements` elements.
    #[error("size limit exceeded{}", At(.offset))]
    SizeExceeded {
        /// Byte offset at which the limit was found to be exceeded.
        offset: Option<usize>,
    },
    /// A path that `PathSet` does not accept.
    #[error("invalid path")]
    InvalidPath,
    /// A value that cannot be converted to a BSON value.
    #[error("conversion failed: {reason}")]
    Conversion {
        /// A fixed reason; never a key or value.
        reason: &'static str,
    },
    /// A user `Serialize` or `Deserialize` implementation reported an error
    /// through `custom`. Its message is discarded because an arbitrary
    /// `Display` can carry a key or a value.
    #[error("custom serde error")]
    Custom,
    /// A value has a different kind than the target type expects.
    #[error("type mismatch")]
    TypeMismatch,
    /// A sequence, tuple or enum document has the wrong number of entries.
    #[error("invalid length")]
    InvalidLength,
    /// A required field of the target type is absent.
    #[error("missing field `{field}`")]
    MissingField {
        /// The field name from the target type; never an input key.
        field: &'static str,
    },
    /// A field of the target type appears twice.
    #[error("duplicate field `{field}`")]
    DuplicateField {
        /// The field name from the target type; never an input key.
        field: &'static str,
    },
    /// A key that the target type does not know (the input name is dropped).
    #[error("unknown field")]
    UnknownField,
    /// An enum variant that the target type does not know (the input name is
    /// dropped).
    #[error("unknown variant")]
    UnknownVariant,
}

impl BsonError {
    /// The variant name in snake case: a closed, value-free label of at most 21 values.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::BsonError;
    ///
    /// assert_eq!(BsonError::Truncated { offset: Some(3) }.kind(), "truncated");
    /// assert_eq!(BsonError::InvalidPath.kind(), "invalid_path");
    /// ```
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Truncated { .. } => "truncated",
            Self::TrailingBytes { .. } => "trailing_bytes",
            Self::Malformed { .. } => "malformed",
            Self::UnsupportedType { .. } => "unsupported_type",
            Self::NonCanonical { .. } => "non_canonical",
            Self::DuplicateKey { .. } => "duplicate_key",
            Self::UnsortedKey { .. } => "unsorted_key",
            Self::InvalidKey { .. } => "invalid_key",
            Self::InvalidUtf8 { .. } => "invalid_utf8",
            Self::InvalidValue { .. } => "invalid_value",
            Self::DepthExceeded { .. } => "depth_exceeded",
            Self::SizeExceeded { .. } => "size_exceeded",
            Self::InvalidPath => "invalid_path",
            Self::Conversion { .. } => "conversion",
            Self::Custom => "custom",
            Self::TypeMismatch => "type_mismatch",
            Self::InvalidLength => "invalid_length",
            Self::MissingField { .. } => "missing_field",
            Self::DuplicateField { .. } => "duplicate_field",
            Self::UnknownField => "unknown_field",
            Self::UnknownVariant => "unknown_variant",
        }
    }
}

/// Formats an optional byte offset as ` at byte N`, or nothing for `None`.
struct At<'a>(&'a Option<usize>);

impl fmt::Display for At<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(offset) => write!(f, " at byte {offset}"),
            None => Ok(()),
        }
    }
}

/// Every variant name of [`BsonError`], in declaration order.
///
/// Built on an exhaustive match that names each variant and its successor, so
/// a new variant does not compile until it is added to the chain. The
/// variant-coverage test of the typed layer checks every name against the
/// errors it produces.
#[cfg(test)]
pub(crate) fn variant_names() -> Vec<&'static str> {
    use BsonError as E;
    let mut names = Vec::new();
    let mut current = Some(E::Truncated { offset: None });
    while let Some(error) = current {
        let (name, next) = match error {
            E::Truncated { .. } => ("Truncated", Some(E::TrailingBytes { offset: None })),
            E::TrailingBytes { .. } => ("TrailingBytes", Some(E::Malformed { offset: None })),
            E::Malformed { .. } => ("Malformed", Some(E::UnsupportedType { offset: None })),
            E::UnsupportedType { .. } => {
                ("UnsupportedType", Some(E::NonCanonical { offset: None }))
            }
            E::NonCanonical { .. } => ("NonCanonical", Some(E::DuplicateKey { offset: None })),
            E::DuplicateKey { .. } => ("DuplicateKey", Some(E::UnsortedKey { offset: None })),
            E::UnsortedKey { .. } => ("UnsortedKey", Some(E::InvalidKey { offset: None })),
            E::InvalidKey { .. } => ("InvalidKey", Some(E::InvalidUtf8 { offset: None })),
            E::InvalidUtf8 { .. } => ("InvalidUtf8", Some(E::InvalidValue { offset: None })),
            E::InvalidValue { .. } => ("InvalidValue", Some(E::DepthExceeded { offset: None })),
            E::DepthExceeded { .. } => ("DepthExceeded", Some(E::SizeExceeded { offset: None })),
            E::SizeExceeded { .. } => ("SizeExceeded", Some(E::InvalidPath)),
            E::InvalidPath => ("InvalidPath", Some(E::Conversion { reason: "" })),
            E::Conversion { .. } => ("Conversion", Some(E::Custom)),
            E::Custom => ("Custom", Some(E::TypeMismatch)),
            E::TypeMismatch => ("TypeMismatch", Some(E::InvalidLength)),
            E::InvalidLength => ("InvalidLength", Some(E::MissingField { field: "" })),
            E::MissingField { .. } => ("MissingField", Some(E::DuplicateField { field: "" })),
            E::DuplicateField { .. } => ("DuplicateField", Some(E::UnknownField)),
            E::UnknownField => ("UnknownField", Some(E::UnknownVariant)),
            E::UnknownVariant => ("UnknownVariant", None),
        };
        // Each name matches the variant's `Debug` output, and no variant is
        // visited twice (which would loop).
        debug_assert!(format!("{error:?}").starts_with(name));
        if names.contains(&name) {
            break;
        }
        names.push(name);
        current = next;
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variant_names_are_distinct_and_complete() {
        let names = variant_names();
        assert_eq!(names.len(), 21, "{names:?}");
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
    }

    #[test]
    fn kind_is_the_snake_case_variant_name() {
        for name in variant_names() {
            let mut snake = String::new();
            for (index, ch) in name.chars().enumerate() {
                if ch.is_ascii_uppercase() && index > 0 {
                    snake.push('_');
                }
                snake.push(ch.to_ascii_lowercase());
            }
            let sample = sample(name);
            assert_eq!(sample.kind(), snake, "{name}");
        }
    }

    fn sample(name: &str) -> BsonError {
        use BsonError as E;
        match name {
            "Truncated" => E::Truncated { offset: None },
            "TrailingBytes" => E::TrailingBytes { offset: None },
            "Malformed" => E::Malformed { offset: None },
            "UnsupportedType" => E::UnsupportedType { offset: None },
            "NonCanonical" => E::NonCanonical { offset: None },
            "DuplicateKey" => E::DuplicateKey { offset: None },
            "UnsortedKey" => E::UnsortedKey { offset: None },
            "InvalidKey" => E::InvalidKey { offset: None },
            "InvalidUtf8" => E::InvalidUtf8 { offset: None },
            "InvalidValue" => E::InvalidValue { offset: None },
            "DepthExceeded" => E::DepthExceeded { offset: None },
            "SizeExceeded" => E::SizeExceeded { offset: None },
            "InvalidPath" => E::InvalidPath,
            "Conversion" => E::Conversion { reason: "" },
            "Custom" => E::Custom,
            "TypeMismatch" => E::TypeMismatch,
            "InvalidLength" => E::InvalidLength,
            "MissingField" => E::MissingField { field: "" },
            "DuplicateField" => E::DuplicateField { field: "" },
            "UnknownField" => E::UnknownField,
            _ => E::UnknownVariant,
        }
    }

    #[test]
    fn display_names_the_byte_only_when_there_is_one() {
        assert_eq!(
            BsonError::Malformed { offset: Some(7) }.to_string(),
            "malformed structure at byte 7"
        );
        assert_eq!(
            BsonError::Malformed { offset: None }.to_string(),
            "malformed structure"
        );
        assert_eq!(
            BsonError::DepthExceeded { offset: Some(0) }.to_string(),
            "nesting depth exceeded at byte 0"
        );
    }
}
