//! The value model: [`BsonValue`] and [`BsonDocument`].

use std::collections::BTreeMap;
use std::collections::btree_map;
use std::fmt;

use super::error::BsonError;

/// Longest accepted document key, in bytes.
pub(crate) const MAX_KEY_BYTES: usize = 256;

/// The field-name rules: non-empty, at most 256 bytes, no NUL, no `.`, not
/// starting with `$`.
///
/// One pass over the bytes checks NUL and `.` together; both are ASCII, so a
/// byte comparison is exact on UTF-8.
pub(crate) fn is_valid_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    match bytes.first() {
        None | Some(b'$') => false,
        Some(_) => {
            bytes.len() <= MAX_KEY_BYTES && bytes.iter().all(|byte| *byte != 0 && *byte != b'.')
        }
    }
}

/// A BSON value from the closed set the codec accepts.
///
/// `Double` should be finite; the encoder rejects `NaN` and infinities with
/// `InvalidValue`. `DateTime` is milliseconds since the Unix epoch. `Debug`
/// output is value-free: it prints the variant and, for containers, strings
/// and binaries, a length.
///
/// # Equality
///
/// Equality is structural, and `Double` payloads compare by their bits
/// (`f64::to_bits`), not by IEEE 754 equality: `Double(0.0)` and
/// `Double(-0.0)` are different values because they have different canonical
/// bytes. Two encodable values compare equal exactly when they encode to the
/// same bytes. [`BsonDocument`] equality goes through this comparison.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::BsonValue;
///
/// let value = BsonValue::String("secret".to_owned());
/// assert_eq!(format!("{value:?}"), "String(<len 6>)");
/// assert_ne!(BsonValue::Double(0.0), BsonValue::Double(-0.0));
/// ```
#[derive(Clone)]
pub enum BsonValue {
    /// The null value.
    Null,
    /// A boolean.
    Bool(bool),
    /// A signed integer; encoded as int32 when it fits, otherwise int64.
    Int(i64),
    /// A finite 64-bit float.
    Double(f64),
    /// A UTF-8 string.
    String(String),
    /// Binary data (subtype 0x00).
    Binary(Vec<u8>),
    /// An instant as epoch milliseconds.
    DateTime(i64),
    /// An ordered list of values.
    Array(Vec<BsonValue>),
    /// A nested document.
    Document(BsonDocument),
}

impl PartialEq for BsonValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) | (Self::DateTime(a), Self::DateTime(b)) => a == b,
            // Bitwise, so equal values have equal bytes (`0.0` and `-0.0` differ).
            (Self::Double(a), Self::Double(b)) => a.to_bits() == b.to_bits(),
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Binary(a), Self::Binary(b)) => a == b,
            (Self::Array(a), Self::Array(b)) => a == b,
            (Self::Document(a), Self::Document(b)) => a == b,
            _ => false,
        }
    }
}

impl fmt::Debug for BsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("Null"),
            Self::Bool(_) => f.write_str("Bool(<redacted>)"),
            Self::Int(_) => f.write_str("Int(<redacted>)"),
            Self::Double(_) => f.write_str("Double(<redacted>)"),
            Self::String(text) => write!(f, "String(<len {}>)", text.len()),
            Self::Binary(bytes) => write!(f, "Binary(<len {}>)", bytes.len()),
            Self::DateTime(_) => f.write_str("DateTime(<redacted>)"),
            Self::Array(items) => write!(f, "Array(<len {}>)", items.len()),
            Self::Document(document) => write!(f, "Document(<len {}>)", document.len()),
        }
    }
}

/// A document: a map from valid keys to values, ordered by UTF-8 byte order.
///
/// Keys are checked when they enter the document, so every `BsonDocument`
/// has keys the encoder accepts. `Debug` output is value-free and key-free.
/// Equality compares the fields with [`BsonValue`] equality, so doubles
/// compare bitwise.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{BsonDocument, BsonValue};
///
/// let document = BsonDocument::new().with_field("n", BsonValue::Int(1))?;
/// assert_eq!(document.get("n"), Some(&BsonValue::Int(1)));
/// assert_eq!(format!("{document:?}"), "BsonDocument(<len 1>)");
/// # Ok::<(), pawells_core::bson::BsonError>(())
/// ```
#[derive(Clone, PartialEq, Default)]
pub struct BsonDocument(BTreeMap<String, BsonValue>);

impl fmt::Debug for BsonDocument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BsonDocument(<len {}>)", self.0.len())
    }
}

impl BsonDocument {
    /// An empty document.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::BsonDocument;
    ///
    /// assert!(BsonDocument::new().is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self(BTreeMap::new())
    }

    /// Builds a document from a map, checking every key.
    ///
    /// # Errors
    ///
    /// `InvalidKey` for a key that is empty, longer than 256 bytes, contains
    /// NUL or `.`, or starts with `$`.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use pawells_core::bson::{BsonDocument, BsonValue};
    ///
    /// let ok = BTreeMap::from([("a".to_owned(), BsonValue::Null)]);
    /// assert!(BsonDocument::from_fields(ok).is_ok());
    /// let bad = BTreeMap::from([("$a".to_owned(), BsonValue::Null)]);
    /// assert!(BsonDocument::from_fields(bad).is_err());
    /// ```
    pub fn from_fields(fields: BTreeMap<String, BsonValue>) -> Result<Self, BsonError> {
        if fields.keys().all(|key| is_valid_key(key)) {
            Ok(Self(fields))
        } else {
            Err(BsonError::InvalidKey { offset: None })
        }
    }

    /// Wraps a map whose keys the caller has already checked.
    pub(crate) fn from_valid(fields: BTreeMap<String, BsonValue>) -> Self {
        Self(fields)
    }

    /// Inserts a field, returning the previous value if any.
    ///
    /// # Errors
    ///
    /// `InvalidKey` when the key breaks the field-name rules; the document is
    /// unchanged.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::{BsonDocument, BsonValue};
    ///
    /// let mut document = BsonDocument::new();
    /// assert_eq!(document.insert_field("a", BsonValue::Int(1))?, None);
    /// assert_eq!(document.insert_field("a", BsonValue::Int(2))?, Some(BsonValue::Int(1)));
    /// assert!(document.insert_field("a.b", BsonValue::Null).is_err());
    /// # Ok::<(), pawells_core::bson::BsonError>(())
    /// ```
    pub fn insert_field(
        &mut self,
        key: impl Into<String>,
        value: BsonValue,
    ) -> Result<Option<BsonValue>, BsonError> {
        let key = key.into();
        if !is_valid_key(&key) {
            return Err(BsonError::InvalidKey { offset: None });
        }
        Ok(self.0.insert(key, value))
    }

    /// Builder form of [`BsonDocument::insert_field`].
    ///
    /// # Errors
    ///
    /// `InvalidKey` when the key breaks the field-name rules.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::{BsonDocument, BsonValue};
    ///
    /// let document = BsonDocument::new().with_field("a", BsonValue::Bool(true))?;
    /// assert_eq!(document.len(), 1);
    /// # Ok::<(), pawells_core::bson::BsonError>(())
    /// ```
    pub fn with_field(
        mut self,
        key: impl Into<String>,
        value: BsonValue,
    ) -> Result<Self, BsonError> {
        self.insert_field(key, value)?;
        Ok(self)
    }

    /// The value at a key.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::BsonDocument;
    ///
    /// assert_eq!(BsonDocument::new().get("a"), None);
    /// ```
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&BsonValue> {
        self.0.get(key)
    }

    /// Removes a field, returning its value.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::{BsonDocument, BsonValue};
    ///
    /// let mut document = BsonDocument::new().with_field("a", BsonValue::Null)?;
    /// assert_eq!(document.remove("a"), Some(BsonValue::Null));
    /// assert_eq!(document.remove("a"), None);
    /// # Ok::<(), pawells_core::bson::BsonError>(())
    /// ```
    pub fn remove(&mut self, key: &str) -> Option<BsonValue> {
        self.0.remove(key)
    }

    /// Whether the key is present.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::BsonDocument;
    ///
    /// assert!(!BsonDocument::new().contains_field("a"));
    /// ```
    #[must_use]
    pub fn contains_field(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// The number of fields.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::BsonDocument;
    ///
    /// assert_eq!(BsonDocument::new().len(), 0);
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the document has no fields.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::BsonDocument;
    ///
    /// assert!(BsonDocument::new().is_empty());
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Iterates fields in key order.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::{BsonDocument, BsonValue};
    ///
    /// let document = BsonDocument::new()
    ///     .with_field("b", BsonValue::Null)?
    ///     .with_field("a", BsonValue::Null)?;
    /// let keys: Vec<&str> = document.iter().map(|(key, _)| key.as_str()).collect();
    /// assert_eq!(keys, ["a", "b"]);
    /// # Ok::<(), pawells_core::bson::BsonError>(())
    /// ```
    pub fn iter(&self) -> btree_map::Iter<'_, String, BsonValue> {
        self.0.iter()
    }

    /// The underlying ordered map.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::BsonDocument;
    ///
    /// assert!(BsonDocument::new().fields().is_empty());
    /// ```
    #[must_use]
    pub fn fields(&self) -> &BTreeMap<String, BsonValue> {
        &self.0
    }

    /// Consumes the document into its ordered map.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::BsonDocument;
    ///
    /// assert!(BsonDocument::new().into_fields().is_empty());
    /// ```
    #[must_use]
    pub fn into_fields(self) -> BTreeMap<String, BsonValue> {
        self.0
    }
}

impl<'a> IntoIterator for &'a BsonDocument {
    type Item = (&'a String, &'a BsonValue);
    type IntoIter = btree_map::Iter<'a, String, BsonValue>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl TryFrom<u64> for BsonValue {
    type Error = BsonError;

    /// Carries a `u64` as `Int(i64)`; a value above `i64::MAX` is a
    /// conversion error.
    ///
    /// # Errors
    ///
    /// `Conversion { reason: "integer does not fit in i64" }` above `i64::MAX`.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::bson::{BsonError, BsonValue};
    ///
    /// assert_eq!(BsonValue::try_from(7_u64), Ok(BsonValue::Int(7)));
    /// assert_eq!(
    ///     BsonValue::try_from(u64::MAX),
    ///     Err(BsonError::Conversion { reason: "integer does not fit in i64" })
    /// );
    /// ```
    fn try_from(number: u64) -> Result<Self, Self::Error> {
        i64::try_from(number)
            .map(BsonValue::Int)
            .map_err(|_| BsonError::Conversion {
                reason: "integer does not fit in i64",
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_from_u64_maps_to_int_up_to_i64_max() {
        let too_big = Err(BsonError::Conversion {
            reason: "integer does not fit in i64",
        });
        assert_eq!(BsonValue::try_from(0_u64), Ok(BsonValue::Int(0)));
        assert_eq!(
            BsonValue::try_from(i64::MAX as u64),
            Ok(BsonValue::Int(i64::MAX))
        );
        assert_eq!(BsonValue::try_from(i64::MAX as u64 + 1), too_big);
        assert_eq!(BsonValue::try_from(u64::MAX), too_big);
    }

    #[test]
    fn key_rules() {
        let longest = "k".repeat(MAX_KEY_BYTES);
        let too_long = "k".repeat(MAX_KEY_BYTES + 1);
        for good in ["a", "a$", "\u{e9}", "a[]", longest.as_str()] {
            assert!(is_valid_key(good));
        }
        for bad in ["", "$a", "a.b", ".", "a\0", too_long.as_str()] {
            assert!(!is_valid_key(bad));
        }
    }

    #[test]
    fn doubles_compare_bitwise() {
        assert_ne!(BsonValue::Double(0.0), BsonValue::Double(-0.0));
        assert_eq!(BsonValue::Double(-0.0), BsonValue::Double(-0.0));
        assert_eq!(BsonValue::Double(1.5), BsonValue::Double(1.5));
        assert_ne!(BsonValue::Double(1.0), BsonValue::Int(1));
        assert_ne!(BsonValue::Int(1), BsonValue::DateTime(1));
        let zero = BsonDocument::new().with_field("z", BsonValue::Double(0.0));
        let negative = BsonDocument::new().with_field("z", BsonValue::Double(-0.0));
        assert_ne!(zero, negative);
    }
}
