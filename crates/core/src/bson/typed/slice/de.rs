//! The borrowing deserializer and `from_slice`.
//!
//! [`ValueDe`] deserializes one [`Entry`] pulled from a [`Cursor`]; strings,
//! keys and bytes are handed to the visitor as slices of the input. The root
//! document is already open when `Cursor::new` returns, so it is driven by
//! the private `RootDe`, which pulls the root frame's entries directly.

use serde::Deserialize;
use serde::de::value::BorrowedStrDeserializer;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, Visitor};

use super::access;
use super::reader::{Cursor, Entry, Frame, Value, check};
use crate::bson::typed::error::{ACCESS_ORDER, MISSING_KEY};
use crate::bson::typed::hint::{Hint, Kind, expect};
use crate::bson::typed::marker::DATETIME_STRUCT;
use crate::bson::{BsonError, Limits};

/// A serde deserializer over one [`Entry`] of a [`Cursor`].
pub(crate) struct ValueDe<'a, 'de> {
    pub(crate) cursor: &'a mut Cursor<'de>,
    pub(crate) parent: &'a Frame,
    pub(crate) entry: Entry<'de>,
}

impl<'a, 'de> ValueDe<'a, 'de> {
    /// A deserializer for `entry`, a child of `parent`.
    pub(crate) fn new(cursor: &'a mut Cursor<'de>, parent: &'a Frame, entry: Entry<'de>) -> Self {
        Self {
            cursor,
            parent,
            entry,
        }
    }

    /// Checks the kind of the entry against `hint`.
    fn expect(&self, hint: Hint) -> Result<(), BsonError> {
        expect(hint, kind_of(&self.entry.value))
    }
}

/// The kind of a cursor value.
fn kind_of(value: &Value<'_>) -> Kind {
    match value {
        Value::Null => Kind::Null,
        Value::Bool(_) => Kind::Bool,
        Value::Int(_) => Kind::Int,
        Value::Double(_) => Kind::Double,
        Value::Str(_) => Kind::String,
        Value::Bin(_) => Kind::Binary,
        Value::DateTime(_) => Kind::DateTime,
        Value::Arr(_) => Kind::Array,
        Value::Doc(_) => Kind::Document,
    }
}

/// Implements the hint-checked `deserialize_*` methods that forward to
/// `deserialize_any` after `expect`.
macro_rules! checked {
    ($($method:ident => $hint:ident),* $(,)?) => {
        $(
            fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
                self.expect(Hint::$hint)?;
                self.deserialize_any(visitor)
            }
        )*
    };
}

impl<'de> Deserializer<'de> for ValueDe<'_, 'de> {
    type Error = BsonError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        let Entry { key, value } = self.entry;
        match value {
            Value::Null => visitor.visit_unit(),
            Value::Bool(flag) => visitor.visit_bool(flag),
            Value::Int(number) => visitor.visit_i64(number),
            Value::Double(number) => visitor.visit_f64(number),
            Value::Str(text) => visitor.visit_borrowed_str(text),
            Value::Bin(bytes) => visitor.visit_borrowed_bytes(bytes),
            Value::DateTime(millis) => access::visit_datetime(
                Entry {
                    key,
                    value: Value::DateTime(millis),
                },
                visitor,
            ),
            Value::Doc(pending) => access::visit_map(
                self.cursor,
                self.parent,
                Entry {
                    key,
                    value: Value::Doc(pending),
                },
                visitor,
            ),
            Value::Arr(pending) => access::visit_seq(
                self.cursor,
                self.parent,
                Entry {
                    key,
                    value: Value::Arr(pending),
                },
                visitor,
            ),
        }
    }

    checked! {
        deserialize_bool => Bool,
        deserialize_i8 => Integer,
        deserialize_i16 => Integer,
        deserialize_i32 => Integer,
        deserialize_i64 => Integer,
        deserialize_i128 => Integer,
        deserialize_u8 => Integer,
        deserialize_u16 => Integer,
        deserialize_u32 => Integer,
        deserialize_u64 => Integer,
        deserialize_u128 => Integer,
        deserialize_f32 => Float,
        deserialize_f64 => Float,
        deserialize_str => Text,
        deserialize_string => Text,
        deserialize_identifier => Text,
        deserialize_bytes => Bytes,
        deserialize_byte_buf => Bytes,
        deserialize_unit => Unit,
        deserialize_seq => Seq,
        deserialize_map => Map,
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.expect(Hint::Char)?;
        let Value::Str(text) = self.entry.value else {
            return Err(BsonError::TypeMismatch);
        };
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(single), None) => visitor.visit_char(single),
            _ => Err(BsonError::TypeMismatch),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        if matches!(self.entry.value, Value::Null) {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        if name == DATETIME_STRUCT {
            self.expect(Hint::DateTime)?;
        } else {
            self.expect(Hint::Map)?;
        }
        self.deserialize_any(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        self.expect(Hint::Enum)?;
        access::visit_enum(self.cursor, self.parent, self.entry, visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.cursor.skip(self.parent, self.entry)?;
        visitor.visit_unit()
    }

    fn is_human_readable(&self) -> bool {
        false
    }
}

/// A deserializer over the already open root document.
struct RootDe<'a, 'de> {
    cursor: &'a mut Cursor<'de>,
    frame: &'a mut Frame,
    /// Set once the root frame has been read to its end.
    done: &'a mut bool,
}

impl<'de> RootDe<'_, 'de> {
    /// Drives `visitor` over the root entries as a map.
    fn visit_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        let mut access = RootMap {
            cursor: &mut *self.cursor,
            frame: &mut *self.frame,
            pending: None,
            abandoned: false,
        };
        let value = visitor.visit_map(&mut access)?;
        let abandoned = access.abandoned;
        if let Some(entry) = access.pending.take() {
            // A key whose value was never read: validate it, then report it.
            self.cursor.skip(self.frame, entry)?;
            return Err(BsonError::InvalidLength);
        }
        if abandoned {
            self.cursor.drain(self.frame)?;
            *self.done = true;
            return Err(BsonError::InvalidLength);
        }
        self.finish()?;
        Ok(value)
    }

    /// Requires the root frame to have no further entries.
    fn finish(self) -> Result<(), BsonError> {
        match self.cursor.next(self.frame)? {
            None => {
                *self.done = true;
                Ok(())
            }
            Some(_) => Err(BsonError::InvalidLength),
        }
    }
}

/// Map access over the entries of the root frame.
struct RootMap<'a, 'de> {
    cursor: &'a mut Cursor<'de>,
    frame: &'a mut Frame,
    pending: Option<Entry<'de>>,
    /// Set when the visitor asked for a key while a value was unread; every
    /// later call is then `InvalidLength`, as on the tree path.
    abandoned: bool,
}

impl<'de> MapAccess<'de> for RootMap<'_, 'de> {
    type Error = BsonError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, BsonError> {
        if self.abandoned {
            return Err(BsonError::InvalidLength);
        }
        if let Some(entry) = self.pending.take() {
            // The visitor asked for the next key without reading the value.
            self.cursor.skip(self.frame, entry)?;
            self.abandoned = true;
            return Err(BsonError::InvalidLength);
        }
        let Some(entry) = self.cursor.next(self.frame)? else {
            return Ok(None);
        };
        let key = entry.key.ok_or(MISSING_KEY)?;
        self.pending = Some(entry);
        seed.deserialize(BorrowedStrDeserializer::<BsonError>::new(key))
            .map(Some)
    }

    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, BsonError> {
        if self.abandoned {
            return Err(BsonError::InvalidLength);
        }
        let entry = self.pending.take().ok_or(ACCESS_ORDER)?;
        access::read_entry(self.cursor, self.frame, entry, |de| seed.deserialize(de))
    }
}

/// Implements `deserialize_*` methods that a root document never satisfies.
macro_rules! root_mismatch {
    ($($method:ident)*) => {
        $(
            fn $method<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, BsonError> {
                Err(BsonError::TypeMismatch)
            }
        )*
    };
}

impl<'de> Deserializer<'de> for RootDe<'_, 'de> {
    type Error = BsonError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.visit_map(visitor)
    }

    root_mismatch! {
        deserialize_bool deserialize_i8 deserialize_i16 deserialize_i32
        deserialize_i64 deserialize_i128 deserialize_u8 deserialize_u16
        deserialize_u32 deserialize_u64 deserialize_u128 deserialize_f32
        deserialize_f64 deserialize_char deserialize_str deserialize_string
        deserialize_identifier deserialize_bytes deserialize_byte_buf
        deserialize_unit deserialize_seq
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        visitor.visit_some(self)
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _visitor: V,
    ) -> Result<V::Value, BsonError> {
        Err(BsonError::TypeMismatch)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        _len: usize,
        _visitor: V,
    ) -> Result<V::Value, BsonError> {
        Err(BsonError::TypeMismatch)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _len: usize,
        _visitor: V,
    ) -> Result<V::Value, BsonError> {
        Err(BsonError::TypeMismatch)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.visit_map(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        if name == DATETIME_STRUCT {
            return Err(BsonError::TypeMismatch);
        }
        self.visit_map(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        let value = access::visit_wrapper(self.cursor, self.frame, visitor)?;
        *self.done = true;
        Ok(value)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.cursor.drain(self.frame)?;
        *self.done = true;
        visitor.visit_unit()
    }

    fn is_human_readable(&self) -> bool {
        false
    }
}

/// Deserializes the root document of `bytes` into a `T`; also returns
/// whether the cursor was tainted (see `Cursor::tainted`).
fn drive<'de, T: Deserialize<'de>>(
    bytes: &'de [u8],
    limits: &Limits,
) -> (Result<T, BsonError>, bool) {
    let (mut cursor, mut frame) = match Cursor::new(bytes, limits) {
        Ok(opened) => opened,
        Err(error) => return (Err(error), true),
    };
    let mut done = false;
    let result = T::deserialize(RootDe {
        cursor: &mut cursor,
        frame: &mut frame,
        done: &mut done,
    });
    let result = match result {
        Ok(_) if !done => cursor.drain(&mut frame).and(Err(BsonError::InvalidLength)),
        other => other,
    };
    (result, cursor.tainted)
}

/// Deserializes a `T` from canonical BSON bytes, borrowing strings and bytes
/// from the input where the target allows it.
///
/// The input is validated as it is read, with the rules of [`crate::bson::validate`]
/// and without building a tree. The root must be a document, so the target
/// has to be a struct, a map or another document-shaped type.
///
/// # Errors
///
/// A [`BsonError`] when the input is not canonical BSON, does not match `T`
/// or exceeds `limits`. A byte-level error always wins over a type error:
/// when the deserialization fails, the input is validated on its own and the
/// validation error, if any, is returned.
///
/// # Performance
///
/// A successful call reads the input once, unless the target swallowed an
/// error (a seed that discards a failed `deserialize` and returns `Ok`): the
/// input is then validated in a second pass before `Ok` is returned, and the
/// subtree the target left partly read is validated again from its start. A
/// failing call reads the input a second time: the byte check starts again from offset 0 rather than resuming where
/// the typed pass stopped, because its verdict depends on the state the typed
/// pass carried (depth, element count, key order). The extra pass is linear in
/// the input, bounded by `max_bytes`, and only taken on the error path.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{encode, from_slice, BsonDocument, BsonValue, Limits};
/// use serde::Deserialize;
///
/// #[derive(Deserialize)]
/// struct Person<'a> {
///     name: &'a str,
///     age: i64,
/// }
///
/// let limits = Limits::default();
/// let document = BsonDocument::new()
///     .with_field("name", BsonValue::String("ada".to_owned()))?
///     .with_field("age", BsonValue::Int(36))?;
/// let bytes = encode(&document, &limits)?;
/// let person: Person<'_> = from_slice(&bytes, &limits)?;
/// assert_eq!((person.name, person.age), ("ada", 36));
/// # Ok::<(), pawells_core::bson::BsonError>(())
/// ```
pub fn from_slice<'de, T: Deserialize<'de>>(
    bytes: &'de [u8],
    limits: &Limits,
) -> Result<T, BsonError> {
    match drive(bytes, limits) {
        (Ok(value), false) => Ok(value),
        // The target swallowed an error: `Ok` still means the whole input is
        // valid, so validate it on its own.
        (Ok(value), true) => check(bytes, limits).map(|()| value),
        (Err(error), _) => match check(bytes, limits) {
            Err(byte_error) => Err(byte_error),
            Ok(()) => Err(error),
        },
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;
    use std::collections::BTreeMap;

    use serde::Deserialize;
    use serde::de::IgnoredAny;

    use super::*;
    use crate::bson::{BsonDocument, BsonValue, encode, validate};

    fn limits() -> Limits {
        Limits::default()
    }

    fn doc(fields: Vec<(&str, BsonValue)>) -> Vec<u8> {
        let mut document = BsonDocument::new();
        for (key, value) in fields {
            document = document.with_field(key, value).unwrap();
        }
        encode(&document, &limits()).unwrap()
    }

    fn within(outer: &[u8], inner: &[u8]) -> bool {
        let start = outer.as_ptr() as usize;
        let end = start + outer.len();
        let at = inner.as_ptr() as usize;
        at >= start && at + inner.len() <= end
    }

    #[derive(Deserialize, Debug, PartialEq)]
    struct Scalars {
        flag: bool,
        n: i32,
        big: i64,
        small: u8,
        f: f64,
        s: String,
        c: char,
        none: Option<i64>,
        some: Option<i64>,
        unit: (),
    }

    #[test]
    fn scalars_of_every_kind() {
        let bytes = doc(vec![
            ("flag", BsonValue::Bool(true)),
            ("n", BsonValue::Int(-5)),
            ("big", BsonValue::Int(1 << 40)),
            ("small", BsonValue::Int(200)),
            ("f", BsonValue::Double(1.5)),
            ("s", BsonValue::String("hi".to_owned())),
            ("c", BsonValue::String("x".to_owned())),
            ("none", BsonValue::Null),
            ("some", BsonValue::Int(7)),
            ("unit", BsonValue::Null),
        ]);
        let got: Scalars = from_slice(&bytes, &limits()).unwrap();
        assert_eq!(
            got,
            Scalars {
                flag: true,
                n: -5,
                big: 1 << 40,
                small: 200,
                f: 1.5,
                s: "hi".to_owned(),
                c: 'x',
                none: None,
                some: Some(7),
                unit: (),
            }
        );
    }

    #[derive(Deserialize)]
    struct Borrowed<'a> {
        text: &'a str,
        data: &'a [u8],
        #[serde(borrow)]
        cow: Cow<'a, str>,
    }

    #[test]
    fn borrowed_fields_point_into_the_input() {
        let bytes = doc(vec![
            ("text", BsonValue::String("hello".to_owned())),
            ("data", BsonValue::Binary(vec![1, 2, 3])),
            ("cow", BsonValue::String("world".to_owned())),
        ]);
        let got: Borrowed<'_> = from_slice(&bytes, &limits()).unwrap();
        assert_eq!(got.text, "hello");
        assert_eq!(got.data, [1, 2, 3]);
        assert_eq!(got.cow, "world");
        assert!(within(&bytes, got.text.as_bytes()));
        assert!(within(&bytes, got.data));
        assert!(matches!(got.cow, Cow::Borrowed(_)));
        assert!(within(&bytes, got.cow.as_bytes()));
    }

    #[test]
    fn newtype_and_collections() {
        #[derive(Deserialize, Debug, PartialEq)]
        struct Id(i64);
        #[derive(Deserialize, Debug, PartialEq)]
        struct Holder {
            id: Id,
            list: Vec<i64>,
            pair: (i64, String),
            map: BTreeMap<String, i64>,
        }
        let inner = BsonDocument::new()
            .with_field("k", BsonValue::Int(2))
            .unwrap();
        let bytes = doc(vec![
            ("id", BsonValue::Int(9)),
            (
                "list",
                BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)]),
            ),
            (
                "pair",
                BsonValue::Array(vec![BsonValue::Int(1), BsonValue::String("a".to_owned())]),
            ),
            ("map", BsonValue::Document(inner)),
        ]);
        let got: Holder = from_slice(&bytes, &limits()).unwrap();
        assert_eq!(got.id, Id(9));
        assert_eq!(got.list, [1, 2]);
        assert_eq!(got.pair, (1, "a".to_owned()));
        assert_eq!(got.map.get("k"), Some(&2));
    }

    #[test]
    fn strict_types_are_not_coerced() {
        #[derive(Deserialize, Debug)]
        struct F {
            #[allow(dead_code, reason = "only the failing deserialization is tested")]
            f: f64,
        }
        let bytes = doc(vec![("f", BsonValue::Int(1))]);
        assert_eq!(
            from_slice::<F>(&bytes, &limits()).unwrap_err(),
            BsonError::TypeMismatch
        );
    }

    #[test]
    fn unknown_fields_are_skipped_but_validated() {
        #[derive(Deserialize, Debug)]
        struct Only {
            a: i64,
        }
        let bytes = doc(vec![
            ("a", BsonValue::Int(1)),
            (
                "z",
                BsonValue::Array(vec![BsonValue::String("x".to_owned())]),
            ),
        ]);
        assert_eq!(from_slice::<Only>(&bytes, &limits()).unwrap().a, 1);

        // Corrupt the skipped string's terminator: the skip must still reject.
        let mut bad = bytes.clone();
        let at = bad.len().saturating_sub(3);
        if let Some(byte) = bad.get_mut(at) {
            *byte = 1;
        }
        let expected = validate(&bad, &limits()).unwrap_err();
        assert_eq!(from_slice::<Only>(&bad, &limits()).unwrap_err(), expected);
        assert_eq!(
            from_slice::<IgnoredAny>(&bad, &limits()).unwrap_err(),
            expected
        );
    }

    #[test]
    fn byte_error_wins_over_type_error() {
        #[derive(Deserialize, Debug)]
        struct Wants {
            #[allow(dead_code, reason = "only the failing deserialization is tested")]
            a: String,
        }
        let mut bytes = doc(vec![("a", BsonValue::Int(1)), ("b", BsonValue::Int(2))]);
        assert_eq!(
            from_slice::<Wants>(&bytes, &limits()).unwrap_err(),
            BsonError::TypeMismatch
        );
        bytes.push(0);
        let expected = validate(&bytes, &limits()).unwrap_err();
        assert_eq!(
            from_slice::<Wants>(&bytes, &limits()).unwrap_err(),
            expected
        );
    }

    #[test]
    fn root_must_be_a_document_shape() {
        let bytes = doc(vec![("a", BsonValue::Int(1))]);
        assert_eq!(
            from_slice::<i64>(&bytes, &limits()).unwrap_err(),
            BsonError::TypeMismatch
        );
        assert_eq!(
            from_slice::<Vec<i64>>(&bytes, &limits()).unwrap_err(),
            BsonError::TypeMismatch
        );
    }

    #[test]
    fn root_enum() {
        #[derive(Deserialize, Debug, PartialEq)]
        enum E {
            New(i64),
            Pair(i64, i64),
            Rec { x: i64 },
        }
        let bytes = doc(vec![("New", BsonValue::Int(3))]);
        assert_eq!(from_slice::<E>(&bytes, &limits()).unwrap(), E::New(3));
        let bytes = doc(vec![(
            "Pair",
            BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)]),
        )]);
        assert_eq!(from_slice::<E>(&bytes, &limits()).unwrap(), E::Pair(1, 2));
        let rec = BsonDocument::new()
            .with_field("x", BsonValue::Int(4))
            .unwrap();
        let bytes = doc(vec![("Rec", BsonValue::Document(rec))]);
        assert_eq!(from_slice::<E>(&bytes, &limits()).unwrap(), E::Rec { x: 4 });
        let bytes = doc(vec![("New", BsonValue::Int(3)), ("Pair", BsonValue::Null)]);
        assert_eq!(
            from_slice::<E>(&bytes, &limits()).unwrap_err(),
            BsonError::InvalidLength
        );
    }

    #[test]
    fn leftover_entries_are_invalid_length() {
        #[derive(Deserialize, Debug)]
        struct T {
            #[allow(dead_code, reason = "only the failing deserialization is tested")]
            a: i64,
            #[allow(dead_code, reason = "only the failing deserialization is tested")]
            t: (i64,),
        }
        let bytes = doc(vec![
            ("a", BsonValue::Int(1)),
            (
                "t",
                BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)]),
            ),
        ]);
        assert_eq!(
            from_slice::<T>(&bytes, &limits()).unwrap_err(),
            BsonError::InvalidLength
        );
    }
}
