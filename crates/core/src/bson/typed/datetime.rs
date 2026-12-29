//! The `DateTime` value type.

use core::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, Visitor};
use serde::ser::{Serialize, SerializeStruct, Serializer};

use crate::bson::typed::marker::{DATETIME_FIELD, DATETIME_STRUCT};

/// A BSON UTC datetime: milliseconds since the Unix epoch.
///
/// Through serde it travels as a marker struct that only this crate's
/// serializers and deserializers recognise, so it survives a round trip
/// through the value model without degrading to an integer.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::DateTime;
///
/// let at = DateTime::from_millis(1_700_000_000_000);
/// assert_eq!(at.millis(), 1_700_000_000_000);
/// assert_eq!(format!("{at:?}"), "DateTime(<redacted>)");
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DateTime(i64);

impl DateTime {
    /// A datetime from milliseconds since the Unix epoch.
    #[must_use]
    pub const fn from_millis(millis: i64) -> Self {
        Self(millis)
    }

    /// Milliseconds since the Unix epoch.
    #[must_use]
    pub const fn millis(self) -> i64 {
        self.0
    }
}

impl fmt::Debug for DateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DateTime(<redacted>)")
    }
}

impl Serialize for DateTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct(DATETIME_STRUCT, 1)?;
        state.serialize_field(DATETIME_FIELD, &self.0)?;
        state.end()
    }
}

/// The only key a `DateTime` marker map may carry.
struct MarkerKey;

impl<'de> Deserialize<'de> for MarkerKey {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct KeyVisitor;

        impl Visitor<'_> for KeyVisitor {
            type Value = MarkerKey;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("the datetime marker key")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<MarkerKey, E> {
                if v == DATETIME_FIELD {
                    Ok(MarkerKey)
                } else {
                    Err(E::unknown_field(v, &[DATETIME_FIELD]))
                }
            }
        }

        deserializer.deserialize_identifier(KeyVisitor)
    }
}

struct DateTimeVisitor;

impl<'de> Visitor<'de> for DateTimeVisitor {
    type Value = DateTime;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a datetime")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<DateTime, A::Error> {
        let Some(MarkerKey) = map.next_key::<MarkerKey>()? else {
            return Err(de::Error::missing_field(DATETIME_FIELD));
        };
        let millis = map.next_value::<i64>()?;
        if map.next_key::<MarkerKey>()?.is_some() {
            return Err(de::Error::duplicate_field(DATETIME_FIELD));
        }
        Ok(DateTime(millis))
    }
}

impl<'de> Deserialize<'de> for DateTime {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_struct(DATETIME_STRUCT, &[DATETIME_FIELD], DateTimeVisitor)
    }
}

#[cfg(test)]
mod tests {
    use serde::de::IntoDeserializer;
    use serde::de::value::{Error as ValueError, MapDeserializer};

    use super::*;

    fn from_entries(entries: Vec<(&'static str, i64)>) -> Result<DateTime, ValueError> {
        DateTime::deserialize(MapDeserializer::new(entries.into_iter()))
    }

    #[test]
    fn deserializes_single_date_entry() {
        assert_eq!(
            from_entries(vec![("$date", 42)]).unwrap(),
            DateTime::from_millis(42)
        );
    }

    #[test]
    fn rejects_other_shapes() {
        assert!(from_entries(vec![]).is_err());
        assert!(from_entries(vec![("other", 1)]).is_err());
        assert!(from_entries(vec![("$date", 1), ("$date", 2)]).is_err());
        assert!(from_entries(vec![("$date", 1), ("x", 2)]).is_err());
        assert!(
            DateTime::deserialize(
                5_i64.into_deserializer() as de::value::I64Deserializer<ValueError>
            )
            .is_err()
        );
    }

    #[test]
    fn round_trip_and_order() {
        assert_eq!(DateTime::from_millis(-5).millis(), -5);
        assert!(DateTime::from_millis(1) < DateTime::from_millis(2));
    }

    #[test]
    fn debug_is_value_free() {
        assert_eq!(
            format!("{:?}", DateTime::from_millis(123_456)),
            "DateTime(<redacted>)"
        );
    }
}
