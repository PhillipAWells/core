//! The decode error shared by every encoding.

use std::fmt;

/// Why a decode failed. The input is never echoed; positions are byte offsets into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EncodingError {
    /// The input length is not valid for the encoding (for hex, it is odd; for base64, not a multiple of 4; for base64url, 1 modulo 4).
    InvalidLength {
        /// The input length in bytes.
        length: usize,
    },
    /// The byte at `index` is outside the encoding's alphabet.
    InvalidCharacter {
        /// The byte offset of the first offending byte.
        index: usize,
    },
    /// Base64 padding is misplaced: a `=` where a symbol is required, or a lone `=` before a
    /// symbol. `index` is the byte offset of the offending byte.
    InvalidPadding {
        /// The byte offset of the offending byte.
        index: usize,
    },
    /// The unused trailing bits of the last base64 group are not zero. `index` is the byte
    /// offset of the symbol that carries them.
    NonCanonical {
        /// The byte offset of the symbol that carries the non-zero bits.
        index: usize,
    },
    /// The input would decode to more than the permitted number of bytes (`base64url::decode_bounded`).
    TooLarge {
        /// The permitted decoded length in bytes.
        max: usize,
    },
}

impl fmt::Display for EncodingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength { length } => {
                write!(f, "invalid encoded length {length}")
            }
            Self::InvalidCharacter { index } => {
                write!(f, "invalid character at byte {index}")
            }
            Self::InvalidPadding { index } => {
                write!(f, "invalid padding at byte {index}")
            }
            Self::NonCanonical { index } => {
                write!(f, "non-zero trailing bits at byte {index}")
            }
            Self::TooLarge { max } => {
                write!(f, "decoded length exceeds {max} bytes")
            }
        }
    }
}

impl std::error::Error for EncodingError {}
