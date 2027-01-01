//! The numeric scalar of the core schema.

use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy)]
enum Repr {
    Int(i64),
    UInt(u64),
    Float(f64),
}

/// A number: a signed integer, an unsigned integer above `i64::MAX`, or a float.
///
/// The representation is canonical by construction: an integer that fits
/// `i64` is always stored as signed, so [`Number::from_u64`] of `5` equals
/// [`Number::from_i64`] of `5`. An integer is never equal to a float, so
/// `1` and `1.0` are different numbers.
///
/// Comparison is total: floats compare by [`f64::total_cmp`], so `NaN` equals
/// itself and `-0.0` sorts below `0.0`. The order of different kinds is
/// signed integers, then unsigned integers, then floats.
///
/// `Hash` agrees with equality: a float hashes its bit pattern, which
/// `total_cmp` equality compares, so every `NaN` with one payload hashes
/// alike and `-0.0` and `0.0` hash apart.
///
/// `Debug` output is redacted and never shows the number.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::Number;
///
/// assert_eq!(Number::from_u64(5), Number::from_i64(5));
/// assert_ne!(Number::from_i64(1), Number::from_f64(1.0));
/// assert_eq!(Number::from_f64(f64::NAN), Number::from_f64(f64::NAN));
/// assert_eq!(Number::from_u64(u64::MAX).as_u64(), Some(u64::MAX));
/// ```
#[derive(Clone, Copy)]
pub struct Number(Repr);

impl Number {
    /// A signed integer.
    #[must_use]
    pub const fn from_i64(value: i64) -> Self {
        Self(Repr::Int(value))
    }

    /// An unsigned integer; stored as signed when it fits `i64`.
    #[must_use]
    pub fn from_u64(value: u64) -> Self {
        match i64::try_from(value) {
            Ok(signed) => Self(Repr::Int(signed)),
            Err(_) => Self(Repr::UInt(value)),
        }
    }

    /// A float, including infinities and `NaN`.
    #[must_use]
    pub const fn from_f64(value: f64) -> Self {
        Self(Repr::Float(value))
    }

    /// The value as `i64`, when it is an integer in range.
    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self.0 {
            Repr::Int(value) => Some(value),
            Repr::UInt(_) | Repr::Float(_) => None,
        }
    }

    /// The value as `u64`, when it is an integer in range.
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        match self.0 {
            Repr::Int(value) => u64::try_from(value).ok(),
            Repr::UInt(value) => Some(value),
            Repr::Float(_) => None,
        }
    }

    /// The value as `f64`, only when it is a float (integers are not converted).
    #[must_use]
    pub const fn as_f64(&self) -> Option<f64> {
        match self.0 {
            Repr::Float(value) => Some(value),
            Repr::Int(_) | Repr::UInt(_) => None,
        }
    }

    /// Whether the number is an integer (signed or unsigned).
    #[must_use]
    pub const fn is_integer(&self) -> bool {
        matches!(self.0, Repr::Int(_) | Repr::UInt(_))
    }

    /// Whether the number is a float.
    #[must_use]
    pub const fn is_float(&self) -> bool {
        matches!(self.0, Repr::Float(_))
    }

    const fn rank(&self) -> u8 {
        match self.0 {
            Repr::Int(_) => 0,
            Repr::UInt(_) => 1,
            Repr::Float(_) => 2,
        }
    }
}

impl PartialEq for Number {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Number {}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.0, other.0) {
            (Repr::Int(a), Repr::Int(b)) => a.cmp(&b),
            (Repr::UInt(a), Repr::UInt(b)) => a.cmp(&b),
            (Repr::Float(a), Repr::Float(b)) => a.total_cmp(&b),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl Hash for Number {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u8(self.rank());
        match self.0 {
            Repr::Int(value) => value.hash(state),
            Repr::UInt(value) => value.hash(state),
            Repr::Float(value) => value.to_bits().hash(state),
        }
    }
}

impl fmt::Debug for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Number(<redacted>)")
    }
}

impl From<i64> for Number {
    fn from(value: i64) -> Self {
        Self::from_i64(value)
    }
}

impl From<u64> for Number {
    fn from(value: u64) -> Self {
        Self::from_u64(value)
    }
}

impl From<f64> for Number {
    fn from(value: f64) -> Self {
        Self::from_f64(value)
    }
}
