//! The reserved namespace that carries `DateTime` through serde, and the map
//! access that presents a BSON datetime on both read paths.
//!
//! Keys starting with `$` are illegal in a `BsonDocument`, so a map holding
//! `"$date"` can never be user data.

use serde::de::value::{BorrowedStrDeserializer, I64Deserializer};
use serde::de::{DeserializeSeed, MapAccess, Visitor};

use crate::bson::BsonError;
use crate::bson::typed::error::ACCESS_ORDER;

/// Struct name under which `DateTime` serializes and deserializes.
pub(crate) const DATETIME_STRUCT: &str = "$pawells-bson::DateTime";

/// The single field of the `DateTime` marker struct: epoch milliseconds.
pub(crate) const DATETIME_FIELD: &str = "$date";

/// Presents the datetime `millis` to `visitor` as the single map entry
/// `("$date", millis)`.
///
/// Shared by the tree and the borrowing deserializer so both report the same
/// errors.
///
/// # Errors
///
/// The visitor's error; [`ACCESS_ORDER`] when it asks for the value before
/// the key; `InvalidLength` when it returns without reading the entry or
/// asks for the next key with the value unread (the map is then abandoned:
/// every later call is `InvalidLength` too, as for a document map).
pub(crate) fn visit_datetime<'de, V: Visitor<'de>>(
    millis: i64,
    visitor: V,
) -> Result<V::Value, BsonError> {
    let mut access = DateTimeAcc {
        millis,
        step: Step::Key,
    };
    let value = visitor.visit_map(&mut access)?;
    if access.step == Step::Done {
        Ok(value)
    } else {
        Err(BsonError::InvalidLength)
    }
}

/// Where a [`DateTimeAcc`] is in its single entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Key,
    Value,
    Done,
    /// The visitor asked for the next key with the value unread.
    Abandoned,
}

/// Map access over the one `("$date", i64)` entry.
struct DateTimeAcc {
    millis: i64,
    step: Step,
}

impl<'de> MapAccess<'de> for DateTimeAcc {
    type Error = BsonError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, BsonError> {
        match self.step {
            Step::Key => {}
            Step::Done => return Ok(None),
            Step::Value | Step::Abandoned => {
                self.step = Step::Abandoned;
                return Err(BsonError::InvalidLength);
            }
        }
        self.step = Step::Value;
        seed.deserialize(BorrowedStrDeserializer::<'de, BsonError>::new(
            DATETIME_FIELD,
        ))
        .map(Some)
    }

    fn next_value_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<T::Value, BsonError> {
        match self.step {
            Step::Value => {}
            Step::Abandoned => return Err(BsonError::InvalidLength),
            Step::Key | Step::Done => return Err(ACCESS_ORDER),
        }
        self.step = Step::Done;
        seed.deserialize(I64Deserializer::<BsonError>::new(self.millis))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(usize::from(self.step == Step::Key))
    }
}

#[cfg(test)]
mod tests {
    use core::fmt;

    use serde::de::{Error as _, IgnoredAny};

    use super::*;

    /// Collects the one `("$date", i64)` entry of a map.
    struct DateVisitor;

    impl<'de> Visitor<'de> for DateVisitor {
        type Value = (String, i64);

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a datetime map")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let key: String = map
                .next_key()?
                .ok_or_else(|| A::Error::invalid_length(0, &self))?;
            let millis: i64 = map.next_value()?;
            if map.next_key::<String>()?.is_some() {
                return Err(A::Error::invalid_length(2, &self));
            }
            Ok((key, millis))
        }
    }

    /// Reads the key only, or nothing, or the value first.
    #[derive(Clone, Copy)]
    enum Misuse {
        KeyOnly,
        Nothing,
        ValueFirst,
        ValueTwice,
        /// Asks for the key twice, then for the value, swallowing errors.
        KeyKeyValue,
    }

    impl<'de> Visitor<'de> for Misuse {
        type Value = ();

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a map")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            match self {
                Self::KeyOnly => {
                    map.next_key::<IgnoredAny>()?;
                }
                Self::Nothing => {}
                Self::ValueFirst => {
                    map.next_value::<IgnoredAny>()?;
                }
                Self::ValueTwice => {
                    map.next_key::<IgnoredAny>()?;
                    map.next_value::<IgnoredAny>()?;
                    map.next_value::<IgnoredAny>()?;
                }
                Self::KeyKeyValue => {
                    map.next_key::<IgnoredAny>()?;
                    let second = map.next_key::<IgnoredAny>();
                    let value = map.next_value::<IgnoredAny>();
                    if second.is_ok() || value.is_ok() {
                        return Err(A::Error::custom("abandoned map still answered"));
                    }
                }
            }
            Ok(())
        }
    }

    #[test]
    fn datetime_is_one_date_entry() {
        assert_eq!(
            visit_datetime(-42, DateVisitor),
            Ok(("$date".to_owned(), -42))
        );
    }

    #[test]
    fn an_unread_entry_is_invalid_length() {
        assert_eq!(
            visit_datetime(1, Misuse::KeyOnly),
            Err(BsonError::InvalidLength)
        );
        assert_eq!(
            visit_datetime(1, Misuse::Nothing),
            Err(BsonError::InvalidLength)
        );
    }

    #[test]
    fn asking_for_a_key_with_the_value_unread_abandons_the_map() {
        // The second key and the value after it fail, and the map stays
        // failed even though the visitor swallowed both errors.
        assert_eq!(
            visit_datetime(1, Misuse::KeyKeyValue),
            Err(BsonError::InvalidLength)
        );
    }

    #[test]
    fn a_value_without_its_key_is_an_access_order_error() {
        assert_eq!(visit_datetime(1, Misuse::ValueFirst), Err(ACCESS_ORDER));
        assert_eq!(visit_datetime(1, Misuse::ValueTwice), Err(ACCESS_ORDER));
    }
}
