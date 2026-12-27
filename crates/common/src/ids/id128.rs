//! The 128-bit identifier value.

use std::fmt;
use std::str::FromStr;

use super::IdError;

/// The value of one lowercase hex digit, or of either case when `any_case` is set.
pub(super) fn hex_digit(c: u8, any_case: bool) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' if any_case => Some(c - b'A' + 10),
        _ => None,
    }
}

/// The lowercase hex symbol of the low four bits of `nibble`.
fn hex_symbol(nibble: u8) -> u8 {
    b"0123456789abcdef"
        .get(usize::from(nibble & 0x0f))
        .copied()
        .unwrap_or(b'0')
}

/// `bytes` as a `str` for a `Display` impl; the id encoders only write ASCII, so the error arm
/// is unreachable in practice and reported as a formatting error rather than a panic.
pub(super) fn ascii_str(bytes: &[u8]) -> Result<&str, fmt::Error> {
    std::str::from_utf8(bytes).map_err(|_| fmt::Error)
}

/// Parses exactly 32 hex digits into 16 bytes.
pub(super) fn parse_hex32(text: &[u8], any_case: bool) -> Result<[u8; 16], IdError> {
    if text.len() != 32 {
        return Err(IdError::InvalidLength { length: text.len() });
    }
    let (pairs, _) = text.as_chunks::<2>();
    let mut out = [0u8; 16];
    for (i, (slot, &[h, l])) in out.iter_mut().zip(pairs).enumerate() {
        let index = i.saturating_mul(2);
        let hi = hex_digit(h, any_case).ok_or(IdError::InvalidCharacter { index })?;
        let lo = hex_digit(l, any_case).ok_or(IdError::InvalidCharacter {
            index: index.saturating_add(1),
        })?;
        *slot = (hi << 4) | lo;
    }
    Ok(out)
}

/// A 128-bit identifier: sixteen opaque bytes.
///
/// `Ord` compares the bytes big-endian, so the order equals the order of [`to_u128`](Self::to_u128).
/// `Display` and [`to_hex`](Self::to_hex) give 32 lowercase hex digits.
///
/// ```
/// use pawells_common::ids::Id128;
///
/// let id = Id128::from_bytes([0xab; 16]);
/// assert_eq!(id.to_hex(), "abababababababababababababababab");
/// assert_eq!(Id128::parse_hex(&id.to_hex())?, id);
/// # Ok::<(), pawells_common::ids::IdError>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Id128([u8; 16]);

impl Id128 {
    /// An id from its bytes.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// The bytes of the id.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// The bytes of the id, by value.
    #[must_use]
    pub const fn to_bytes(self) -> [u8; 16] {
        self.0
    }

    /// The id as a big-endian integer.
    #[must_use]
    pub const fn to_u128(self) -> u128 {
        u128::from_be_bytes(self.0)
    }

    /// 32 lowercase hex digits.
    #[must_use]
    pub fn to_hex(&self) -> String {
        self.hex_ascii().iter().copied().map(char::from).collect()
    }

    /// The 32 lowercase hex digits of [`to_hex`](Self::to_hex) as ASCII bytes on the stack, for
    /// `Display` impls that write the text once without allocating.
    pub(super) fn hex_ascii(&self) -> [u8; 32] {
        let mut out = [b'0'; 32];
        for ([high, low], byte) in out.as_chunks_mut::<2>().0.iter_mut().zip(self.0) {
            *high = hex_symbol(byte >> 4);
            *low = hex_symbol(byte & 0x0f);
        }
        out
    }

    /// Parses exactly 32 lowercase hex digits. Upper case, hyphens and prefixes are rejected, so
    /// the accepted text is the same text [`to_hex`](Self::to_hex) produces.
    ///
    /// # Errors
    ///
    /// [`IdError::InvalidLength`] unless the text is 32 bytes, else [`IdError::InvalidCharacter`].
    pub fn parse_hex(text: &str) -> Result<Self, IdError> {
        parse_hex32(text.as_bytes(), false).map(Self)
    }
}

impl From<[u8; 16]> for Id128 {
    fn from(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }
}

impl From<Id128> for [u8; 16] {
    fn from(id: Id128) -> Self {
        id.0
    }
}

impl From<u128> for Id128 {
    fn from(value: u128) -> Self {
        Self(value.to_be_bytes())
    }
}

impl From<Id128> for u128 {
    fn from(id: Id128) -> Self {
        id.to_u128()
    }
}

impl fmt::Display for Id128 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(ascii_str(&self.hex_ascii())?)
    }
}

impl fmt::Debug for Id128 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Id128({self})")
    }
}

impl FromStr for Id128 {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        Self::parse_hex(s)
    }
}
