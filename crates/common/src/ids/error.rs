//! Errors of the id types and the token grammar. None carries the input.

use std::fmt;

/// Why an id could not be parsed or built. The input is never echoed; `index` is a byte offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IdError {
    /// The text has a length the format does not allow.
    InvalidLength {
        /// The input length in bytes.
        length: usize,
    },
    /// The byte at `index` is not allowed there (wrong digit, wrong case, or a hyphen in the
    /// wrong place).
    InvalidCharacter {
        /// The byte offset of the first offending byte.
        index: usize,
    },
    /// A time-ordered id text whose leading character would overflow 128 bits.
    OutOfRange,
    /// A Unix-millisecond timestamp that does not fit in 48 bits.
    TimestampOutOfRange,
    /// The nil UUID, which a strict RFC 9562 parse rejects.
    NilUuid,
    /// UUID variant bits other than `10xx` (this includes the max UUID).
    UnsupportedUuidVariant,
    /// A UUID version outside 1 to 8.
    UnsupportedUuidVersion,
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength { length } => write!(f, "invalid id length {length}"),
            Self::InvalidCharacter { index } => write!(f, "invalid id character at byte {index}"),
            Self::OutOfRange => f.write_str("id value out of range"),
            Self::TimestampOutOfRange => f.write_str("timestamp does not fit in 48 bits"),
            Self::NilUuid => f.write_str("nil uuid is not allowed"),
            Self::UnsupportedUuidVariant => f.write_str("uuid variant is not RFC 9562"),
            Self::UnsupportedUuidVersion => f.write_str("uuid version is not in 1 to 8"),
        }
    }
}

impl std::error::Error for IdError {}

/// Why a string failed a [`TokenRule`](crate::ids::TokenRule). The input is never echoed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TokenError {
    /// The token is shorter than the rule's minimum.
    TooShort {
        /// The rule's minimum length in bytes.
        min: usize,
        /// The token length in bytes.
        length: usize,
    },
    /// The token is longer than the rule's maximum.
    TooLong {
        /// The rule's maximum length in bytes.
        max: usize,
        /// The token length in bytes.
        length: usize,
    },
    /// The first character is not in the rule's first-character class.
    InvalidFirst,
    /// The byte at `index` is not in the rule's class (non-ASCII text is always invalid).
    InvalidCharacter {
        /// The byte offset of the first offending byte.
        index: usize,
    },
}

impl fmt::Display for TokenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { min, length } => {
                write!(
                    f,
                    "token of {length} bytes is shorter than the minimum {min}"
                )
            }
            Self::TooLong { max, length } => {
                write!(
                    f,
                    "token of {length} bytes is longer than the maximum {max}"
                )
            }
            Self::InvalidFirst => f.write_str("token starts with a character that is not allowed"),
            Self::InvalidCharacter { index } => {
                write!(
                    f,
                    "token has a character that is not allowed at byte {index}"
                )
            }
        }
    }
}

impl std::error::Error for TokenError {}

/// An entropy source could not produce random bytes (for example the operating system refused).
///
/// Returned by [`Entropy::try_fill`](crate::ids::Entropy::try_fill). It carries no detail, so a
/// source cannot leak partial output or OS state through it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct EntropyError;

impl EntropyError {
    /// The error value, for [`Entropy`](crate::ids::Entropy) implementations outside this crate.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Default for EntropyError {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for EntropyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("entropy source failed")
    }
}

impl std::error::Error for EntropyError {}
