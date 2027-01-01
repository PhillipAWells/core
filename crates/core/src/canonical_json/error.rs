use core::fmt;

/// Why a JSON text has no canonical form. The input is never echoed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CanonicalJsonError {
    /// The text is not valid JSON (RFC 8259).
    Syntax,
    /// Arrays and objects are nested deeper than [`MAX_DEPTH`](super::MAX_DEPTH).
    TooDeep,
    /// An object has the same key twice, compared after resolving escapes.
    DuplicateKey,
    /// A string has a `\u` escape for half of a surrogate pair.
    LoneSurrogate,
    /// An integer is beyond [`MAX_INTEGER`](super::MAX_INTEGER) in magnitude.
    IntegerOutOfRange,
    /// A number with a fraction or exponent is too large for a 64-bit float.
    NumberOutOfRange,
}

impl fmt::Display for CanonicalJsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Syntax => "invalid JSON",
            Self::TooDeep => "JSON is nested too deeply",
            Self::DuplicateKey => "JSON object has a duplicate key",
            Self::LoneSurrogate => "JSON string has a lone surrogate",
            Self::IntegerOutOfRange => "JSON integer is out of range",
            Self::NumberOutOfRange => "JSON number is out of range",
        })
    }
}

impl std::error::Error for CanonicalJsonError {}
