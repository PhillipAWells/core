//! Resolved tags and tagged values.

use std::fmt;

use super::Value;

/// A resolved tag: the text after tag-handle expansion.
///
/// `!reference` stays `!reference`; `!!foo` is `tag:yaml.org,2002:foo`.
/// `Debug` output is redacted.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::Tag;
///
/// let tag = Tag::new("!reference");
/// assert_eq!(tag.as_str(), "!reference");
/// assert_eq!(format!("{tag:?}"), "Tag(<redacted>)");
/// ```
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tag(String);

impl Tag {
    /// A tag from its resolved text.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    /// The resolved tag text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tag(<redacted>)")
    }
}

/// A value carrying a tag the core schema does not interpret.
///
/// `Debug` output is redacted.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{Tag, Tagged, Value};
///
/// let tagged = Tagged::new(Tag::new("!reference"), Value::Null);
/// assert_eq!(tagged.tag().as_str(), "!reference");
/// assert_eq!(tagged.value(), &Value::Null);
/// ```
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tagged {
    tag: Tag,
    value: Value,
}

impl Tagged {
    /// Pairs a tag with its value.
    #[must_use]
    pub const fn new(tag: Tag, value: Value) -> Self {
        Self { tag, value }
    }

    /// The tag.
    #[must_use]
    pub const fn tag(&self) -> &Tag {
        &self.tag
    }

    /// The tagged value.
    #[must_use]
    pub const fn value(&self) -> &Value {
        &self.value
    }

    /// Splits into tag and value.
    #[must_use]
    pub fn into_parts(self) -> (Tag, Value) {
        (self.tag, self.value)
    }
}

impl fmt::Debug for Tagged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Tagged(<redacted>)")
    }
}
