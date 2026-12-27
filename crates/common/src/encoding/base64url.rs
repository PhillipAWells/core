//! Base64url, the URL-safe alphabet without padding (RFC 4648 section 5).
//!
//! Not constant-time: encoding indexes a table by each sextet and decoding branches on each
//! byte (see the module-level Security note). Decoding is strict: padding, the standard
//! alphabet's `+` and `/`, whitespace and non-zero trailing bits are errors.

use super::EncodingError;

const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn ch(sextet: u8) -> char {
    char::from(TABLE.get(usize::from(sextet & 63)).copied().unwrap_or(b'A'))
}

/// Encodes `bytes` as unpadded base64url.
///
/// ```
/// assert_eq!(pawells_common::encoding::base64url::encode_unpadded(&[0xfb, 0xff]), "-_8");
/// ```
#[must_use]
pub fn encode_unpadded(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3).saturating_mul(4));
    let (full, rest) = bytes.as_chunks::<3>();
    for &[a, b, c] in full {
        out.push(ch(a >> 2));
        out.push(ch(((a & 0x03) << 4) | (b >> 4)));
        out.push(ch(((b & 0x0f) << 2) | (c >> 6)));
        out.push(ch(c));
    }
    match *rest {
        [a] => {
            out.push(ch(a >> 2));
            out.push(ch((a & 0x03) << 4));
        }
        [a, b] => {
            out.push(ch(a >> 2));
            out.push(ch(((a & 0x03) << 4) | (b >> 4)));
            out.push(ch((b & 0x0f) << 2));
        }
        _ => {}
    }
    out
}

/// The value of one alphabet character, or the error for the byte at `index`.
fn symbol(c: u8, index: usize) -> Result<u8, EncodingError> {
    match c {
        b'A'..=b'Z' => Ok(c - b'A'),
        b'a'..=b'z' => Ok(c - b'a' + 26),
        b'0'..=b'9' => Ok(c - b'0' + 52),
        b'-' => Ok(62),
        b'_' => Ok(63),
        b'=' => Err(EncodingError::InvalidPadding { index }),
        _ => Err(EncodingError::InvalidCharacter { index }),
    }
}

/// The decoded length of `len` encoded bytes, or `None` when no input has that length.
fn decoded_len(len: usize) -> Option<usize> {
    let tail = match len % 4 {
        0 => 0,
        2 => 1,
        3 => 2,
        _ => return None,
    };
    Some((len / 4).saturating_mul(3).saturating_add(tail))
}

/// Decodes unpadded base64url strictly.
///
/// # Errors
///
/// [`EncodingError::InvalidLength`] when the length leaves a single symbol in the last group;
/// [`EncodingError::InvalidPadding`] for any `=`; [`EncodingError::InvalidCharacter`] for a byte
/// outside the alphabet (the standard `+` and `/` and whitespace included);
/// [`EncodingError::NonCanonical`] when the unused trailing bits of the last group are not zero.
///
/// ```
/// use pawells_common::encoding::{EncodingError, base64url};
///
/// assert_eq!(base64url::decode("-_8")?, [0xfb, 0xff]);
/// assert_eq!(base64url::decode("Zg=="), Err(EncodingError::InvalidPadding { index: 2 }));
/// # Ok::<(), EncodingError>(())
/// ```
pub fn decode(text: &str) -> Result<Vec<u8>, EncodingError> {
    decode_inner(text, usize::MAX)
}

/// Decodes unpadded base64url strictly, refusing input that would decode to more than
/// `max_decoded` bytes.
///
/// The bound is checked from the input length before any allocation.
///
/// # Errors
///
/// [`EncodingError::TooLarge`] when the decoded length would exceed `max_decoded`; otherwise the
/// errors of [`decode`]. A length error is reported before the size check.
///
/// ```
/// use pawells_common::encoding::{EncodingError, base64url};
///
/// assert_eq!(base64url::decode_bounded("Zm9v", 3)?, b"foo");
/// assert_eq!(
///     base64url::decode_bounded("Zm9vYg", 3),
///     Err(EncodingError::TooLarge { max: 3 })
/// );
/// # Ok::<(), EncodingError>(())
/// ```
pub fn decode_bounded(text: &str, max_decoded: usize) -> Result<Vec<u8>, EncodingError> {
    decode_inner(text, max_decoded)
}

fn decode_inner(text: &str, max_decoded: usize) -> Result<Vec<u8>, EncodingError> {
    let bytes = text.as_bytes();
    let Some(total) = decoded_len(bytes.len()) else {
        return Err(EncodingError::InvalidLength {
            length: bytes.len(),
        });
    };
    if total > max_decoded {
        return Err(EncodingError::TooLarge { max: max_decoded });
    }
    let mut out = Vec::with_capacity(total);
    let (chunks, rest) = bytes.as_chunks::<4>();
    for (i, &[c0, c1, c2, c3]) in chunks.iter().enumerate() {
        let base = i.saturating_mul(4);
        let s0 = symbol(c0, base)?;
        let s1 = symbol(c1, base.saturating_add(1))?;
        let s2 = symbol(c2, base.saturating_add(2))?;
        let s3 = symbol(c3, base.saturating_add(3))?;
        out.push((s0 << 2) | (s1 >> 4));
        out.push((s1 << 4) | (s2 >> 2));
        out.push((s2 << 6) | s3);
    }
    let base = chunks.len().saturating_mul(4);
    match *rest {
        [c0, c1] => {
            let s0 = symbol(c0, base)?;
            let s1 = symbol(c1, base.saturating_add(1))?;
            if s1 & 0x0f != 0 {
                return Err(EncodingError::NonCanonical {
                    index: base.saturating_add(1),
                });
            }
            out.push((s0 << 2) | (s1 >> 4));
        }
        [c0, c1, c2] => {
            let s0 = symbol(c0, base)?;
            let s1 = symbol(c1, base.saturating_add(1))?;
            let s2 = symbol(c2, base.saturating_add(2))?;
            if s2 & 0x03 != 0 {
                return Err(EncodingError::NonCanonical {
                    index: base.saturating_add(2),
                });
            }
            out.push((s0 << 2) | (s1 >> 4));
            out.push((s1 << 4) | (s2 >> 2));
        }
        _ => {}
    }
    Ok(out)
}
