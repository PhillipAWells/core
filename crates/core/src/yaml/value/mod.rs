//! Dynamic value model: [`Value`], [`Number`], [`Mapping`], [`Tag`] and [`Path`].

use std::fmt;

mod mapping;
mod number;
mod tag;

pub use mapping::Mapping;
pub use number::Number;
pub use tag::{Tag, Tagged};

/// A YAML value under the core schema.
///
/// A tree: aliases are expanded by copying. Comparison is semantic and total
/// (see [`Number`] and [`Mapping`]); variants order as declared. `Hash`
/// agrees with equality, so a `Value` can key a `HashMap` or `HashSet`; the
/// lazy lookup index inside [`Mapping`] takes no part in `Hash` or `Eq`, so
/// clippy's `mutable_key_type` warning on such a set is a false positive.
/// `Debug` output is redacted: kind and length only, never content.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::Value;
///
/// let value = Value::from("secret");
/// assert_eq!(value.as_str(), Some("secret"));
/// assert_eq!(format!("{value:?}"), "String(<len 6>)");
/// ```
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Value {
    /// The null scalar.
    Null,
    /// A boolean.
    Bool(bool),
    /// A number.
    Number(Number),
    /// A string.
    String(String),
    /// A sequence.
    Sequence(Vec<Value>),
    /// A mapping.
    Mapping(Mapping),
    /// A value with a tag the core schema does not interpret.
    Tagged(Box<Tagged>),
}

impl Value {
    /// Whether the value is null.
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// The boolean, if this is one.
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The number, if this is one.
    #[must_use]
    pub const fn as_number(&self) -> Option<&Number> {
        match self {
            Self::Number(value) => Some(value),
            _ => None,
        }
    }

    /// The string, if this is one.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    /// The items, if this is a sequence.
    #[must_use]
    pub fn as_sequence(&self) -> Option<&[Value]> {
        match self {
            Self::Sequence(items) => Some(items),
            _ => None,
        }
    }

    /// The mapping, if this is one.
    #[must_use]
    pub const fn as_mapping(&self) -> Option<&Mapping> {
        match self {
            Self::Mapping(value) => Some(value),
            _ => None,
        }
    }

    /// The tagged value, if this is one.
    #[must_use]
    pub fn as_tagged(&self) -> Option<&Tagged> {
        match self {
            Self::Tagged(value) => Some(value),
            _ => None,
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("Null"),
            Self::Bool(_) => f.write_str("Bool(<redacted>)"),
            Self::Number(_) => f.write_str("Number(<redacted>)"),
            Self::String(text) => write!(f, "String(<len {}>)", text.len()),
            Self::Sequence(items) => write!(f, "Sequence(<len {}>)", items.len()),
            Self::Mapping(map) => write!(f, "Mapping(<len {}>)", map.len()),
            Self::Tagged(_) => f.write_str("Tagged(<redacted>)"),
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Number(Number::from_i64(value))
    }
}

impl From<u64> for Value {
    fn from(value: u64) -> Self {
        Self::Number(Number::from_u64(value))
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Number(Number::from_f64(value))
    }
}

impl From<Number> for Value {
    fn from(value: Number) -> Self {
        Self::Number(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<Vec<Value>> for Value {
    fn from(value: Vec<Value>) -> Self {
        Self::Sequence(value)
    }
}

impl From<Mapping> for Value {
    fn from(value: Mapping) -> Self {
        Self::Mapping(value)
    }
}

impl From<Tagged> for Value {
    fn from(value: Tagged) -> Self {
        Self::Tagged(Box::new(value))
    }
}

/// One step of a [`Path`]: a mapping key or a sequence index.
///
/// `Debug` output is redacted.
#[derive(Clone, PartialEq, Eq)]
pub enum Segment {
    /// A string key of a mapping.
    Key(String),
    /// A zero-based index of a sequence.
    Index(usize),
}

impl fmt::Debug for Segment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key(_) => f.write_str("Key(<redacted>)"),
            Self::Index(_) => f.write_str("Index(<redacted>)"),
        }
    }
}

/// An address inside a document: a list of [`Segment`]s from the root.
///
/// `Debug` output shows only the segment count.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{Path, Segment};
///
/// let path = Path::root().key("jobs").index(0);
/// assert_eq!(path.len(), 2);
/// assert_eq!(path.segments().first(), Some(&Segment::Key("jobs".to_owned())));
/// assert!(Path::root().is_empty());
/// ```
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Path(Vec<Segment>);

impl Path {
    /// The empty path, addressing the document root.
    #[must_use]
    pub const fn root() -> Self {
        Self(Vec::new())
    }

    /// This path extended by a mapping key.
    #[must_use]
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.0.push(Segment::Key(key.into()));
        self
    }

    /// This path extended by a sequence index.
    #[must_use]
    pub fn index(mut self, index: usize) -> Self {
        self.0.push(Segment::Index(index));
        self
    }

    /// The segments from the root.
    #[must_use]
    pub fn segments(&self) -> &[Segment] {
        &self.0
    }

    /// The number of segments.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether this is the root path.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Path {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Path(<len {}>)", self.0.len())
    }
}
