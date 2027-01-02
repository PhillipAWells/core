//! Errors of the typed layer: [`DeError`], [`SerError`] and their kinds.
//!
//! Every error is value-free: serde's `custom` text, the `expecting` text and
//! the offending input are discarded; only fixed kinds, categories, static
//! names and numbers are kept.

use std::fmt;

use ::serde::de::{self, Unexpected};
use ::serde::ser;

use crate::yaml::emit::error::EmitError;
use crate::yaml::error::{LimitKind, YamlError};
use crate::yaml::span::Location;
use crate::yaml::value::{Path, Segment};

/// The shape of a value, as far as an error reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Category {
    /// Null or unit.
    #[error("null")]
    Null,
    /// A boolean.
    #[error("boolean")]
    Boolean,
    /// An integer.
    #[error("integer")]
    Integer,
    /// A floating-point number.
    #[error("float")]
    Float,
    /// A character.
    #[error("char")]
    Char,
    /// A string.
    #[error("string")]
    String,
    /// Bytes.
    #[error("bytes")]
    Bytes,
    /// An option.
    #[error("option")]
    Option,
    /// A newtype struct.
    #[error("newtype")]
    Newtype,
    /// A sequence.
    #[error("sequence")]
    Sequence,
    /// A mapping.
    #[error("mapping")]
    Mapping,
    /// An enum.
    #[error("enum")]
    Enum,
    /// A tagged node.
    #[error("tagged")]
    Tagged,
    /// Anything else.
    #[error("other")]
    Other,
}

impl Category {
    /// The category of serde's `Unexpected`, dropping its content.
    fn of(unexpected: &Unexpected<'_>) -> Self {
        match unexpected {
            Unexpected::Bool(_) => Self::Boolean,
            Unexpected::Unsigned(_) | Unexpected::Signed(_) => Self::Integer,
            Unexpected::Float(_) => Self::Float,
            Unexpected::Char(_) => Self::Char,
            Unexpected::Str(_) => Self::String,
            Unexpected::Bytes(_) => Self::Bytes,
            Unexpected::Unit => Self::Null,
            Unexpected::Option => Self::Option,
            Unexpected::NewtypeStruct => Self::Newtype,
            Unexpected::Seq => Self::Sequence,
            Unexpected::Map => Self::Mapping,
            Unexpected::Enum
            | Unexpected::UnitVariant
            | Unexpected::NewtypeVariant
            | Unexpected::TupleVariant
            | Unexpected::StructVariant => Self::Enum,
            Unexpected::Other(_) => Self::Other,
        }
    }
}

/// What went wrong while reading typed data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DataKind {
    /// The node has the wrong shape for the requested type.
    #[error("type mismatch: found {found}")]
    TypeMismatch {
        /// The expected shape, when known.
        expected: Option<Category>,
        /// The shape found.
        found: Category,
    },
    /// The node has the right shape but an unacceptable value.
    #[error("invalid value: found {found}")]
    InvalidValue {
        /// The shape found.
        found: Category,
    },
    /// A sequence or mapping has the wrong number of items.
    #[error("invalid length {len}")]
    InvalidLength {
        /// The length.
        len: usize,
    },
    /// A required field is absent.
    #[error("missing field `{field}`")]
    MissingField {
        /// The field name.
        field: &'static str,
    },
    /// A field occurs twice.
    #[error("duplicate field `{field}`")]
    DuplicateField {
        /// The field name.
        field: &'static str,
    },
    /// A field the target does not have.
    #[error("unknown field, expected one of {expected:?}")]
    UnknownField {
        /// The fields the target has.
        expected: &'static [&'static str],
    },
    /// A variant the target does not have.
    #[error("unknown variant, expected one of {expected:?}")]
    UnknownVariant {
        /// The variants the target has.
        expected: &'static [&'static str],
    },
    /// A request the layer does not support.
    #[error("unsupported: {what}")]
    Unsupported {
        /// What is unsupported.
        what: &'static str,
    },
    /// A mapping holds the reserved tagged-marker key.
    #[error("reserved key")]
    ReservedKey,
    /// A budget of the typed layer was exceeded.
    #[error("limit exceeded: {0}")]
    Limit(LimitKind),
    /// An error raised by the target type; its message is discarded.
    #[error("custom error")]
    Custom,
}

/// An error from reading typed data.
///
/// `Display` and `Debug` show the kind and the numeric location only; the
/// path is structured data and is never printed.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeError {
    /// Parsing or composing failed; the inner error is unchanged.
    Yaml(YamlError),
    /// The data does not fit the requested type.
    Data {
        /// What went wrong.
        kind: DataKind,
        /// Where, when the data came from text.
        at: Option<Location>,
        /// Steps from the root, outermost first.
        path: Vec<Segment>,
    },
}

impl DeError {
    /// A data error of `kind` with no location and an empty path.
    pub(crate) const fn data(kind: DataKind) -> Self {
        Self::Data {
            kind,
            at: None,
            path: Vec::new(),
        }
    }

    /// The `Unsupported` error used by stubs.
    pub(crate) const fn not_implemented() -> Self {
        Self::data(DataKind::Unsupported {
            what: "not implemented",
        })
    }

    /// Prepends one path step (a no-op for `Yaml`).
    pub(crate) fn push_front(&mut self, segment: Segment) {
        if let Self::Data { path, .. } = self {
            path.insert(0, segment);
        }
    }

    /// Empties the path (a no-op for `Yaml`).
    pub(crate) fn clear_path(&mut self) {
        if let Self::Data { path, .. } = self {
            path.clear();
        }
    }

    /// Sets the location of a `Data` error that has none.
    #[must_use]
    pub(crate) fn with_location(mut self, location: Location) -> Self {
        if let Self::Data { at, .. } = &mut self
            && at.is_none()
        {
            *at = Some(location);
        }
        self
    }

    /// The data error kind, or `None` for a parse or compose error.
    #[must_use]
    pub const fn kind(&self) -> Option<DataKind> {
        match self {
            Self::Data { kind, .. } => Some(*kind),
            Self::Yaml(_) => None,
        }
    }

    /// The location, when known.
    #[must_use]
    pub const fn location(&self) -> Option<Location> {
        match self {
            Self::Data { at, .. } => *at,
            Self::Yaml(error) => error.location(),
        }
    }

    /// The path from the document root to the failing node (empty for `Yaml`).
    #[must_use]
    pub fn path(&self) -> Path {
        let mut out = Path::root();
        if let Self::Data { path, .. } = self {
            for segment in path {
                out = match segment {
                    Segment::Key(key) => out.key(key.clone()),
                    Segment::Index(index) => out.index(*index),
                };
            }
        }
        out
    }
}

impl From<YamlError> for DeError {
    fn from(error: YamlError) -> Self {
        Self::Yaml(error)
    }
}

impl fmt::Display for DeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Yaml(error) => fmt::Display::fmt(error, f),
            Self::Data { kind, at, .. } => {
                write!(f, "{kind}")?;
                if let Some(at) = at {
                    write!(
                        f,
                        " at line {}, column {}",
                        at.position.line, at.position.column
                    )?;
                }
                Ok(())
            }
        }
    }
}

impl fmt::Debug for DeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Yaml(error) => f.debug_tuple("Yaml").field(error).finish(),
            Self::Data { kind, at, path } => f
                .debug_struct("Data")
                .field("kind", kind)
                .field("at", at)
                .field("path_len", &path.len())
                .finish(),
        }
    }
}

impl std::error::Error for DeError {}

impl de::Error for DeError {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self::data(DataKind::Custom)
    }

    fn invalid_type(unexpected: Unexpected<'_>, _expected: &dyn de::Expected) -> Self {
        Self::data(DataKind::TypeMismatch {
            expected: None,
            found: Category::of(&unexpected),
        })
    }

    fn invalid_value(unexpected: Unexpected<'_>, _expected: &dyn de::Expected) -> Self {
        Self::data(DataKind::InvalidValue {
            found: Category::of(&unexpected),
        })
    }

    fn invalid_length(len: usize, _expected: &dyn de::Expected) -> Self {
        Self::data(DataKind::InvalidLength { len })
    }

    fn unknown_variant(_variant: &str, expected: &'static [&'static str]) -> Self {
        Self::data(DataKind::UnknownVariant { expected })
    }

    fn unknown_field(_field: &str, expected: &'static [&'static str]) -> Self {
        Self::data(DataKind::UnknownField { expected })
    }

    fn missing_field(field: &'static str) -> Self {
        Self::data(DataKind::MissingField { field })
    }

    fn duplicate_field(field: &'static str) -> Self {
        Self::data(DataKind::DuplicateField { field })
    }
}

/// What went wrong while serializing to a `Value` or to text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SerKind {
    /// An error raised by the serialized type; its message is discarded.
    #[error("custom error")]
    Custom,
    /// A value the layer cannot represent.
    #[error("unsupported: {what}")]
    Unsupported {
        /// What is unsupported.
        what: &'static str,
    },
    /// A mapping key occurs twice.
    #[error("duplicate key")]
    DuplicateKey,
    /// A budget was exceeded.
    #[error("limit exceeded: {0}")]
    Limit(LimitKind),
    /// A malformed tagged-value marker.
    #[error("malformed tagged marker")]
    Marker,
    /// A mapping key or variant key is the reserved key of the tagged marker,
    /// `$pawells-yaml::tagged`, which typed reads reject. `#[serde(flatten)]` on a
    /// tagged node produces it.
    #[error("reserved key")]
    ReservedKey,
    /// The serialized value could not be written as YAML text: it is outside
    /// what the emitter can write, or the text is beyond a limit. Only
    /// [`to_string`](crate::yaml::to_string) and
    /// [`to_string_with`](crate::yaml::to_string_with) return it.
    #[error("emit failed: {0}")]
    Emit(EmitError),
}

/// An error from serializing to a `Value` or to text. It never carries data.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SerError {
    /// The serialization failed.
    #[error("{kind}")]
    Serialize {
        /// What went wrong.
        kind: SerKind,
    },
}

impl SerError {
    /// An error of `kind`.
    pub(crate) const fn new(kind: SerKind) -> Self {
        Self::Serialize { kind }
    }

    /// The kind of the error.
    #[must_use]
    pub const fn kind(&self) -> SerKind {
        match self {
            Self::Serialize { kind } => *kind,
        }
    }
}

impl ser::Error for SerError {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self::new(SerKind::Custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::span::{Position, Span};
    use ::serde::de::Error as _;
    use ::serde::ser::Error as _;

    const SENTINEL: &str = "SENTINEL-4f9a";

    fn kind(e: &DeError) -> DataKind {
        e.kind().expect("data error")
    }

    fn all_errors() -> Vec<DeError> {
        let expected: &dyn de::Expected = &SENTINEL;
        vec![
            DeError::custom(SENTINEL),
            DeError::invalid_type(Unexpected::Str(SENTINEL), expected),
            DeError::invalid_value(Unexpected::Other(SENTINEL), expected),
            DeError::invalid_length(3, expected),
            DeError::unknown_variant(SENTINEL, &["a", "b"]),
            DeError::unknown_field(SENTINEL, &["a"]),
            DeError::missing_field("name"),
            DeError::duplicate_field("name"),
        ]
    }

    #[test]
    fn every_method_maps_to_its_kind() {
        let expected: &dyn de::Expected = &SENTINEL;
        assert_eq!(kind(&DeError::custom("x")), DataKind::Custom);
        assert_eq!(
            kind(&DeError::invalid_type(Unexpected::Bool(true), expected)),
            DataKind::TypeMismatch {
                expected: None,
                found: Category::Boolean
            }
        );
        assert_eq!(
            kind(&DeError::invalid_value(Unexpected::Unsigned(7), expected)),
            DataKind::InvalidValue {
                found: Category::Integer
            }
        );
        assert_eq!(
            kind(&DeError::invalid_length(9, expected)),
            DataKind::InvalidLength { len: 9 }
        );
        assert_eq!(
            kind(&DeError::unknown_variant("v", &["a"])),
            DataKind::UnknownVariant { expected: &["a"] }
        );
        assert_eq!(
            kind(&DeError::unknown_field("f", &["a", "b"])),
            DataKind::UnknownField {
                expected: &["a", "b"]
            }
        );
        assert_eq!(
            kind(&DeError::missing_field("m")),
            DataKind::MissingField { field: "m" }
        );
        assert_eq!(
            kind(&DeError::duplicate_field("d")),
            DataKind::DuplicateField { field: "d" }
        );
        assert_eq!(SerError::custom("x"), SerError::new(SerKind::Custom));
    }

    #[test]
    fn unexpected_categories() {
        let pairs = [
            (Unexpected::Signed(-1), Category::Integer),
            (Unexpected::Float(1.0), Category::Float),
            (Unexpected::Char('c'), Category::Char),
            (Unexpected::Bytes(b"b"), Category::Bytes),
            (Unexpected::Unit, Category::Null),
            (Unexpected::Option, Category::Option),
            (Unexpected::NewtypeStruct, Category::Newtype),
            (Unexpected::Seq, Category::Sequence),
            (Unexpected::Map, Category::Mapping),
            (Unexpected::UnitVariant, Category::Enum),
            (Unexpected::Other("o"), Category::Other),
        ];
        for (unexpected, category) in pairs {
            assert_eq!(Category::of(&unexpected), category);
        }
    }

    #[test]
    fn sentinel_never_appears_in_display_or_debug() {
        for mut error in all_errors() {
            error.push_front(Segment::Key(SENTINEL.to_owned()));
            error = error.with_location(Location::new(Span::new(1, 2), Position::new(3, 4)));
            let shown = format!("{error} {error:?} {:?} {:?}", error.kind(), error.path());
            assert!(!shown.contains(SENTINEL), "{shown}");
        }
        let ser = SerError::custom(SENTINEL);
        assert!(!format!("{ser} {ser:?}").contains(SENTINEL));
    }

    #[test]
    fn emit_kind_shows_the_emit_error() {
        let error = SerError::new(SerKind::Emit(EmitError::NestedTag));
        assert_eq!(error.to_string(), "emit failed: nested tag");
        assert_eq!(error.kind(), SerKind::Emit(EmitError::NestedTag));
    }

    #[test]
    fn path_operations() {
        let mut error = DeError::data(DataKind::Custom);
        error.push_front(Segment::Index(2));
        error.push_front(Segment::Key("k".to_owned()));
        assert_eq!(error.path(), Path::root().key("k").index(2));
        error.clear_path();
        assert!(error.path().is_empty());
    }

    #[test]
    fn with_location_keeps_an_existing_location() {
        let first = Location::new(Span::new(0, 1), Position::new(1, 1));
        let second = Location::new(Span::new(5, 6), Position::new(2, 3));
        let error = DeError::data(DataKind::Custom)
            .with_location(first)
            .with_location(second);
        assert_eq!(error.location(), Some(first));
        assert!(error.to_string().contains("line 1, column 1"));
    }

    #[test]
    fn yaml_error_converts_unchanged() {
        let yaml =
            crate::yaml::parse("a: [", &crate::yaml::Options::new()).expect_err("syntax error");
        let error = DeError::from(yaml.clone());
        assert_eq!(error, DeError::Yaml(yaml.clone()));
        assert_eq!(error.to_string(), yaml.to_string());
        assert_eq!(error.location(), yaml.location());
        assert_eq!(error.kind(), None);
        let mut moved = error.clone();
        moved.push_front(Segment::Index(0));
        moved.clear_path();
        assert_eq!(moved, error);
    }
}
