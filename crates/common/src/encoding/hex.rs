//! Hexadecimal (RFC 4648 base16).
//!
//! Not constant-time: encoding indexes a table by each nibble and decoding branches on each
//! byte (see the module-level Security note).

use super::EncodingError;

const LOWER: &[u8; 16] = b"0123456789abcdef";
const UPPER: &[u8; 16] = b"0123456789ABCDEF";

fn encode_with(bytes: &[u8], table: &[u8; 16]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for &b in bytes {
        out.push(char::from(
            table.get(usize::from(b >> 4)).copied().unwrap_or(b'0'),
        ));
        out.push(char::from(
            table.get(usize::from(b & 0x0f)).copied().unwrap_or(b'0'),
        ));
    }
    out
}

/// Encodes `bytes` as lowercase hex, two characters per byte.
///
/// ```
/// assert_eq!(pawells_common::encoding::hex::encode(&[0x00, 0xff, 0x1a]), "00ff1a");
/// ```
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
    encode_with(bytes, LOWER)
}

/// Encodes `bytes` as uppercase hex (the RFC 4648 spelling).
///
/// ```
/// assert_eq!(pawells_common::encoding::hex::encode_upper(&[0xab]), "AB");
/// ```
#[must_use]
pub fn encode_upper(bytes: &[u8]) -> String {
    encode_with(bytes, UPPER)
}

/// The value of one hex digit, either case, or `None`.
pub(crate) fn nibble(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Decodes hex text, accepting upper and lower case digits.
///
/// # Errors
///
/// [`EncodingError::InvalidLength`] when the length is odd, otherwise
/// [`EncodingError::InvalidCharacter`] for the first byte that is not a hex digit (whitespace,
/// a `0x` prefix and separators are rejected).
///
/// ```
/// use pawells_common::encoding::{EncodingError, hex};
///
/// assert_eq!(hex::decode("00Ff")?, [0x00, 0xff]);
/// assert_eq!(hex::decode("0g"), Err(EncodingError::InvalidCharacter { index: 1 }));
/// # Ok::<(), EncodingError>(())
/// ```
pub fn decode(text: &str) -> Result<Vec<u8>, EncodingError> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(EncodingError::InvalidLength {
            length: bytes.len(),
        });
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let (pairs, _) = bytes.as_chunks::<2>();
    for (i, &[h, l]) in pairs.iter().enumerate() {
        let base = i.saturating_mul(2);
        match (nibble(h), nibble(l)) {
            (Some(h), Some(l)) => out.push((h << 4) | l),
            (None, _) => return Err(EncodingError::InvalidCharacter { index: base }),
            (_, None) => {
                return Err(EncodingError::InvalidCharacter {
                    index: base.saturating_add(1),
                });
            }
        }
    }
    Ok(out)
}
