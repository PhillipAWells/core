//! RFC 4122 UUIDs.

use std::fmt;
use std::str::FromStr;

use super::id128::{ascii_str, hex_digit, parse_hex32};
use super::{CryptoEntropy, Entropy, EntropyError, Id128, IdError};

/// The variant field of a UUID (RFC 4122 section 4.1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UuidVariant {
    /// Reserved, NCS backward compatibility (`0xxx`).
    Ncs,
    /// The RFC 4122 layout (`10xx`).
    Rfc4122,
    /// Reserved, Microsoft backward compatibility (`110x`).
    Microsoft,
    /// Reserved for future definition (`111x`).
    Future,
}

/// A UUID wrapping an [`Id128`].
///
/// `Display` is the hyphenated 8-4-4-4-12 form in lowercase; [`simple`](Self::simple) is the 32-digit
/// form without hyphens, which is the form valid in a subject token.
///
/// ```
/// use pawells_common::ids::{SeededEntropy, Uuid, UuidVariant};
///
/// let id = Uuid::v4(&SeededEntropy::new(1));
/// assert_eq!(id.version(), 4);
/// assert_eq!(id.variant(), UuidVariant::Rfc4122);
/// assert_eq!(Uuid::parse(&id.to_string())?, id);
/// assert_eq!(Uuid::parse_simple(&id.simple())?, id);
/// # Ok::<(), pawells_common::ids::IdError>(())
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Uuid(Id128);

impl Uuid {
    /// The nil UUID, all zero bytes.
    pub const NIL: Self = Self(Id128::from_bytes([0; 16]));

    /// Wraps an [`Id128`] without touching its version or variant bits.
    pub const fn from_id128(id: Id128) -> Self {
        Self(id)
    }

    /// A UUID from its bytes, without touching the version or variant bits.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(Id128::from_bytes(bytes))
    }

    /// The underlying [`Id128`].
    #[must_use]
    pub const fn as_id128(&self) -> Id128 {
        self.0
    }

    /// The bytes of the UUID.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 16] {
        self.0.as_bytes()
    }

    /// A random (version 4) UUID: 122 random bits with the version and variant bits set.
    ///
    /// Uses [`Entropy::fill`]; for a UUID that must be unguessable use [`try_v4`](Self::try_v4)
    /// with a [`CryptoEntropy`](crate::ids::CryptoEntropy) source.
    #[must_use]
    pub fn v4(entropy: &dyn Entropy) -> Self {
        let mut bytes = [0u8; 16];
        entropy.fill(&mut bytes);
        Self::from_v4_bytes(bytes)
    }

    /// A random (version 4) UUID from a source fit for secrets, reporting a failed source
    /// instead of aborting.
    ///
    /// # Errors
    ///
    /// [`EntropyError`] when [`Entropy::try_fill`] fails.
    pub fn try_v4(entropy: &dyn CryptoEntropy) -> Result<Self, EntropyError> {
        let mut bytes = [0u8; 16];
        entropy.try_fill(&mut bytes)?;
        Ok(Self::from_v4_bytes(bytes))
    }

    /// Sets the version 4 and RFC variant bits of `bytes`.
    fn from_v4_bytes(mut bytes: [u8; 16]) -> Self {
        let [_, _, _, _, _, _, version, _, variant, ..] = &mut bytes;
        *version = (*version & 0x0f) | 0x40;
        *variant = (*variant & 0x3f) | 0x80;
        Self::from_bytes(bytes)
    }

    /// The version field (the high nibble of byte 6). It is not validated; see
    /// [`try_from_id128`](Self::try_from_id128) for the checked form.
    #[must_use]
    pub fn version(&self) -> u8 {
        self.as_bytes().get(6).map_or(0, |b| b >> 4)
    }

    /// The variant field (the high bits of byte 8).
    #[must_use]
    pub fn variant(&self) -> UuidVariant {
        match self.as_bytes().get(8).copied().unwrap_or(0) {
            b if b & 0x80 == 0 => UuidVariant::Ncs,
            b if b & 0xc0 == 0x80 => UuidVariant::Rfc4122,
            b if b & 0xe0 == 0xc0 => UuidVariant::Microsoft,
            _ => UuidVariant::Future,
        }
    }

    /// The 32-digit lowercase form without hyphens.
    #[must_use]
    pub fn simple(&self) -> String {
        self.0.to_hex()
    }

    /// Parses the hyphenated 8-4-4-4-12 form or the 32-digit form. Hex digits of either case are
    /// accepted; output is always lowercase.
    ///
    /// # Errors
    ///
    /// [`IdError::InvalidLength`] unless the text is 32 or 36 bytes, else
    /// [`IdError::InvalidCharacter`] for a non-hex digit or a hyphen in the wrong place.
    pub fn parse(text: &str) -> Result<Self, IdError> {
        let bytes = text.as_bytes();
        match bytes.len() {
            32 => parse_hex32(bytes, true).map(Self::from_bytes),
            36 => {
                let mut digits = [0u8; 32];
                let mut next = digits.iter_mut();
                for (index, &c) in bytes.iter().enumerate() {
                    if matches!(index, 8 | 13 | 18 | 23) {
                        if c != b'-' {
                            return Err(IdError::InvalidCharacter { index });
                        }
                    } else if hex_digit(c, true).is_some() {
                        if let Some(slot) = next.next() {
                            *slot = c;
                        }
                    } else {
                        return Err(IdError::InvalidCharacter { index });
                    }
                }
                parse_hex32(&digits, true).map(Self::from_bytes)
            }
            length => Err(IdError::InvalidLength { length }),
        }
    }

    /// Parses exactly 32 lowercase hex digits, the subject-token form.
    ///
    /// # Errors
    ///
    /// As [`Id128::parse_hex`].
    pub fn parse_simple(text: &str) -> Result<Self, IdError> {
        Id128::parse_hex(text).map(Self)
    }

    /// Parses the hyphenated 8-4-4-4-12 form and accepts only an RFC 9562 UUID: version 1 to 8,
    /// variant `10xx`, not nil. Hex digits of either case are accepted, as in [`parse`](Self::parse).
    ///
    /// The max UUID (all `0xff`) has variant bits `111x`, so it is reported as
    /// [`IdError::UnsupportedUuidVariant`].
    ///
    /// # Errors
    ///
    /// [`IdError::InvalidLength`] unless the text is 36 bytes and [`IdError::InvalidCharacter`]
    /// for a non-hex digit or a misplaced hyphen (every input [`parse`](Self::parse) rejects, and
    /// the 32-digit form); then [`IdError::NilUuid`], [`IdError::UnsupportedUuidVariant`] and
    /// [`IdError::UnsupportedUuidVersion`], checked in that order.
    pub fn parse_rfc9562(text: &str) -> Result<Self, IdError> {
        if text.len() != 36 {
            return Err(IdError::InvalidLength { length: text.len() });
        }
        Self::parse(text)?.checked_rfc9562()
    }

    /// Parses exactly 32 lowercase hex digits (as [`parse_simple`](Self::parse_simple)) and accepts
    /// only an RFC 9562 UUID, with the rules of [`parse_rfc9562`](Self::parse_rfc9562).
    ///
    /// # Errors
    ///
    /// As [`parse_simple`](Self::parse_simple), then as [`try_from_id128`](Self::try_from_id128).
    pub fn parse_simple_rfc9562(text: &str) -> Result<Self, IdError> {
        Self::parse_simple(text)?.checked_rfc9562()
    }

    /// Wraps an [`Id128`] only when it is an RFC 9562 UUID: not nil, variant `10xx`, version 1
    /// to 8. The infallible `From<Id128>` conversion stays the unchecked path; a `TryFrom<Id128>`
    /// impl cannot exist next to it because of the standard blanket `TryFrom` for `Into` types.
    ///
    /// # Errors
    ///
    /// [`IdError::NilUuid`] for the nil value, [`IdError::UnsupportedUuidVariant`] when the
    /// variant bits are not `10xx` (this includes the max UUID), else
    /// [`IdError::UnsupportedUuidVersion`] when the version is 0 or above 8.
    pub fn try_from_id128(id: Id128) -> Result<Self, IdError> {
        Self(id).checked_rfc9562()
    }

    fn checked_rfc9562(self) -> Result<Self, IdError> {
        if self == Self::NIL {
            return Err(IdError::NilUuid);
        }
        if self.variant() != UuidVariant::Rfc4122 {
            return Err(IdError::UnsupportedUuidVariant);
        }
        if !(1..=8).contains(&self.version()) {
            return Err(IdError::UnsupportedUuidVersion);
        }
        Ok(self)
    }
}

impl From<Id128> for Uuid {
    fn from(id: Id128) -> Self {
        Self(id)
    }
}

impl From<Uuid> for Id128 {
    fn from(uuid: Uuid) -> Self {
        uuid.0
    }
}

impl From<[u8; 16]> for Uuid {
    fn from(bytes: [u8; 16]) -> Self {
        Self::from_bytes(bytes)
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 8-4-4-4-12 hex digits with a hyphen at offsets 8, 13, 18 and 23, written once.
        let mut digits = self.0.hex_ascii().into_iter();
        let mut out = [b'-'; 36];
        for (index, slot) in out.iter_mut().enumerate() {
            if !matches!(index, 8 | 13 | 18 | 23)
                && let Some(digit) = digits.next()
            {
                *slot = digit;
            }
        }
        f.write_str(ascii_str(&out)?)
    }
}

impl fmt::Debug for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Uuid({self})")
    }
}

impl FromStr for Uuid {
    type Err = IdError;

    fn from_str(s: &str) -> Result<Self, IdError> {
        Self::parse(s)
    }
}
