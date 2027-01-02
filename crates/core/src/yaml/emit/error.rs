//! [`EmitError`].

use crate::yaml::error::LimitKind;

/// Why a value cannot be written as YAML.
///
/// The error is value-free: neither `Display` nor `Debug` output contains a
/// key, a value or a tag. It carries no location and no path.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{EmitError, LimitKind};
///
/// let error = EmitError::Limit(LimitKind::Depth);
/// assert_eq!(error.to_string(), "limit exceeded: nesting too deep");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EmitError {
    /// A tag that no written form resolves back to: the empty tag, the tag
    /// `!`, one of the core tags `str`, `int`, `float`, `bool`, `null`, `map`
    /// and `seq`, or another tag, not starting with `!`, that has no `!!` form
    /// and holds a character that is not legal in a verbatim tag.
    #[error("unsupported tag")]
    UnsupportedTag,
    /// A tagged null, bool or number. Under such a tag a scalar reads back as
    /// a string, so its type cannot be written.
    #[error("tagged null, bool or number")]
    TaggedScalar,
    /// A tagged value whose inner value is tagged too.
    #[error("nested tag")]
    NestedTag,
    /// A mapping with two keys that become equal when every `NaN` in them, at
    /// any depth, is replaced by `f64::NAN`. Both would be written as the same
    /// key.
    #[error("duplicate mapping key")]
    DuplicateKey,
    /// A limit was exceeded. [`LimitKind::Bytes`] ("text too large") means
    /// the output here.
    #[error("limit exceeded: {0}")]
    Limit(LimitKind),
    /// A broken internal invariant; never expected for any input.
    #[error("internal invariant violated")]
    Internal,
}

impl EmitError {
    /// The variant name in snake case: a closed, value-free label.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{EmitError, LimitKind};
    ///
    /// assert_eq!(EmitError::Limit(LimitKind::Depth).kind(), "limit");
    /// assert_eq!(EmitError::NestedTag.kind(), "nested_tag");
    /// ```
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::UnsupportedTag => "unsupported_tag",
            Self::TaggedScalar => "tagged_scalar",
            Self::NestedTag => "nested_tag",
            Self::DuplicateKey => "duplicate_key",
            Self::Limit(_) => "limit",
            Self::Internal => "internal",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EmitError, LimitKind};

    #[test]
    fn display_is_fixed() {
        let table = [
            (EmitError::UnsupportedTag, "unsupported tag"),
            (EmitError::TaggedScalar, "tagged null, bool or number"),
            (EmitError::NestedTag, "nested tag"),
            (EmitError::DuplicateKey, "duplicate mapping key"),
            (
                EmitError::Limit(LimitKind::Nodes),
                "limit exceeded: too many nodes",
            ),
            (EmitError::Internal, "internal invariant violated"),
        ];
        for (error, text) in table {
            assert_eq!(error.to_string(), text);
        }
    }
}
