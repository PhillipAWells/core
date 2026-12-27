//! Base64, standard alphabet with `=` padding (RFC 4648 section 4).
//!
//! Not constant-time: encoding indexes a table by each sextet and decoding branches on each
//! byte (see the module-level Security note).

use super::EncodingError;

const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn ch(sextet: u8) -> char {
    char::from(TABLE.get(usize::from(sextet & 63)).copied().unwrap_or(b'A'))
}

/// Encodes `bytes` as padded standard base64.
///
/// ```
/// assert_eq!(pawells_common::encoding::base64::encode(b"fooba"), "Zm9vYmE=");
/// ```
#[must_use]
pub fn encode(bytes: &[u8]) -> String {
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
            out.push_str("==");
        }
        [a, b] => {
            out.push(ch(a >> 2));
            out.push(ch(((a & 0x03) << 4) | (b >> 4)));
            out.push(ch((b & 0x0f) << 2));
            out.push('=');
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
        b'+' => Ok(62),
        b'/' => Ok(63),
        b'=' => Err(EncodingError::InvalidPadding { index }),
        _ => Err(EncodingError::InvalidCharacter { index }),
    }
}

/// Decodes padded standard base64 strictly.
///
/// # Errors
///
/// [`EncodingError::InvalidLength`] when the length is not a multiple of 4;
/// [`EncodingError::InvalidPadding`] for a `=` anywhere but the last one or two positions, or a
/// single `=` before a symbol; [`EncodingError::InvalidCharacter`] for a byte outside the
/// alphabet (the URL-safe `-` and `_` and whitespace included);
/// [`EncodingError::NonCanonical`] when the unused trailing bits of the last group are not zero.
/// Unpadded input is a length error.
///
/// ```
/// use pawells_common::encoding::{EncodingError, base64};
///
/// assert_eq!(base64::decode("Zm9vYg==")?, b"foob");
/// assert_eq!(base64::decode("Zm9vYg"), Err(EncodingError::InvalidLength { length: 6 }));
/// # Ok::<(), EncodingError>(())
/// ```
pub fn decode(text: &str) -> Result<Vec<u8>, EncodingError> {
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return Err(EncodingError::InvalidLength {
            length: bytes.len(),
        });
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let (chunks, _) = bytes.as_chunks::<4>();
    let last = chunks.len().saturating_sub(1);
    for (i, &[c0, c1, c2, c3]) in chunks.iter().enumerate() {
        let base = i.saturating_mul(4);
        let pad = if i == last {
            match (c2 == b'=', c3 == b'=') {
                (true, true) => 2,
                (false, true) => 1,
                (true, false) => {
                    return Err(EncodingError::InvalidPadding {
                        index: base.saturating_add(2),
                    });
                }
                (false, false) => 0,
            }
        } else {
            0
        };
        let s0 = symbol(c0, base)?;
        let s1 = symbol(c1, base.saturating_add(1))?;
        if pad == 2 {
            if s1 & 0x0f != 0 {
                return Err(EncodingError::NonCanonical {
                    index: base.saturating_add(1),
                });
            }
            out.push((s0 << 2) | (s1 >> 4));
            continue;
        }
        let s2 = symbol(c2, base.saturating_add(2))?;
        if pad == 1 {
            if s2 & 0x03 != 0 {
                return Err(EncodingError::NonCanonical {
                    index: base.saturating_add(2),
                });
            }
            out.push((s0 << 2) | (s1 >> 4));
            out.push((s1 << 4) | (s2 >> 2));
            continue;
        }
        let s3 = symbol(c3, base.saturating_add(3))?;
        out.push((s0 << 2) | (s1 >> 4));
        out.push((s1 << 4) | (s2 >> 2));
        out.push((s2 << 6) | s3);
    }
    Ok(out)
}
