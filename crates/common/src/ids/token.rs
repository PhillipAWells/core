//! The token grammar: character classes, rules and a macro for validated newtypes.

use super::TokenError;

/// A set of ASCII characters, built from the associated constants and [`or`](Self::or).
///
/// ```
/// use pawells_common::ids::Class;
///
/// let class = Class::LOWER.or(Class::DIGIT);
/// assert!(class.contains(b'a') && class.contains(b'7') && !class.contains(b'_'));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Class(u8);

impl Class {
    /// No character.
    pub const NONE: Self = Self(0);
    /// `a` to `z`.
    pub const LOWER: Self = Self(1);
    /// `A` to `Z`.
    pub const UPPER: Self = Self(2);
    /// `0` to `9`.
    pub const DIGIT: Self = Self(4);
    /// `_`.
    pub const UNDERSCORE: Self = Self(8);
    /// `-`.
    pub const HYPHEN: Self = Self(16);
    /// `.`.
    pub const DOT: Self = Self(32);
    /// `a` to `f`, the lowercase hex letters (use with [`DIGIT`](Self::DIGIT) for hex).
    pub const HEX_LETTER: Self = Self(64);

    /// The union of two classes.
    #[must_use]
    pub const fn or(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether the byte `c` is in the class. Non-ASCII bytes never are.
    pub const fn contains(self, c: u8) -> bool {
        let bit = match c {
            b'a'..=b'f' => Self::LOWER.0 | Self::HEX_LETTER.0,
            b'g'..=b'z' => Self::LOWER.0,
            b'A'..=b'Z' => Self::UPPER.0,
            b'0'..=b'9' => Self::DIGIT.0,
            b'_' => Self::UNDERSCORE.0,
            b'-' => Self::HYPHEN.0,
            b'.' => Self::DOT.0,
            _ => 0,
        };
        self.0 & bit != 0
    }
}

/// A token grammar: a class for the first character, a class for the rest and a length range in
/// bytes (all characters are ASCII).
///
/// ```
/// use pawells_common::ids::{TokenError, TokenRule, validate_token};
///
/// assert!(validate_token("items_1", TokenRule::IDENT).is_ok());
/// assert_eq!(validate_token("1items", TokenRule::IDENT), Err(TokenError::InvalidFirst));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TokenRule {
    /// The class of the first character.
    pub first: Class,
    /// The class of every later character.
    pub rest: Class,
    /// The minimum length in bytes.
    pub min: usize,
    /// The maximum length in bytes.
    pub max: usize,
}

impl TokenRule {
    /// `[a-z][a-z0-9_]{0,63}`: record ids, plugin-style ids, role ids, domain keys, labels.
    pub const IDENT: Self = Self {
        first: Class::LOWER,
        rest: Class::LOWER.or(Class::DIGIT).or(Class::UNDERSCORE),
        min: 1,
        max: 64,
    };

    /// `[a-z0-9_]{1,64}`: one subject token.
    pub const SUBJECT_TOKEN: Self = Self {
        first: Class::LOWER.or(Class::DIGIT).or(Class::UNDERSCORE),
        rest: Class::LOWER.or(Class::DIGIT).or(Class::UNDERSCORE),
        min: 1,
        max: 64,
    };

    /// `[0-9a-f]{32}`: the 32-digit [`Uuid`](crate::ids::Uuid) form, also the tenant id token.
    pub const UUID32: Self = Self {
        first: Class::DIGIT.or(Class::HEX_LETTER),
        rest: Class::DIGIT.or(Class::HEX_LETTER),
        min: 32,
        max: 32,
    };
}

/// Checks `s` against `rule`.
///
/// # Errors
///
/// [`TokenError::TooShort`] or [`TokenError::TooLong`] first, then [`TokenError::InvalidFirst`],
/// then [`TokenError::InvalidCharacter`] with the byte offset of the first bad byte. The error
/// never contains `s`.
pub fn validate_token(s: &str, rule: TokenRule) -> Result<(), TokenError> {
    let bytes = s.as_bytes();
    let length = bytes.len();
    if length < rule.min {
        return Err(TokenError::TooShort {
            min: rule.min,
            length,
        });
    }
    if length > rule.max {
        return Err(TokenError::TooLong {
            max: rule.max,
            length,
        });
    }
    let mut iter = bytes.iter().copied().enumerate();
    if let Some((_, first)) = iter.next()
        && !rule.first.contains(first)
    {
        return Err(TokenError::InvalidFirst);
    }
    for (index, c) in iter {
        if !rule.rest.contains(c) {
            return Err(TokenError::InvalidCharacter { index });
        }
    }
    Ok(())
}

/// Defines a validated string newtype over a [`TokenRule`](crate::ids::TokenRule).
///
/// The generated type derives `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`, `PartialOrd` and
/// `Ord`, and has `new`, `as_str`, `into_string`, a `RULE` constant, `Display`, `FromStr` and
/// `AsRef<str>`. A value can only be made by passing the rule.
///
/// ```
/// use pawells_common::ids::{TokenError, TokenRule};
///
/// pawells_common::define_token_type! {
///     /// A record identifier.
///     pub struct RecordId, TokenRule::IDENT
/// }
///
/// let id: RecordId = "example".parse()?;
/// assert_eq!(id.as_str(), "example");
/// assert_eq!(id.to_string(), "example");
/// assert!(RecordId::new("Nightly").is_err());
/// # Ok::<(), TokenError>(())
/// ```
#[macro_export]
macro_rules! define_token_type {
    ($(#[$meta:meta])* $vis:vis struct $name:ident, $rule:expr) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
        $vis struct $name(::std::string::String);

        impl $name {
            /// The grammar every value satisfies.
            pub const RULE: $crate::ids::TokenRule = $rule;

            /// Validates `value` against [`RULE`](Self::RULE) and wraps it.
            ///
            /// # Errors
            ///
            /// The token error from the rule; it does not contain the input.
            pub fn new(
                value: impl ::core::convert::Into<::std::string::String>,
            ) -> ::core::result::Result<Self, $crate::ids::TokenError> {
                let value = value.into();
                $crate::ids::validate_token(&value, Self::RULE)?;
                ::core::result::Result::Ok(Self(value))
            }

            /// The token text.
            pub fn as_str(&self) -> &str {
                &self.0
            }

            /// The token text, by value.
            pub fn into_string(self) -> ::std::string::String {
                self.0
            }
        }

        impl ::core::fmt::Display for $name {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl ::core::str::FromStr for $name {
            type Err = $crate::ids::TokenError;

            fn from_str(s: &str) -> ::core::result::Result<Self, Self::Err> {
                Self::new(s)
            }
        }

        impl ::core::convert::AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}
