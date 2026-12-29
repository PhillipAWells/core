//! The tree deserializer and `from_value` / `from_document`.

use std::collections::btree_map;
use std::slice;

use serde::Deserialize;
use serde::de::value::BorrowedStrDeserializer;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};

use super::budget::Budget;
use super::de_enum;
use super::error::ACCESS_ORDER;
use super::hint::{Hint, Kind, expect};
use super::marker::{self, DATETIME_STRUCT};
use crate::bson::{BsonDocument, BsonError, BsonValue, Limits};

/// The kind of a value, for the hint table.
fn kind_of(value: &BsonValue) -> Kind {
    match value {
        BsonValue::Null => Kind::Null,
        BsonValue::Bool(_) => Kind::Bool,
        BsonValue::Int(_) => Kind::Int,
        BsonValue::Double(_) => Kind::Double,
        BsonValue::String(_) => Kind::String,
        BsonValue::Binary(_) => Kind::Binary,
        BsonValue::DateTime(_) => Kind::DateTime,
        BsonValue::Array(_) => Kind::Array,
        BsonValue::Document(_) => Kind::Document,
    }
}

/// A serde deserializer over one borrowed [`BsonValue`].
pub(crate) struct TreeDe<'a, 'de> {
    pub(crate) value: &'de BsonValue,
    pub(crate) budget: &'a mut Budget,
}

impl<'a, 'de> TreeDe<'a, 'de> {
    /// A deserializer for `value`, counting against `budget`.
    pub(crate) fn new(value: &'de BsonValue, budget: &'a mut Budget) -> Self {
        Self { value, budget }
    }

    /// Checks the hint against the value's kind.
    fn check(&self, hint: Hint) -> Result<(), BsonError> {
        expect(hint, kind_of(self.value))
    }
}

/// Sequence access over the elements of an array.
struct SeqAcc<'a, 'de> {
    iter: slice::Iter<'de, BsonValue>,
    budget: &'a mut Budget,
}

impl<'de> SeqAccess<'de> for SeqAcc<'_, 'de> {
    type Error = BsonError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, BsonError> {
        let Some(value) = self.iter.next() else {
            return Ok(None);
        };
        self.budget.element()?;
        read_child(value, self.budget, |budget| {
            seed.deserialize(TreeDe::new(value, budget))
        })
        .map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.iter.len())
    }
}

/// Map access over the entries of a document, in document order.
struct MapAcc<'a, 'de> {
    iter: btree_map::Iter<'de, String, BsonValue>,
    pending: Option<&'de BsonValue>,
    /// Set when the visitor asked for a key while a value was unread; every
    /// later call is then `InvalidLength`.
    abandoned: bool,
    budget: &'a mut Budget,
}

impl<'de> MapAccess<'de> for MapAcc<'_, 'de> {
    type Error = BsonError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, BsonError> {
        if self.abandoned || self.pending.is_some() {
            // The visitor asked for the next key without reading the value.
            self.abandoned = true;
            return Err(BsonError::InvalidLength);
        }
        let Some((key, value)) = self.iter.next() else {
            return Ok(None);
        };
        self.budget.element()?;
        self.pending = Some(value);
        seed.deserialize(KeyDe(key.as_str())).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, BsonError> {
        if self.abandoned {
            return Err(BsonError::InvalidLength);
        }
        let value = self.pending.take().ok_or(ACCESS_ORDER)?;
        read_child(value, self.budget, |budget| {
            seed.deserialize(TreeDe::new(value, budget))
        })
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.iter.len())
    }
}

/// Hands `value`, a child of a container, to `run` and keeps the budget
/// complete afterwards, as the borrowing path settles its cursor.
///
/// When `run` fails, the budget is tainted: the target may swallow the error
/// with part of `value` uncounted, so the read path counts the whole input
/// again before it returns. When `run` succeeds without opening `value` (a
/// seed that never used its deserializer, or swallowed a hint error), the
/// subtree is counted here.
///
/// # Errors
///
/// The error of `run`, or the budget error of counting the unopened subtree.
pub(crate) fn read_child<T>(
    value: &BsonValue,
    budget: &mut Budget,
    run: impl FnOnce(&mut Budget) -> Result<T, BsonError>,
) -> Result<T, BsonError> {
    let entered = budget.entered();
    let result = run(budget);
    if result.is_err() {
        budget.taint();
    } else if budget.entered() == entered {
        account(value, budget)?;
    }
    result
}

/// Finishes a tree read: the result of the target, unless the input exceeds
/// the limits.
///
/// `from_slice` reports a byte-level or limit error of the input before any
/// error of the target, and returns `Ok` only for input within the limits.
/// The tree path matches it: when the target failed, swallowed an error or
/// never opened the root, `count` counts the whole input against a fresh
/// budget in document order, and its first error wins.
fn finish_root<T>(
    result: Result<T, BsonError>,
    budget: &Budget,
    limits: &Limits,
    count: impl FnOnce(&mut Budget) -> Result<(), BsonError>,
) -> Result<T, BsonError> {
    if result.is_ok() && !budget.tainted() && budget.entered() > 0 {
        return result;
    }
    count(&mut Budget::new(limits))?;
    result
}

/// Drives `visitor` over the entries of `doc`, one container level deep.
fn visit_document<'de, V: Visitor<'de>>(
    doc: &'de BsonDocument,
    budget: &mut Budget,
    visitor: V,
) -> Result<V::Value, BsonError> {
    budget.enter()?;
    let mut acc = MapAcc {
        iter: doc.iter(),
        pending: None,
        abandoned: false,
        budget: &mut *budget,
    };
    let result = visitor.visit_map(&mut acc);
    // A key whose value was never read is a leftover entry too. Leftover
    // entries are not counted here: the error taints the budget, and the
    // read path then counts the whole input (`finish_root`).
    let leftover = acc.iter.len() + usize::from(acc.pending.is_some());
    budget.leave();
    let result = match result {
        Ok(_) if leftover > 0 => Err(BsonError::InvalidLength),
        other => other,
    };
    if result.is_err() {
        budget.taint();
    }
    result
}

/// Counts the containers and elements below an ignored `value` against
/// `budget`, as visiting them would, so that the tree path enforces the same
/// depth and element limits on ignored subtrees as the borrowing path.
pub(crate) fn account(value: &BsonValue, budget: &mut Budget) -> Result<(), BsonError> {
    match value {
        BsonValue::Array(items) => account_children(items.iter(), budget),
        BsonValue::Document(doc) => account_children(doc.iter().map(|(_, value)| value), budget),
        _ => Ok(()),
    }
}

/// Enters one container level and accounts each child as an element.
fn account_children<'v>(
    children: impl Iterator<Item = &'v BsonValue>,
    budget: &mut Budget,
) -> Result<(), BsonError> {
    budget.enter()?;
    let result = (|| {
        for child in children {
            budget.element()?;
            account(child, budget)?;
        }
        Ok(())
    })();
    budget.leave();
    result
}

/// Drives `visitor` over the elements of `items`, one container level deep.
fn visit_array<'de, V: Visitor<'de>>(
    items: &'de [BsonValue],
    budget: &mut Budget,
    visitor: V,
) -> Result<V::Value, BsonError> {
    budget.enter()?;
    let mut acc = SeqAcc {
        iter: items.iter(),
        budget: &mut *budget,
    };
    let result = visitor.visit_seq(&mut acc);
    let leftover = acc.iter.len();
    budget.leave();
    let result = match result {
        Ok(_) if leftover > 0 => Err(BsonError::InvalidLength),
        other => other,
    };
    if result.is_err() {
        budget.taint();
    }
    result
}

impl<'de> Deserializer<'de> for TreeDe<'_, 'de> {
    type Error = BsonError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        match self.value {
            BsonValue::Null => visitor.visit_unit(),
            BsonValue::Bool(b) => visitor.visit_bool(*b),
            BsonValue::Int(i) => visitor.visit_i64(*i),
            BsonValue::Double(d) => visitor.visit_f64(*d),
            BsonValue::String(s) => visitor.visit_borrowed_str(s),
            BsonValue::Binary(b) => visitor.visit_borrowed_bytes(b),
            BsonValue::DateTime(millis) => marker::visit_datetime(*millis, visitor),
            BsonValue::Array(items) => visit_array(items, self.budget, visitor),
            BsonValue::Document(doc) => visit_document(doc, self.budget, visitor),
        }
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Bool)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_i128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_u128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Integer)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Float)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Float)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Char)?;
        match self.value {
            BsonValue::String(s) => {
                let mut chars = s.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => visitor.visit_char(c),
                    _ => Err(BsonError::TypeMismatch),
                }
            }
            _ => Err(BsonError::TypeMismatch),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Text)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Text)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Bytes)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Bytes)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Option)?;
        match self.value {
            BsonValue::Null => visitor.visit_none(),
            _ => visitor.visit_some(self),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Unit)?;
        visitor.visit_unit()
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

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Seq)?;
        self.deserialize_any(visitor)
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

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Map)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        if name == DATETIME_STRUCT {
            self.check(Hint::DateTime)?;
        } else {
            self.check(Hint::Map)?;
        }
        self.deserialize_any(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        self.check(Hint::Enum)?;
        de_enum::visit_enum(self.value, self.budget, visitor)
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        self.check(Hint::Text)?;
        self.deserialize_any(visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        account(self.value, self.budget)?;
        visitor.visit_unit()
    }

    fn is_human_readable(&self) -> bool {
        false
    }
}

/// Deserializer for a document key: always a borrowed string.
struct KeyDe<'de>(&'de str);

impl<'de> Deserializer<'de> for KeyDe<'de> {
    type Error = BsonError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        visitor.visit_borrowed_str(self.0)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        visitor.visit_enum(BorrowedStrDeserializer::<BsonError>::new(self.0))
    }

    fn is_human_readable(&self) -> bool {
        false
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct
        identifier ignored_any
    }
}

/// Root deserializer over a [`BsonDocument`]: only document-shaped targets.
struct DocDe<'a, 'de> {
    doc: &'de BsonDocument,
    budget: &'a mut Budget,
}

impl<'de> Deserializer<'de> for DocDe<'_, 'de> {
    type Error = BsonError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        visit_document(self.doc, self.budget, visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        // The root document is a level and its single entry an element, as on
        // the borrowing path and in `from_value`, with the same error order.
        de_enum::visit_document_enum(self.doc, self.budget, visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, BsonError> {
        // A root document is never a DateTime, as on the borrowing path.
        if name == DATETIME_STRUCT {
            return Err(BsonError::TypeMismatch);
        }
        visit_document(self.doc, self.budget, visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, BsonError> {
        account_children(self.doc.iter().map(|(_, value)| value), self.budget)?;
        visitor.visit_unit()
    }

    fn is_human_readable(&self) -> bool {
        false
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map
        identifier
    }
}

/// Deserializes a `T` from a borrowed [`BsonValue`].
///
/// Strings and bytes of the target may borrow from `value`. Matching is
/// strict: an integer never satisfies a float target and the reverse.
///
/// # Errors
///
/// A [`BsonError`] when the value does not match `T` or exceeds `limits`.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{BsonValue, Limits, from_value};
///
/// let n: i64 = from_value(&BsonValue::Int(7), &Limits::default()).unwrap();
/// assert_eq!(n, 7);
/// assert!(from_value::<f64>(&BsonValue::Int(7), &Limits::default()).is_err());
/// ```
pub fn from_value<'de, T: Deserialize<'de>>(
    value: &'de BsonValue,
    limits: &Limits,
) -> Result<T, BsonError> {
    let mut budget = Budget::new(limits);
    let result = T::deserialize(TreeDe::new(value, &mut budget));
    finish_root(result, &budget, limits, |fresh| account(value, fresh))
}

/// Deserializes a `T` from a borrowed [`BsonDocument`].
///
/// # Errors
///
/// A [`BsonError`] when the document does not match `T` or exceeds `limits`.
///
/// # Examples
///
/// ```
/// use pawells_core::bson::{BsonDocument, BsonValue, Limits, from_document};
/// use std::collections::BTreeMap;
///
/// let doc = BsonDocument::new().with_field("a", BsonValue::Int(1)).unwrap();
/// let map: BTreeMap<String, i64> = from_document(&doc, &Limits::default()).unwrap();
/// assert_eq!(map["a"], 1);
/// ```
pub fn from_document<'de, T: Deserialize<'de>>(
    doc: &'de BsonDocument,
    limits: &Limits,
) -> Result<T, BsonError> {
    let mut budget = Budget::new(limits);
    let result = T::deserialize(DocDe {
        doc,
        budget: &mut budget,
    });
    finish_root(result, &budget, limits, |fresh| {
        account_children(doc.iter().map(|(_, value)| value), fresh)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bson::typed::marker::DATETIME_FIELD;
    use std::collections::BTreeMap;
    use std::fmt;

    fn lim() -> Limits {
        Limits::default()
    }

    fn arr(n: usize) -> BsonValue {
        let mut v = BsonValue::Null;
        for _ in 0..n {
            v = BsonValue::Array(vec![v]);
        }
        v
    }

    /// Accepts any value and recurses into sequences.
    struct Any;

    impl<'de> Deserialize<'de> for Any {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> Visitor<'de> for V {
                type Value = Any;
                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("any")
                }
                fn visit_unit<E>(self) -> Result<Any, E> {
                    Ok(Any)
                }
                fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Any, A::Error> {
                    while a.next_element::<Any>()?.is_some() {}
                    Ok(Any)
                }
            }
            d.deserialize_any(V)
        }
    }

    /// A map visitor that reads nothing.
    struct Skip;

    impl<'de> Deserialize<'de> for Skip {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> Visitor<'de> for V {
                type Value = Skip;
                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("map")
                }
                fn visit_map<A: MapAccess<'de>>(self, _a: A) -> Result<Skip, A::Error> {
                    Ok(Skip)
                }
            }
            d.deserialize_map(V)
        }
    }

    /// A DateTime-marker target.
    struct Dt(i64);

    impl<'de> Deserialize<'de> for Dt {
        fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> Visitor<'de> for V {
                type Value = Dt;
                fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.write_str("dt")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Dt, A::Error> {
                    let key: Option<String> = a.next_key()?;
                    assert_eq!(key.as_deref(), Some(DATETIME_FIELD));
                    Ok(Dt(a.next_value()?))
                }
            }
            d.deserialize_struct(DATETIME_STRUCT, &[DATETIME_FIELD], V)
        }
    }

    #[test]
    fn scalars() {
        assert_eq!(from_value::<bool>(&BsonValue::Bool(true), &lim()), Ok(true));
        assert_eq!(from_value::<u8>(&BsonValue::Int(200), &lim()), Ok(200));
        assert_eq!(from_value::<f64>(&BsonValue::Double(1.5), &lim()), Ok(1.5));
        assert_eq!(
            from_value::<char>(&BsonValue::String("x".into()), &lim()),
            Ok('x')
        );
        assert_eq!(
            from_value::<char>(&BsonValue::String("xy".into()), &lim()),
            Err(BsonError::TypeMismatch)
        );
        assert_eq!(from_value::<()>(&BsonValue::Null, &lim()), Ok(()));
    }

    #[test]
    fn strict_mismatches() {
        assert_eq!(
            from_value::<f64>(&BsonValue::Int(1), &lim()),
            Err(BsonError::TypeMismatch)
        );
        assert_eq!(
            from_value::<i64>(&BsonValue::Double(1.0), &lim()),
            Err(BsonError::TypeMismatch)
        );
        assert_eq!(
            from_value::<i64>(&BsonValue::DateTime(1), &lim()),
            Err(BsonError::TypeMismatch)
        );
        assert_eq!(
            from_value::<u32>(&BsonValue::String("1".into()), &lim()),
            Err(BsonError::TypeMismatch)
        );
    }

    #[test]
    fn option_and_borrowed() {
        assert_eq!(
            from_value::<Option<i64>>(&BsonValue::Null, &lim()),
            Ok(None)
        );
        assert_eq!(
            from_value::<Option<i64>>(&BsonValue::Int(3), &lim()),
            Ok(Some(3))
        );
        let s = BsonValue::String("hi".into());
        let borrowed: &str = from_value(&s, &lim()).unwrap();
        assert_eq!(borrowed, "hi");
        if let BsonValue::String(inner) = &s {
            assert!(std::ptr::eq(borrowed, inner.as_str()));
        }
        let bin = BsonValue::Binary(vec![1, 2]);
        assert_eq!(from_value::<&[u8]>(&bin, &lim()), Ok(&[1u8, 2][..]));
    }

    #[test]
    fn seq_and_length_errors() {
        let v = BsonValue::Array(vec![BsonValue::Int(1), BsonValue::Int(2)]);
        assert_eq!(from_value::<Vec<i64>>(&v, &lim()), Ok(vec![1, 2]));
        assert_eq!(from_value::<(i64, i64)>(&v, &lim()), Ok((1, 2)));
        assert_eq!(
            from_value::<(i64, i64, i64)>(&v, &lim()),
            Err(BsonError::InvalidLength)
        );
        assert_eq!(
            from_value::<(i64,)>(&v, &lim()),
            Err(BsonError::InvalidLength)
        );
    }

    #[test]
    fn map_roundtrip_and_order() {
        let doc = BsonDocument::new()
            .with_field("b", BsonValue::Int(2))
            .and_then(|d| d.with_field("a", BsonValue::Int(1)))
            .unwrap();
        let m: BTreeMap<String, i64> = from_document(&doc, &lim()).unwrap();
        let pairs: Vec<_> = m.into_iter().collect();
        assert_eq!(pairs, vec![("a".to_string(), 1), ("b".to_string(), 2)]);
        let v = BsonValue::Document(doc);
        assert!(from_value::<BTreeMap<String, i64>>(&v, &lim()).is_ok());
        assert_eq!(
            from_value::<BTreeMap<String, String>>(&v, &lim()),
            Err(BsonError::TypeMismatch)
        );
    }

    #[test]
    fn leftover_map_entries_are_invalid_length() {
        let doc = BsonDocument::new()
            .with_field("a", BsonValue::Null)
            .unwrap();
        assert_eq!(
            from_document::<Skip>(&doc, &lim()).err(),
            Some(BsonError::InvalidLength)
        );
    }

    #[test]
    fn depth_limit() {
        assert!(from_value::<Any>(&arr(32), &lim()).is_ok());
        assert_eq!(
            from_value::<Any>(&arr(33), &lim()).err(),
            Some(BsonError::DepthExceeded { offset: None })
        );
    }

    #[test]
    fn element_limit() {
        let limits = Limits {
            max_elements: 2,
            ..Limits::default()
        };
        let v = BsonValue::Array(vec![
            BsonValue::Int(1),
            BsonValue::Int(2),
            BsonValue::Int(3),
        ]);
        assert_eq!(
            from_value::<Vec<i64>>(&v, &limits),
            Err(BsonError::SizeExceeded { offset: None })
        );
    }

    #[derive(Debug, PartialEq, serde::Deserialize)]
    enum E {
        U,
        N(i64),
        T(i64, String),
        S { a: i64, b: bool },
    }

    fn one(key: &str, value: BsonValue) -> BsonDocument {
        BsonDocument::new().with_field(key, value).unwrap()
    }

    #[test]
    fn root_enum_variants() {
        let n = one("N", BsonValue::Int(5));
        assert_eq!(from_document::<E>(&n, &lim()), Ok(E::N(5)));
        let t = one(
            "T",
            BsonValue::Array(vec![BsonValue::Int(1), BsonValue::String("x".into())]),
        );
        assert_eq!(from_document::<E>(&t, &lim()), Ok(E::T(1, "x".into())));
        let inner = BsonDocument::new()
            .with_field("a", BsonValue::Int(2))
            .and_then(|d| d.with_field("b", BsonValue::Bool(true)))
            .unwrap();
        let s = one("S", BsonValue::Document(inner));
        assert_eq!(from_document::<E>(&s, &lim()), Ok(E::S { a: 2, b: true }));
    }

    #[test]
    fn root_enum_errors() {
        let two = BsonDocument::new()
            .with_field("U", BsonValue::Null)
            .and_then(|d| d.with_field("N", BsonValue::Int(1)))
            .unwrap();
        assert_eq!(
            from_document::<E>(&two, &lim()),
            Err(BsonError::InvalidLength)
        );
        assert_eq!(
            from_document::<E>(&BsonDocument::new(), &lim()),
            Err(BsonError::InvalidLength)
        );
        assert!(from_document::<E>(&one("Z", BsonValue::Null), &lim()).is_err());
        assert_eq!(
            from_document::<E>(&one("U", BsonValue::Int(1)), &lim()),
            Err(BsonError::TypeMismatch)
        );
        // The unit variant has no document form, Null payload included.
        assert_eq!(
            from_document::<E>(&one("U", BsonValue::Null), &lim()),
            Err(BsonError::TypeMismatch)
        );
    }

    #[test]
    fn datetime_marker() {
        assert_eq!(
            from_value::<Dt>(&BsonValue::DateTime(9), &lim()).unwrap().0,
            9
        );
        assert!(from_value::<Dt>(&BsonValue::Int(9), &lim()).is_err());
    }
}
