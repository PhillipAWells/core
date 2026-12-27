//! Time-ordered identifiers.

use std::fmt;
use std::str::FromStr;

use super::id128::{ascii_str, parse_hex32};
use super::{Entropy, Id128, IdError};

/// The base-32 alphabet: digits then letters in ASCII order, so the text sorts like the value.
/// It is Crockford's alphabet in lowercase (no `i`, `l`, `o`, `u`).
const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// Number of base-32 characters of a 128-bit value (26 * 5 = 130 bits; the first holds 3 bits).
const TEXT_LEN: usize = 26;

fn symbol(value: u8) -> Option<u8> {
    ALPHABET.iter().copied().nth(usize::from(value))
}

fn value_of(c: u8) -> Option<u8> {
    ALPHABET
        .iter()
        .position(|&a| a == c)
        .and_then(|p| u8::try_from(p).ok())
}

/// A sortable 128-bit id: 48 bits of Unix milliseconds followed by 80 random bits.
///
/// The bytes are big-endian, so `Ord`, the hex form and the text form all sort by time first.
/// `Display` is 26 lowercase base-32 characters (alphabet `0123456789abcdefghjkmnpqrstvwxyz`);
/// the first character is at most `7` because 26 characters carry 130 bits. Ids made in the same
/// millisecond are ordered by their random part, not by creation order.
///
/// ```
/// use pawells_common::ids::{SeededEntropy, TimeOrderedId};
///
/// let entropy = SeededEntropy::new(42);
/// let earlier = TimeOrderedId::new(1_700_000_000_000, &entropy)?;
/// let later = TimeOrderedId::new(1_700_000_000_001, &entropy)?;
/// assert!(earlier < later);
/// assert!(earlier.to_string() < later.to_string());
/// assert_eq!(earlier.to_string().len(), 26);
/// assert_eq!(earlier.unix_ms(), 1_700_000_000_000);
/// assert_eq!(earlier.to_string().parse::<TimeOrderedId>()?, earlier);
/// # Ok::<(), pawells_common::ids::IdError>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct TimeOrderedId(Id128);

impl TimeOrderedId {
    /// The largest timestamp that fits: 2^48 - 1 milliseconds.
    pub const MAX_UNIX_MS: u64 = (1 << 48) - 1;

    /// An id at `unix_ms` with 80 random bits from `entropy`.
    ///
    /// # Errors
    ///
    /// [`IdError::TimestampOutOfRange`] when `unix_ms` exceeds [`MAX_UNIX_MS`](Self::MAX_UNIX_MS).
    pub fn new(unix_ms: u64, entropy: &dyn Entropy) -> Result<Self, IdError> {
        let mut random = [0u8; 10];
        entropy.fill(&mut random);
        Self::from_parts(unix_ms, random)
    }

    /// An id from a timestamp and explicit random bytes.
    ///
    /// # Errors
    ///
    /// [`IdError::TimestampOutOfRange`] when `unix_ms` exceeds [`MAX_UNIX_MS`](Self::MAX_UNIX_MS).
    pub fn from_parts(unix_ms: u64, random: [u8; 10]) -> Result<Self, IdError> {
        if unix_ms > Self::MAX_UNIX_MS {
            return Err(IdError::TimestampOutOfRange);
        }
        let mut bytes = [0u8; 16];
        let time = unix_ms.to_be_bytes();
        for (slot, b) in bytes
            .iter_mut()
            .zip(time.iter().skip(2).chain(random.iter()))
        {
            *slot = *b;
        }
        Ok(Self(Id128::from_bytes(bytes)))
    }

    /// Wraps an [`Id128`] that already has the time-ordered layout.
    pub const fn from_id128(id: Id128) -> Self {
        Self(id)
    }

    /// The underlying [`Id128`].
    #[must_use]
    pub const fn as_id128(&self) -> Id128 {
        self.0
    }

    /// The timestamp in Unix milliseconds.
    #[must_use]
    pub fn unix_ms(&self) -> u64 {
        self.0
            .as_bytes()
            .iter()
            .take(6)
            .fold(0u64, |acc, &b| (acc << 8) | u64::from(b))
    }

    /// The 32-digit lowercase hex form, which sorts like the id.
    #[must_use]
    pub fn to_hex(&self) -> String {
        self.0.to_hex()
    }

    /// Parses the hex form produced by [`to_hex`](Self::to_hex).
    ///
    /// # Errors
    ///
    /// As [`Id128::parse_hex`].
    pub fn parse_hex(text: &str) -> Result<Self, IdError> {
        parse_hex32(text.as_bytes(), false).map(|b| Self(Id128::from_bytes(b)))
    }

    /// Parses the 26-character base-32 form produced by `Display`; lowercase only.
    ///
    /// # Errors
    ///
    /// [`IdError::InvalidLength`] unless the text is 26 bytes, [`IdError::InvalidCharacter`] for a
    /// byte outside the alphabet, [`IdError::OutOfRange`] when the first character is above `7`.
    pub fn parse(text: &str) -> Result<Self, IdError> {
        let bytes = text.as_bytes();
        if bytes.len() != TEXT_LEN {
            return Err(IdError::InvalidLength {
                length: bytes.len(),
            });
        }
        let mut acc: u128 = 0;
        for (index, &c) in bytes.iter().enumerate() {
            let v = value_of(c).ok_or(IdError::InvalidCharacter { index })?;
            if index == 0 && v > 7 {
                return Err(IdError::OutOfRange);
            }
            acc = (acc << 5) | u128::from(v);
        }
        Ok(Self(Id128::from(acc)))
    }
}

impl From<Id128> for TimeOrderedId {
    fn from(id: Id128) -> Self {
        Self(id)
    }
}

impl From<TimeOrderedId> for Id128 {
    fn from(id: TimeOrderedId) -> Self {
        id.0
    }
}

impl fmt::Display for TimeOrderedId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = self.0.to_u128();
        let mut out = [b'0'; TEXT_LEN];
        for (i, slot) in out.iter_mut().enumerate() {
            // Group i covers bits [125 - 5i, 130 - 5i); the first group holds the top 3 bits.
            let shift = 125usize.saturating_sub(5 * i);
            let group = u8::try_from((value >> shift) & 31).unwrap_or(0);
            *slot = symbol(group).unwrap_or(b'0');
        }
        f.write_str(ascii_str(&out)?)
    }
}

impl fmt::Debug for TimeOrderedId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TimeOrderedId({self})")
    }
}

impl FromStr for TimeOrderedId {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        Self::parse(s)
    }
}
