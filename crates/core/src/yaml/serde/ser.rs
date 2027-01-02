//! `to_value`: serialize any `Serialize` type into a [`Value`].
//!
//! The mapping follows `docs/spec-serde.md` (R326, R330 to R333). Budgets are
//! counted while serializing: depth (the root container is level 1, a tag
//! directly inside a tag is one more level, capped at
//! `min(max_depth, MAX_RECURSION)`), every produced value against `max_nodes`,
//! and every string against `max_scalar_bytes`. `Some` and newtype structs add
//! no level; more than `MAX_WRAPPERS` of them on one path from the root is a
//! depth error. A mapping key or variant key equal to the reserved key of the
//! tagged marker is an error (R331).

use std::cell::Cell;

use ::serde::Serialize;
use ::serde::ser::{
    self, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant, Serializer,
};

use super::error::{SerError, SerKind};
use super::marker::{TAGGED_FIELD, TAGGED_STRUCT};
use super::source::{MAX_RECURSION, MAX_WRAPPERS};
use crate::yaml::error::LimitKind;
use crate::yaml::limits::Limits;
use crate::yaml::value::{Mapping, Number, Tag, Tagged, Value};

/// Budget state shared by every serializer of one `to_value` call.
struct State<'a> {
    limits: &'a Limits,
    nodes: Cell<usize>,
    ceiling: usize,
}

impl<'a> State<'a> {
    fn new(limits: &'a Limits) -> Self {
        Self {
            limits,
            nodes: Cell::new(0),
            ceiling: limits.max_depth().min(MAX_RECURSION),
        }
    }

    /// Counts `n` produced values against `max_nodes`.
    fn count(&self, n: usize) -> Result<(), SerError> {
        let total = self.nodes.get().saturating_add(n);
        if total > self.limits.max_nodes() {
            return Err(limit(LimitKind::Nodes));
        }
        self.nodes.set(total);
        Ok(())
    }

    /// Checks that `level` is within the depth ceiling.
    const fn check_depth(&self, level: usize) -> Result<(), SerError> {
        if level > self.ceiling {
            return Err(limit(LimitKind::Depth));
        }
        Ok(())
    }

    /// A counted string value, checked against `max_scalar_bytes`.
    fn string(&self, text: &str) -> Result<Value, SerError> {
        if text.len() > self.limits.max_scalar_bytes() {
            return Err(limit(LimitKind::ScalarBytes));
        }
        self.count(1)?;
        Ok(Value::String(text.to_owned()))
    }
}

const fn limit(kind: LimitKind) -> SerError {
    SerError::new(SerKind::Limit(kind))
}

const fn unsupported(what: &'static str) -> SerError {
    SerError::new(SerKind::Unsupported { what })
}

const fn marker_error() -> SerError {
    SerError::new(SerKind::Marker)
}

const fn reserved_key() -> SerError {
    SerError::new(SerKind::ReservedKey)
}

/// Where a value sits relative to a tagged marker. Every position but `Plain`
/// is directly inside a tag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Position {
    /// Not directly inside a tag.
    Plain,
    /// The `(tag, value)` field of the marker: a tuple here is the pair, which
    /// is not a level of its own.
    MarkerField,
    /// An element of that pair.
    PairElement,
}

/// Builds a [`Value`] from serde calls under a [`Limits`] budget.
///
/// Recursion is bounded by two budgets of the path from the root: `depth` and
/// `wrappers`. A serializer for anything below this one is derived from it, so
/// neither count starts again. Only a single tag recurses without adding to
/// either, in two steps: from the marker to its field (the pair), and from the
/// pair to its element. A further tag at either place is a level.
#[derive(Clone, Copy)]
pub(crate) struct ValueSerializer<'a> {
    state: &'a State<'a>,
    /// Number of enclosing levels: containers and directly nested tags.
    depth: usize,
    position: Position,
    /// `Some` and newtype struct wrappers on the path from the root.
    wrappers: usize,
}

impl<'a> ValueSerializer<'a> {
    /// The serializer of the root value.
    const fn root(state: &'a State<'a>) -> Self {
        Self {
            state,
            depth: 0,
            position: Position::Plain,
            wrappers: 0,
        }
    }

    /// The serializer of what a container at `level` holds.
    const fn below(self, level: usize) -> Self {
        Self {
            depth: level,
            position: Position::Plain,
            ..self
        }
    }

    /// This serializer behind one more transparent wrapper, or `Limit(Depth)`.
    /// The position is kept: a wrapper does not separate two tags.
    fn wrapped(mut self) -> Result<Self, SerError> {
        if self.wrappers >= MAX_WRAPPERS {
            return Err(limit(LimitKind::Depth));
        }
        self.wrappers = self.wrappers.saturating_add(1);
        Ok(self)
    }

    /// Enters a tagged marker. A single tag is not a level; a tag directly
    /// inside a tag is one, checked before anything below it is serialized.
    fn enter_tag(mut self) -> Result<TaggedSer<'a>, SerError> {
        if self.position != Position::Plain {
            self.depth = self.depth.saturating_add(1);
            self.state.check_depth(self.depth)?;
        }
        self.position = Position::MarkerField;
        Ok(TaggedSer {
            field: self,
            pair: None,
        })
    }

    /// A counted number value.
    fn number(&self, number: Number) -> Result<Value, SerError> {
        self.state.count(1)?;
        Ok(Value::Number(number))
    }

    /// A counted non-string scalar.
    fn scalar(&self, value: Value) -> Result<Value, SerError> {
        self.state.count(1)?;
        Ok(value)
    }

    /// Enters a container: depth check and one counted node.
    fn enter(&self) -> Result<usize, SerError> {
        let level = self.depth.saturating_add(1);
        self.state.check_depth(level)?;
        self.state.count(1)?;
        Ok(level)
    }

    /// Enters the outer mapping of a variant wrapper (`Variant: payload`) and
    /// builds its key.
    fn enter_variant(&self, variant: &'static str) -> Result<(usize, Value), SerError> {
        let level = self.enter()?;
        if variant == TAGGED_FIELD {
            return Err(reserved_key());
        }
        let key = self.state.string(variant)?;
        Ok((level, key))
    }
}

impl<'a> Serializer for ValueSerializer<'a> {
    type Ok = Value;
    type Error = SerError;
    type SerializeSeq = SeqSer<'a>;
    type SerializeTuple = SeqSer<'a>;
    type SerializeTupleStruct = SeqSer<'a>;
    type SerializeTupleVariant = SeqSer<'a>;
    type SerializeMap = MapSer<'a>;
    type SerializeStruct = StructSer<'a>;
    type SerializeStructVariant = MapSer<'a>;

    fn serialize_bool(self, v: bool) -> Result<Value, SerError> {
        self.scalar(Value::Bool(v))
    }

    fn serialize_i8(self, v: i8) -> Result<Value, SerError> {
        self.number(Number::from_i64(i64::from(v)))
    }

    fn serialize_i16(self, v: i16) -> Result<Value, SerError> {
        self.number(Number::from_i64(i64::from(v)))
    }

    fn serialize_i32(self, v: i32) -> Result<Value, SerError> {
        self.number(Number::from_i64(i64::from(v)))
    }

    fn serialize_i64(self, v: i64) -> Result<Value, SerError> {
        self.number(Number::from_i64(v))
    }

    fn serialize_i128(self, _v: i128) -> Result<Value, SerError> {
        Err(unsupported("i128"))
    }

    fn serialize_u8(self, v: u8) -> Result<Value, SerError> {
        self.number(Number::from_i64(i64::from(v)))
    }

    fn serialize_u16(self, v: u16) -> Result<Value, SerError> {
        self.number(Number::from_i64(i64::from(v)))
    }

    fn serialize_u32(self, v: u32) -> Result<Value, SerError> {
        self.number(Number::from_i64(i64::from(v)))
    }

    fn serialize_u64(self, v: u64) -> Result<Value, SerError> {
        self.number(Number::from_u64(v))
    }

    fn serialize_u128(self, _v: u128) -> Result<Value, SerError> {
        Err(unsupported("u128"))
    }

    fn serialize_f32(self, v: f32) -> Result<Value, SerError> {
        self.number(Number::from_f64(f64::from(v)))
    }

    fn serialize_f64(self, v: f64) -> Result<Value, SerError> {
        self.number(Number::from_f64(v))
    }

    fn serialize_char(self, v: char) -> Result<Value, SerError> {
        let mut buffer = [0_u8; 4];
        self.state.string(v.encode_utf8(&mut buffer))
    }

    fn serialize_str(self, v: &str) -> Result<Value, SerError> {
        self.state.string(v)
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<Value, SerError> {
        self.enter()?;
        self.state.count(v.len())?;
        Ok(Value::Sequence(
            v.iter()
                .map(|byte| Value::Number(Number::from_i64(i64::from(*byte))))
                .collect(),
        ))
    }

    fn serialize_none(self) -> Result<Value, SerError> {
        self.scalar(Value::Null)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Value, SerError> {
        value.serialize(self.wrapped()?)
    }

    fn serialize_unit(self) -> Result<Value, SerError> {
        self.scalar(Value::Null)
    }

    fn serialize_unit_struct(self, name: &'static str) -> Result<Value, SerError> {
        if name == TAGGED_STRUCT {
            return Err(marker_error());
        }
        self.scalar(Value::Null)
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
    ) -> Result<Value, SerError> {
        self.state.string(variant)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<Value, SerError> {
        if name == TAGGED_STRUCT {
            return Err(marker_error());
        }
        value.serialize(self.wrapped()?)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Value, SerError> {
        let (level, key) = self.enter_variant(variant)?;
        let payload = value.serialize(self.below(level))?;
        Ok(wrap(Some(key), payload))
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<SeqSer<'a>, SerError> {
        // The marker field holds a tuple; no other sequence stands for it.
        if self.position == Position::MarkerField {
            return Err(marker_error());
        }
        let level = self.enter()?;
        Ok(SeqSer::new(self.below(level), len, None))
    }

    fn serialize_tuple(self, len: usize) -> Result<SeqSer<'a>, SerError> {
        if self.position == Position::MarkerField {
            // The `(tag, value)` pair of the tagged marker is not a level.
            let element = Self {
                position: Position::PairElement,
                ..self
            };
            return Ok(SeqSer::new(element, Some(len), None));
        }
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<SeqSer<'a>, SerError> {
        if name == TAGGED_STRUCT {
            return Err(marker_error());
        }
        self.serialize_seq(Some(len))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<SeqSer<'a>, SerError> {
        let (outer, key) = self.enter_variant(variant)?;
        let inner = outer.saturating_add(1);
        self.state.check_depth(inner)?;
        self.state.count(1)?;
        Ok(SeqSer::new(self.below(inner), Some(len), Some(key)))
    }

    fn serialize_map(self, len: Option<usize>) -> Result<MapSer<'a>, SerError> {
        let level = self.enter()?;
        Ok(MapSer::new(self.below(level), len, None))
    }

    fn serialize_struct(self, name: &'static str, len: usize) -> Result<StructSer<'a>, SerError> {
        if name == TAGGED_STRUCT {
            if len != 1 {
                return Err(marker_error());
            }
            return self.enter_tag().map(StructSer::Tagged);
        }
        let level = self.enter()?;
        Ok(StructSer::Map(MapSer::new(
            self.below(level),
            Some(len),
            None,
        )))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        _index: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<MapSer<'a>, SerError> {
        let (outer, key) = self.enter_variant(variant)?;
        let inner = outer.saturating_add(1);
        self.state.check_depth(inner)?;
        self.state.count(1)?;
        Ok(MapSer::new(self.below(inner), Some(len), Some(key)))
    }

    fn is_human_readable(&self) -> bool {
        true
    }
}

/// Wraps `payload` as `{ key: payload }` when a variant key is present.
fn wrap(key: Option<Value>, payload: Value) -> Value {
    match key {
        Some(key) => {
            let mut map = Mapping::with_capacity(1);
            map.insert(key, payload);
            Value::Mapping(map)
        }
        None => payload,
    }
}

/// Sequence, tuple, tuple struct and tuple variant serializer.
pub(crate) struct SeqSer<'a> {
    /// The serializer each element is written with.
    element: ValueSerializer<'a>,
    items: Vec<Value>,
    variant: Option<Value>,
}

impl<'a> SeqSer<'a> {
    fn new(element: ValueSerializer<'a>, len: Option<usize>, variant: Option<Value>) -> Self {
        // The hint is untrusted input: cap the pre-allocation.
        let capacity = len.unwrap_or(0).min(1024);
        Self {
            element,
            items: Vec::with_capacity(capacity),
            variant,
        }
    }

    fn push<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        let item = value.serialize(self.element)?;
        self.items.push(item);
        Ok(())
    }

    fn finish(self) -> Value {
        wrap(self.variant, Value::Sequence(self.items))
    }
}

impl SerializeSeq for SeqSer<'_> {
    type Ok = Value;
    type Error = SerError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        self.push(value)
    }

    fn end(self) -> Result<Value, SerError> {
        Ok(self.finish())
    }
}

impl SerializeTuple for SeqSer<'_> {
    type Ok = Value;
    type Error = SerError;

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        self.push(value)
    }

    fn end(self) -> Result<Value, SerError> {
        Ok(self.finish())
    }
}

impl SerializeTupleStruct for SeqSer<'_> {
    type Ok = Value;
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        self.push(value)
    }

    fn end(self) -> Result<Value, SerError> {
        Ok(self.finish())
    }
}

impl SerializeTupleVariant for SeqSer<'_> {
    type Ok = Value;
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        self.push(value)
    }

    fn end(self) -> Result<Value, SerError> {
        Ok(self.finish())
    }
}

/// Map, struct and struct variant serializer.
pub(crate) struct MapSer<'a> {
    /// The serializer each key and value is written with.
    entry: ValueSerializer<'a>,
    map: Mapping,
    key: Option<Value>,
    variant: Option<Value>,
}

impl<'a> MapSer<'a> {
    fn new(entry: ValueSerializer<'a>, len: Option<usize>, variant: Option<Value>) -> Self {
        let capacity = len.unwrap_or(0).min(1024);
        Self {
            entry,
            map: Mapping::with_capacity(capacity),
            key: None,
            variant,
        }
    }

    fn check_reserved(&self, key: &Value) -> Result<(), SerError> {
        if matches!(key, Value::String(text) if text == TAGGED_FIELD) {
            return Err(reserved_key());
        }
        Ok(())
    }

    fn insert(&mut self, key: Value, value: Value) -> Result<(), SerError> {
        self.check_reserved(&key)?;
        if self.map.insert_if_absent(key, value) {
            Ok(())
        } else {
            Err(SerError::new(SerKind::DuplicateKey))
        }
    }

    fn field<T: ?Sized + Serialize>(
        &mut self,
        name: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        let key = self.entry.state.string(name)?;
        self.check_reserved(&key)?;
        let value = value.serialize(self.entry)?;
        self.insert(key, value)
    }

    fn finish(self) -> Value {
        wrap(self.variant, Value::Mapping(self.map))
    }
}

impl SerializeMap for MapSer<'_> {
    type Ok = Value;
    type Error = SerError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), SerError> {
        self.key = Some(key.serialize(self.entry)?);
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), SerError> {
        let Some(key) = self.key.take() else {
            // serde guarantees a key first; a misbehaving caller is a custom error.
            return Err(<SerError as ser::Error>::custom("value without key"));
        };
        // The reserved key fails before the value is serialized.
        self.check_reserved(&key)?;
        let value = value.serialize(self.entry)?;
        self.insert(key, value)
    }

    fn end(self) -> Result<Value, SerError> {
        Ok(self.finish())
    }
}

impl SerializeStructVariant for MapSer<'_> {
    type Ok = Value;
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        self.field(key, value)
    }

    fn end(self) -> Result<Value, SerError> {
        Ok(self.finish())
    }
}

/// The struct serializer: an ordinary mapping or the tagged marker.
pub(crate) enum StructSer<'a> {
    Map(MapSer<'a>),
    Tagged(TaggedSer<'a>),
}

/// Collects the one `(tag, value)` field of the tagged marker.
pub(crate) struct TaggedSer<'a> {
    /// The serializer the field is written with.
    field: ValueSerializer<'a>,
    pair: Option<Value>,
}

impl SerializeStruct for StructSer<'_> {
    type Ok = Value;
    type Error = SerError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), SerError> {
        match self {
            Self::Map(map) => map.field(key, value),
            Self::Tagged(tagged) => {
                if key != TAGGED_FIELD || tagged.pair.is_some() {
                    return Err(marker_error());
                }
                tagged.pair = Some(value.serialize(tagged.field)?);
                Ok(())
            }
        }
    }

    fn end(self) -> Result<Value, SerError> {
        match self {
            Self::Map(map) => Ok(map.finish()),
            Self::Tagged(tagged) => {
                let Some(Value::Sequence(items)) = tagged.pair else {
                    return Err(marker_error());
                };
                let mut items = items.into_iter();
                let (Some(Value::String(tag)), Some(inner), None) =
                    (items.next(), items.next(), items.next())
                else {
                    return Err(marker_error());
                };
                tagged.field.state.count(1)?;
                Ok(Value::Tagged(Box::new(Tagged::new(Tag::new(tag), inner))))
            }
        }
    }
}

/// Serializes `value` into a [`Value`] under the default [`Limits`].
///
/// # Errors
///
/// [`SerError`] when the value cannot be represented or a budget is exceeded.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{Value, to_value};
///
/// assert_eq!(to_value(&true).ok(), Some(Value::Bool(true)));
/// ```
pub fn to_value<T: Serialize + ?Sized>(value: &T) -> Result<Value, SerError> {
    to_value_with(value, &Limits::new())
}

/// Serializes `value` into a [`Value`] under `limits`.
///
/// Depth is capped at the smaller of `max_depth` and 256. It counts containers,
/// and every tag directly inside another tag (with nothing but `Some` and
/// newtype structs between them). A single tag adds no level, so a parsed
/// [`Value`], which never nests tags, is measured by its containers alone.
/// Whatever `max_depth` is, more than 1024 `Some` and newtype struct wrappers
/// on one path from the root are a depth error too; the wrappers of siblings do
/// not add up. `max_nodes` bounds the number of produced values and
/// `max_scalar_bytes` every string.
///
/// The two depth budgets bound how often the serializer recurses on one path,
/// not the stack that this takes: no stack size is guaranteed to be enough for
/// every accepted value. A caller on a small stack lowers `max_depth`.
/// Recursion that makes no call on this serializer is not seen and not
/// bounded: a `Serialize` implementation that delegates directly, as in an
/// untagged newtype variant, and the wrappers that serde's adapters for
/// `flatten` and internally tagged enums, or its buffering, handle themselves.
///
/// A mapping key or variant key equal to `$pawells-yaml::tagged`, the reserved key
/// of the tagged marker, is an error: a typed read would reject it.
/// `#[serde(flatten)]` on a tagged node produces that key.
///
/// # Errors
///
/// [`SerError`] when the value cannot be represented or a budget is exceeded.
pub fn to_value_with<T: Serialize + ?Sized>(value: &T, limits: &Limits) -> Result<Value, SerError> {
    let state = State::new(limits);
    value.serialize(ValueSerializer::root(&state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde::Serialize;
    use std::collections::BTreeMap;

    fn s(text: &str) -> Value {
        Value::String(text.to_owned())
    }

    fn int(n: i64) -> Value {
        Value::Number(Number::from_i64(n))
    }

    /// A value whose serialization always fails.
    struct Failing;

    impl Serialize for Failing {
        fn serialize<S: ::serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
            Err(<S::Error as ser::Error>::custom("value"))
        }
    }

    #[test]
    fn the_reserved_key_is_checked_before_its_value_is_serialized() {
        let mut reserved = BTreeMap::new();
        reserved.insert(TAGGED_FIELD, Failing);
        assert_eq!(
            to_value(&reserved),
            Err(SerError::new(SerKind::ReservedKey))
        );
        let mut ordinary = BTreeMap::new();
        ordinary.insert("a", Failing);
        assert_ne!(
            to_value(&ordinary),
            Err(SerError::new(SerKind::ReservedKey))
        );
        assert!(to_value(&ordinary).is_err());
    }

    fn map(entries: Vec<(Value, Value)>) -> Value {
        let mut mapping = Mapping::new();
        for (key, value) in entries {
            mapping.insert(key, value);
        }
        Value::Mapping(mapping)
    }

    #[test]
    fn scalars() {
        assert_eq!(to_value(&true), Ok(Value::Bool(true)));
        assert_eq!(to_value(&-5_i8), Ok(int(-5)));
        assert_eq!(to_value(&7_u32), Ok(int(7)));
        assert_eq!(to_value(&'x'), Ok(s("x")));
        assert_eq!(to_value("abc"), Ok(s("abc")));
        assert_eq!(to_value(&()), Ok(Value::Null));
        assert_eq!(to_value(&None::<u8>), Ok(Value::Null));
        assert_eq!(to_value(&Some(3_u8)), Ok(int(3)));
        assert_eq!(to_value(&Some(Some(3_u8))), Ok(int(3)));
    }

    #[test]
    fn u64_above_i64_max_is_uint() {
        assert_eq!(
            to_value(&u64::MAX),
            Ok(Value::Number(Number::from_u64(u64::MAX)))
        );
        assert_eq!(to_value(&5_u64), Ok(int(5)));
    }

    #[test]
    fn wide_integers_are_unsupported() {
        let expect = |what| Err(SerError::new(SerKind::Unsupported { what }));
        assert_eq!(to_value(&1_i128), expect("i128"));
        assert_eq!(to_value(&1_u128), expect("u128"));
    }

    #[test]
    fn floats() {
        assert_eq!(to_value(&1.5_f32), Ok(Value::Number(Number::from_f64(1.5))));
        assert_eq!(
            to_value(&f64::NAN),
            Ok(Value::Number(Number::from_f64(f64::NAN)))
        );
        assert_eq!(
            to_value(&f64::INFINITY),
            Ok(Value::Number(Number::from_f64(f64::INFINITY)))
        );
        assert_ne!(to_value(&1.0_f64), to_value(&1_i64));
    }

    #[test]
    fn bytes_are_integer_sequences() {
        struct Bytes;
        impl Serialize for Bytes {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_bytes(&[1, 2, 255])
            }
        }
        assert_eq!(
            to_value(&Bytes),
            Ok(Value::Sequence(vec![int(1), int(2), int(255)]))
        );
    }

    #[test]
    fn sequences_tuples_arrays_maps() {
        assert_eq!(
            to_value(&vec![1_u8, 2]),
            Ok(Value::Sequence(vec![int(1), int(2)]))
        );
        assert_eq!(
            to_value(&(1_u8, "a")),
            Ok(Value::Sequence(vec![int(1), s("a")]))
        );
        assert_eq!(
            to_value(&[true, false]),
            Ok(Value::Sequence(vec![Value::Bool(true), Value::Bool(false)]))
        );
        let mut tree = BTreeMap::new();
        tree.insert(2_u8, "b");
        tree.insert(1_u8, "a");
        assert_eq!(
            to_value(&tree),
            Ok(map(vec![(int(1), s("a")), (int(2), s("b"))]))
        );
    }

    #[derive(Serialize)]
    struct Point {
        y: i32,
        x: i32,
    }

    #[derive(Serialize)]
    struct Unit;

    #[derive(Serialize)]
    struct New(u8);

    #[derive(Serialize)]
    struct Pair(u8, u8);

    #[test]
    fn structs_keep_declaration_order() {
        let Ok(Value::Mapping(mapping)) = to_value(&Point { y: 1, x: 2 }) else {
            panic!("not a mapping");
        };
        let keys: Vec<_> = mapping.keys().cloned().collect();
        assert_eq!(keys, vec![s("y"), s("x")]);
        assert_eq!(to_value(&Unit), Ok(Value::Null));
        assert_eq!(to_value(&New(4)), Ok(int(4)));
        assert_eq!(
            to_value(&Pair(1, 2)),
            Ok(Value::Sequence(vec![int(1), int(2)]))
        );
    }

    #[derive(Serialize, Clone)]
    enum E {
        Unit,
        New(u8),
        Tuple(u8, u8),
        Struct { a: u8 },
    }

    #[test]
    fn enum_variants() {
        assert_eq!(to_value(&E::Unit), Ok(s("Unit")));
        assert_eq!(to_value(&E::New(1)), Ok(map(vec![(s("New"), int(1))])));
        assert_eq!(
            to_value(&E::Tuple(1, 2)),
            Ok(map(vec![(
                s("Tuple"),
                Value::Sequence(vec![int(1), int(2)])
            )]))
        );
        assert_eq!(
            to_value(&E::Struct { a: 1 }),
            Ok(map(vec![(s("Struct"), map(vec![(s("a"), int(1))]))]))
        );
    }

    #[derive(Serialize)]
    #[serde(tag = "t")]
    enum Internal {
        A { v: u8 },
    }

    #[derive(Serialize)]
    #[serde(tag = "t", content = "c")]
    enum Adjacent {
        A(u8),
    }

    #[derive(Serialize)]
    #[serde(untagged)]
    enum Untagged {
        A(u8),
        B { s: String },
    }

    #[derive(Serialize)]
    struct Flat {
        a: u8,
        #[serde(flatten)]
        rest: Point,
        #[serde(skip_serializing_if = "Option::is_none")]
        gone: Option<u8>,
    }

    #[test]
    fn serde_machinery() {
        assert_eq!(
            to_value(&Internal::A { v: 1 }),
            Ok(map(vec![(s("t"), s("A")), (s("v"), int(1))]))
        );
        assert_eq!(
            to_value(&Adjacent::A(1)),
            Ok(map(vec![(s("t"), s("A")), (s("c"), int(1))]))
        );
        assert_eq!(to_value(&Untagged::A(1)), Ok(int(1)));
        assert_eq!(
            to_value(&Untagged::B { s: "x".into() }),
            Ok(map(vec![(s("s"), s("x"))]))
        );
        assert_eq!(
            to_value(&Flat {
                a: 1,
                rest: Point { y: 2, x: 3 },
                gone: None
            }),
            Ok(map(vec![
                (s("a"), int(1)),
                (s("y"), int(2)),
                (s("x"), int(3))
            ]))
        );
    }

    struct PairsAsMap(Vec<(&'static str, u8)>);

    impl Serialize for PairsAsMap {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut map = serializer.serialize_map(Some(self.0.len()))?;
            for (key, value) in &self.0 {
                map.serialize_entry(key, value)?;
            }
            map.end()
        }
    }

    #[test]
    fn complex_keys_and_duplicates() {
        let mut tree = BTreeMap::new();
        tree.insert(vec![1_u8], 1_u8);
        let Ok(Value::Mapping(mapping)) = to_value(&tree) else {
            panic!("not a mapping");
        };
        assert_eq!(mapping.get(&Value::Sequence(vec![int(1)])), Some(&int(1)));

        let pairs = PairsAsMap(vec![("k", 1), ("k", 2)]);
        assert_eq!(to_value(&pairs), Err(SerError::new(SerKind::DuplicateKey)));
    }

    /// Serializes the tagged marker with a configurable shape.
    struct Marker {
        name: &'static str,
        field: &'static str,
        fields: usize,
        pair: bool,
    }

    const fn ok_marker() -> Marker {
        Marker {
            name: TAGGED_STRUCT,
            field: TAGGED_FIELD,
            fields: 1,
            pair: true,
        }
    }

    impl Serialize for Marker {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut out = serializer.serialize_struct(self.name, self.fields)?;
            for _ in 0..self.fields {
                if self.pair {
                    out.serialize_field(self.field, &("!t", 1_u8))?;
                } else {
                    out.serialize_field(self.field, &1_u8)?;
                }
            }
            out.end()
        }
    }

    #[test]
    fn tagged_marker() {
        assert_eq!(
            to_value(&ok_marker()),
            Ok(Value::Tagged(Box::new(Tagged::new(Tag::new("!t"), int(1)))))
        );
        let marker = Err(SerError::new(SerKind::Marker));
        let wrong_field = Marker {
            field: "other",
            ..ok_marker()
        };
        let wrong_shape = Marker {
            pair: false,
            ..ok_marker()
        };
        let two = Marker {
            fields: 2,
            ..ok_marker()
        };
        assert_eq!(to_value(&wrong_field), marker);
        assert_eq!(to_value(&wrong_shape), marker);
        assert_eq!(to_value(&two), marker);
        let other_name = Marker {
            name: "Other",
            field: "x",
            ..ok_marker()
        };
        assert!(to_value(&other_name).is_ok());
    }

    /// The marker with a `(tag, value)` field that is not a tuple.
    struct PairAs(PairForm);

    #[derive(Clone, Copy)]
    enum PairForm {
        Seq,
        TupleStruct,
    }

    impl Serialize for PairAs {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            struct Pair(PairForm);
            impl Serialize for Pair {
                fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                    match self.0 {
                        PairForm::Seq => {
                            let mut out = serializer.serialize_seq(Some(2))?;
                            SerializeSeq::serialize_element(&mut out, "!t")?;
                            SerializeSeq::serialize_element(&mut out, &1_u8)?;
                            SerializeSeq::end(out)
                        }
                        PairForm::TupleStruct => {
                            let mut out = serializer.serialize_tuple_struct("Pair", 2)?;
                            SerializeTupleStruct::serialize_field(&mut out, "!t")?;
                            SerializeTupleStruct::serialize_field(&mut out, &1_u8)?;
                            SerializeTupleStruct::end(out)
                        }
                    }
                }
            }
            let mut out = serializer.serialize_struct(TAGGED_STRUCT, 1)?;
            out.serialize_field(TAGGED_FIELD, &Some(Pair(self.0)))?;
            out.end()
        }
    }

    #[test]
    fn the_marker_pair_must_be_a_tuple() {
        for form in [PairForm::Seq, PairForm::TupleStruct] {
            for limits in [Limits::new(), Limits::new().with_max_depth(0)] {
                assert_eq!(
                    to_value_with(&PairAs(form), &limits),
                    Err(SerError::new(SerKind::Marker))
                );
            }
        }
    }

    /// `.1` wrappers around an empty map, each a `Some` or, when `.0` is set, a
    /// newtype struct.
    struct Wrappers(bool, usize);

    impl Serialize for Wrappers {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let Self(newtype, count) = *self;
            let Some(rest) = count.checked_sub(1) else {
                return serializer.serialize_map(Some(0))?.end();
            };
            let next = Self(newtype, rest);
            if newtype {
                serializer.serialize_newtype_struct("N", &next)
            } else {
                serializer.serialize_some(&next)
            }
        }
    }

    #[derive(Serialize)]
    struct Flattened {
        #[serde(flatten)]
        rest: Wrappers,
    }

    #[derive(Serialize)]
    #[serde(tag = "t")]
    enum InternalNewtype {
        A(Wrappers),
    }

    /// Serde's adapters for `flatten` and internally tagged enums pass a
    /// wrapper on to themselves, so the serializer never sees it (R333).
    #[test]
    fn wrappers_behind_serde_adapters_are_not_counted() {
        on_stack(DEEP_STACK_MIB, || {
            for newtype in [false, true] {
                let direct = Wrappers(newtype, 2000);
                assert_eq!(to_value(&direct), depth_error());
                let flattened = Flattened {
                    rest: Wrappers(newtype, 2000),
                };
                assert_eq!(to_value(&flattened), Ok(map(vec![])));
            }
            // The internally tagged adapter refuses `Some`.
            assert_eq!(
                to_value(&InternalNewtype::A(Wrappers(true, 2000))),
                Ok(map(vec![(s("t"), s("A"))]))
            );
        });
    }

    #[test]
    fn tagged_marker_depth_is_transparent() {
        // The sequence is level 1; the `(tag, value)` pair would be level 2
        // if it counted, so this fails without `in_pair`.
        let limits = Limits::new().with_max_depth(1);
        let tagged = vec![ok_marker()];
        let expected = Value::Sequence(vec![Value::Tagged(Box::new(Tagged::new(
            Tag::new("!t"),
            int(1),
        )))]);
        assert_eq!(to_value_with(&tagged, &limits), Ok(expected));
        assert!(to_value_with(&ok_marker(), &Limits::new().with_max_depth(0)).is_ok());
    }

    #[derive(Serialize)]
    enum Outer {
        New(E),
        Tuple(E, E),
        Struct { e: E },
        Seq(Vec<u8>),
        Map(BTreeMap<u8, u8>),
    }

    #[test]
    fn enums_nest_in_every_variant_kind() {
        let inner = [
            (E::Unit, s("Unit")),
            (E::New(1), map(vec![(s("New"), int(1))])),
            (
                E::Tuple(1, 2),
                map(vec![(s("Tuple"), Value::Sequence(vec![int(1), int(2)]))]),
            ),
            (
                E::Struct { a: 1 },
                map(vec![(s("Struct"), map(vec![(s("a"), int(1))]))]),
            ),
        ];
        for (value, expected) in inner {
            assert_eq!(to_value(&value), Ok(expected.clone()));
            assert_eq!(
                to_value(&Outer::New(value.clone())),
                Ok(map(vec![(s("New"), expected.clone())]))
            );
            assert_eq!(
                to_value(&Outer::Tuple(value.clone(), value.clone())),
                Ok(map(vec![(
                    s("Tuple"),
                    Value::Sequence(vec![expected.clone(), expected.clone()])
                )]))
            );
            assert_eq!(
                to_value(&Outer::Struct { e: value }),
                Ok(map(vec![(s("Struct"), map(vec![(s("e"), expected)]))]))
            );
        }
    }

    #[test]
    fn container_payloads_under_newtype_variants() {
        assert_eq!(
            to_value(&Outer::Seq(vec![1, 2])),
            Ok(map(vec![(s("Seq"), Value::Sequence(vec![int(1), int(2)]))]))
        );
        let mut tree = BTreeMap::new();
        tree.insert(1_u8, 2_u8);
        assert_eq!(
            to_value(&Outer::Map(tree)),
            Ok(map(vec![(s("Map"), map(vec![(int(1), int(2))]))]))
        );
    }

    #[test]
    fn options_nest_around_structs_and_enums() {
        assert_eq!(
            to_value(&Some(Point { y: 1, x: 2 })),
            Ok(map(vec![(s("y"), int(1)), (s("x"), int(2))]))
        );
        assert_eq!(to_value(&None::<Point>), Ok(Value::Null));
        assert_eq!(
            to_value(&Some(E::New(1))),
            Ok(map(vec![(s("New"), int(1))]))
        );
        assert_eq!(to_value(&Some(E::Unit)), Ok(s("Unit")));
        assert_eq!(to_value(&None::<E>), Ok(Value::Null));
        assert_eq!(to_value(&Some(Some(3_u8))), Ok(int(3)));
        assert_eq!(to_value(&Some(None::<u8>)), Ok(Value::Null));
        assert_eq!(
            to_value(&vec![Some(Point { y: 1, x: 2 }), None]),
            Ok(Value::Sequence(vec![
                map(vec![(s("y"), int(1)), (s("x"), int(2))]),
                Value::Null
            ]))
        );
    }

    #[test]
    fn tagged_wrong_struct_kinds_are_marker_errors() {
        struct NewtypeMarker;
        impl Serialize for NewtypeMarker {
            fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_newtype_struct(TAGGED_STRUCT, &1_u8)
            }
        }
        assert_eq!(
            to_value(&NewtypeMarker),
            Err(SerError::new(SerKind::Marker))
        );
    }

    /// The stack, in MiB, of the tests that go deep. A debug build needs
    /// several MiB for the deepest accepted paths: on Windows about 1.7 to
    /// 2.4 MiB for 256 plain levels and up to about 8.4 MiB for 1024 wrappers
    /// and for the largest path, above or close to the default 2 MiB of a test
    /// thread. 16 MiB is about twice the largest figure, a margin for other
    /// targets and toolchains; no stack size is guaranteed (R333).
    const DEEP_STACK_MIB: usize = 16;

    fn nested(levels: usize) -> Value {
        let mut value = Value::Null;
        for _ in 0..levels {
            value = Value::Sequence(vec![value]);
        }
        value
    }

    #[derive(Serialize)]
    #[serde(untagged)]
    enum Deep {
        Leaf,
        Node(Vec<Deep>),
    }

    fn deep(levels: usize) -> Deep {
        let mut value = Deep::Leaf;
        for _ in 0..levels {
            value = Deep::Node(vec![value]);
        }
        value
    }

    #[test]
    fn default_depth_boundary() {
        assert_eq!(to_value(&deep(64)), Ok(nested(64)));
        assert_eq!(
            to_value(&deep(65)),
            Err(SerError::new(SerKind::Limit(LimitKind::Depth)))
        );
    }

    #[test]
    fn depth_ceiling_holds_when_limits_are_raised() {
        let limits = Limits::new().with_max_depth(1_000_000);
        let (ok, over) = on_stack(DEEP_STACK_MIB, move || {
            let ok = to_value_with(&deep(256), &limits).is_ok();
            let over = to_value_with(&deep(257), &limits);
            (ok, over)
        });
        assert!(ok);
        assert_eq!(over, Err(SerError::new(SerKind::Limit(LimitKind::Depth))));
    }

    /// `links` tags around a null, built without recursion.
    fn tag_chain(links: usize) -> Value {
        tagged_around(links, Value::Null)
    }

    fn tagged_around(links: usize, mut value: Value) -> Value {
        for _ in 0..links {
            value = Value::Tagged(Box::new(Tagged::new(Tag::new("!t"), value)));
        }
        value
    }

    fn depth_error<T>() -> Result<T, SerError> {
        Err(SerError::new(SerKind::Limit(LimitKind::Depth)))
    }

    /// Runs `work` on a thread with a stack of `mib` MiB.
    fn on_stack<T: Send + 'static>(mib: usize, work: impl FnOnce() -> T + Send + 'static) -> T {
        std::thread::Builder::new()
            .stack_size(mib * 1024 * 1024)
            .spawn(work)
            .unwrap()
            .join()
            .unwrap()
    }

    #[test]
    fn very_deep_tag_chain_is_a_depth_error() {
        let (value, text) = on_stack(1, || {
            let chain = tag_chain(100_000);
            let value = to_value_with(&chain, &Limits::new());
            let text = crate::yaml::to_string(&chain);
            // Dropping the chain recurses once per link.
            std::mem::forget(chain);
            (value, text)
        });
        assert_eq!(value, depth_error());
        assert_eq!(text, depth_error());
    }

    /// One step of a long chain through one serializer route.
    #[derive(Clone, Copy)]
    enum Route {
        /// The marker field is itself a marker.
        MarkerField,
        /// The tag element of the pair is a marker.
        TagElement,
        /// `Some` and a newtype struct between the tags.
        WrappedTags,
        Some,
        Newtype,
    }

    struct Chain(Route, usize);

    impl Serialize for Chain {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let Self(route, links) = *self;
            let Some(rest) = links.checked_sub(1) else {
                return serializer.serialize_str("end");
            };
            let next = Self(route, rest);
            match route {
                Route::Some => serializer.serialize_some(&next),
                Route::Newtype => serializer.serialize_newtype_struct("N", &next),
                Route::MarkerField | Route::TagElement | Route::WrappedTags => {
                    let mut marker = serializer.serialize_struct(TAGGED_STRUCT, 1)?;
                    match route {
                        Route::MarkerField => marker.serialize_field(TAGGED_FIELD, &next)?,
                        Route::TagElement => {
                            marker.serialize_field(TAGGED_FIELD, &(&next, ()))?;
                        }
                        _ => marker
                            .serialize_field(TAGGED_FIELD, &Some(("!t", Newtyped(Some(&next)))))?,
                    }
                    marker.end()
                }
            }
        }
    }

    #[derive(Serialize)]
    struct Newtyped<'a>(Option<&'a Chain>);

    /// A million links: unbounded recursion overflows either stack size.
    fn long_chain(mib: usize, route: Route) -> Result<Value, SerError> {
        on_stack(mib, move || to_value(&Chain(route, 1_000_000)))
    }

    #[test]
    fn marker_as_the_marker_field_is_bounded() {
        assert_eq!(long_chain(1, Route::MarkerField), depth_error());
    }

    #[test]
    fn marker_as_the_tag_element_is_bounded() {
        assert_eq!(long_chain(1, Route::TagElement), depth_error());
    }

    #[test]
    fn wrappers_between_tags_do_not_hide_the_nesting() {
        assert_eq!(
            long_chain(DEEP_STACK_MIB, Route::WrappedTags),
            depth_error()
        );
    }

    #[test]
    fn some_chain_is_bounded() {
        assert_eq!(long_chain(DEEP_STACK_MIB, Route::Some), depth_error());
    }

    #[test]
    fn newtype_struct_chain_is_bounded() {
        assert_eq!(long_chain(DEEP_STACK_MIB, Route::Newtype), depth_error());
    }

    /// `levels` one-item sequences around `value`.
    fn listed_around(levels: usize, mut value: Value) -> Value {
        for _ in 0..levels {
            value = Value::Sequence(vec![value]);
        }
        value
    }

    /// Asserts that `value` converts to itself under `limits`.
    fn assert_kept(value: &Value, limits: &Limits) {
        assert_eq!(to_value_with(value, limits).as_ref(), Ok(value));
    }

    #[test]
    fn directly_nested_tags_count_as_levels() {
        // The outermost tag is free; 64 more fill the default depth.
        let limits = Limits::new();
        assert_kept(&tag_chain(65), &limits);
        assert_eq!(to_value_with(&tag_chain(66), &limits), depth_error());

        let limits = Limits::new().with_max_depth(0);
        assert_kept(&tag_chain(1), &limits);
        assert_eq!(to_value_with(&tag_chain(2), &limits), depth_error());
    }

    #[test]
    fn nested_tags_and_collections_share_the_depth() {
        let limits = Limits::new();
        // 32 sequences and 32 charged tags, in either order.
        assert_kept(&listed_around(32, tag_chain(33)), &limits);
        assert_eq!(
            to_value_with(&listed_around(32, tag_chain(34)), &limits),
            depth_error()
        );
        assert_eq!(
            to_value_with(&listed_around(33, tag_chain(33)), &limits),
            depth_error()
        );
        assert_kept(&tagged_around(33, listed_around(32, Value::Null)), &limits);
        assert_eq!(
            to_value_with(&tagged_around(33, listed_around(33, Value::Null)), &limits),
            depth_error()
        );
        assert_eq!(
            to_value_with(&tagged_around(34, listed_around(32, Value::Null)), &limits),
            depth_error()
        );
    }

    #[test]
    fn single_tags_add_no_level() {
        // A tag around every sequence, as deep as sequences alone may go.
        let mut value = tag_chain(1);
        for _ in 0..64 {
            value = tagged_around(1, Value::Sequence(vec![value]));
        }
        assert_kept(&value, &Limits::new());
        assert_eq!(
            to_value_with(&Value::Sequence(vec![value]), &Limits::new()),
            depth_error()
        );
        // Tagged keys, tagged values and tagged siblings do not accumulate.
        let siblings = map(vec![(tag_chain(1), tag_chain(1)), (s("k"), tag_chain(1))]);
        let siblings = tagged_around(1, siblings);
        assert_kept(&siblings, &Limits::new().with_max_depth(1));
        // A nested tag in a key counts from the level of its mapping.
        let keyed = map(vec![(tag_chain(2), Value::Null)]);
        assert_kept(&keyed, &Limits::new().with_max_depth(2));
        assert_eq!(
            to_value_with(&keyed, &Limits::new().with_max_depth(1)),
            depth_error()
        );
    }

    #[test]
    fn nested_tag_ceiling_holds_when_limits_are_raised() {
        on_stack(DEEP_STACK_MIB, || {
            let limits = Limits::new().with_max_depth(1_000_000);
            let (at, past) = (tag_chain(257), tag_chain(258));
            assert_kept(&at, &limits);
            assert_eq!(to_value_with(&past, &limits), depth_error());
            let deep = tag_chain(100_000);
            assert_eq!(to_value_with(&deep, &limits), depth_error());
            let options = crate::yaml::EmitOptions::new().with_limits(limits);
            assert_eq!(crate::yaml::to_string_with(&deep, &options), depth_error());
            std::mem::forget(deep);
        });
    }

    /// A caller-built shape of wrappers, tags and sequences.
    enum Shape {
        Leaf,
        /// `Some` when even, a newtype struct when odd.
        Wrapped(usize, Box<Shape>),
        Tag(Box<Shape>),
        List(Box<Shape>),
        /// A one-entry mapping.
        Map(Box<Shape>),
    }

    impl Serialize for Shape {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            match self {
                Self::Leaf => serializer.serialize_unit(),
                Self::Wrapped(0, inner) => inner.serialize(serializer),
                Self::Wrapped(count, inner) => {
                    let rest = Rest(count - 1, inner);
                    if count % 2 == 0 {
                        serializer.serialize_some(&rest)
                    } else {
                        serializer.serialize_newtype_struct("N", &rest)
                    }
                }
                Self::Tag(inner) => {
                    let mut marker = serializer.serialize_struct(TAGGED_STRUCT, 1)?;
                    marker.serialize_field(TAGGED_FIELD, &("!t", inner))?;
                    marker.end()
                }
                Self::List(inner) => serializer.collect_seq([inner]),
                Self::Map(inner) => serializer.collect_map([(0_u8, inner)]),
            }
        }
    }

    /// What is left of a `Shape::Wrapped` run.
    struct Rest<'a>(usize, &'a Shape);

    impl Serialize for Rest<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let Self(count, inner) = *self;
            let Some(rest) = count.checked_sub(1) else {
                return inner.serialize(serializer);
            };
            let next = Self(rest, inner);
            if count % 2 == 0 {
                serializer.serialize_some(&next)
            } else {
                serializer.serialize_newtype_struct("N", &next)
            }
        }
    }

    fn wrapped(count: usize, inner: Shape) -> Shape {
        Shape::Wrapped(count, Box::new(inner))
    }

    fn tag(inner: Shape) -> Shape {
        Shape::Tag(Box::new(inner))
    }

    fn list(inner: Shape) -> Shape {
        Shape::List(Box::new(inner))
    }

    #[test]
    fn wrapper_budget_boundary() {
        on_stack(DEEP_STACK_MIB, || {
            // The wrapper ceiling does not depend on `max_depth`.
            let limits = Limits::new().with_max_depth(0);
            assert_eq!(
                to_value_with(&wrapped(1024, Shape::Leaf), &limits),
                Ok(Value::Null)
            );
            assert_eq!(
                to_value_with(&wrapped(1025, Shape::Leaf), &limits),
                depth_error()
            );
        });
    }

    #[test]
    fn levels_and_tags_do_not_restart_the_wrapper_budget() {
        on_stack(DEEP_STACK_MIB, || {
            let around: [fn(Shape) -> Shape; 3] = [list, tag, |inner| tag(tag(inner))];
            for between in around {
                let shape = |after| wrapped(1000, between(wrapped(after, Shape::Leaf)));
                assert!(to_value(&shape(24)).is_ok());
                assert_eq!(to_value(&shape(25)), depth_error());
            }
        });
    }

    /// One wrapper in each variant payload, struct field, map key and map value.
    enum Routes<'a> {
        Newtype(&'a Shape),
        Tuple(&'a Shape),
        Struct(&'a Shape),
        Field(&'a Shape),
        Key(&'a Shape),
        Entry(&'a Shape),
    }

    impl<'a> Routes<'a> {
        fn all(inner: &'a Shape) -> [Self; 6] {
            [
                Self::Newtype(inner),
                Self::Tuple(inner),
                Self::Struct(inner),
                Self::Field(inner),
                Self::Key(inner),
                Self::Entry(inner),
            ]
        }
    }

    impl Serialize for Routes<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            match *self {
                Self::Newtype(inner) => {
                    serializer.serialize_newtype_variant("R", 0, "N", &Some(inner))
                }
                Self::Tuple(inner) => {
                    let mut out = serializer.serialize_tuple_variant("R", 1, "T", 1)?;
                    out.serialize_field(&Some(inner))?;
                    out.end()
                }
                Self::Struct(inner) => {
                    let mut out = serializer.serialize_struct_variant("R", 2, "S", 1)?;
                    out.serialize_field("f", &Some(inner))?;
                    out.end()
                }
                Self::Field(inner) => {
                    let mut out = serializer.serialize_struct("R", 1)?;
                    out.serialize_field("f", &Some(inner))?;
                    out.end()
                }
                Self::Key(inner) => {
                    let mut out = serializer.serialize_map(Some(1))?;
                    out.serialize_entry(&Some(inner), &0_u8)?;
                    out.end()
                }
                Self::Entry(inner) => {
                    let mut out = serializer.serialize_map(Some(1))?;
                    out.serialize_entry(&0_u8, &Some(inner))?;
                    out.end()
                }
            }
        }
    }

    #[test]
    fn every_container_route_carries_the_wrapper_budget() {
        on_stack(DEEP_STACK_MIB, || {
            for index in 0..6 {
                // 1000 outside, one in the route and the rest inside it.
                let check = |after| {
                    let inner = wrapped(after, Shape::Leaf);
                    let route = Routes::all(&inner).into_iter().nth(index).unwrap();
                    let mut outer = Outermost(1000, &route);
                    let result = to_value(&outer);
                    outer.0 = 0;
                    assert!(to_value(&outer).is_ok());
                    result
                };
                assert!(check(23).is_ok());
                assert_eq!(check(24), depth_error());
            }
        });
    }

    /// `.0` times `Some` around a route.
    struct Outermost<'a>(usize, &'a Routes<'a>);

    impl Serialize for Outermost<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let Self(count, inner) = *self;
            match count.checked_sub(1) {
                Some(rest) => serializer.serialize_some(&Self(rest, inner)),
                None => inner.serialize(serializer),
            }
        }
    }

    #[test]
    fn wrappers_of_siblings_do_not_add_up() {
        on_stack(DEEP_STACK_MIB, || {
            let siblings = [(); 3].map(|()| wrapped(1024, Shape::Leaf));
            assert_eq!(
                to_value(&siblings),
                Ok(Value::Sequence(vec![Value::Null; 3]))
            );
            let entries = PairsOfShapes(wrapped(1024, Shape::Leaf));
            assert!(to_value(&entries).is_ok());
        });
    }

    /// A tag whose two pair elements each use the whole wrapper budget.
    struct PairsOfShapes(Shape);

    impl Serialize for PairsOfShapes {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let mut map = serializer.serialize_map(Some(2))?;
            map.serialize_entry("a", &self.0)?;
            map.serialize_entry("b", &self.0)?;
            map.end()
        }
    }

    /// A recursive type with three wrappers on each level it adds.
    #[derive(Serialize)]
    struct Link(Option<Box<Links>>);

    #[derive(Serialize)]
    struct Links(Vec<Link>);

    fn linked(levels: usize) -> Link {
        let mut link = Link(None);
        for _ in 0..levels {
            link = Link(Some(Box::new(Links(vec![link]))));
        }
        link
    }

    #[test]
    fn three_wrappers_a_level_reach_the_depth_ceiling() {
        on_stack(DEEP_STACK_MIB, || {
            let limits = Limits::new().with_max_depth(256);
            assert!(to_value(&linked(64)).is_ok());
            assert!(to_value_with(&linked(256), &limits).is_ok());
        });
    }

    /// A derived newtype struct and `Some` on each link.
    #[derive(Serialize)]
    struct Boxed(Option<Box<Boxed>>);

    #[test]
    fn a_derived_type_uses_the_whole_wrapper_budget_on_one_mib() {
        let result = on_stack(1, || {
            // `links` newtype structs around `links - 1` times `Some`.
            let chain = |links| {
                let mut value = Boxed(None);
                for _ in 1..links {
                    value = Boxed(Some(Box::new(value)));
                }
                value
            };
            (to_value(&chain(512)), to_value(&chain(513)))
        });
        assert_eq!(result, (Ok(Value::Null), depth_error()));
    }

    /// The most that one path can hold: 1024 wrappers, and at each of 256
    /// levels a single tag around a mapping, which recurses in two further
    /// steps. A last tag ends the path. A debug build needs several MiB.
    #[test]
    fn the_largest_accepted_path_converts() {
        on_stack(DEEP_STACK_MIB, || {
            let mut shape = tag(wrapped(1024, Shape::Leaf));
            for _ in 0..256 {
                shape = tag(Shape::Map(Box::new(shape)));
            }
            let limits = Limits::new().with_max_depth(256);
            assert!(to_value_with(&shape, &limits).is_ok());
            let past = list(shape);
            assert_eq!(to_value_with(&past, &limits), depth_error());
        });
    }

    #[test]
    fn wrapped_tags_are_still_directly_nested() {
        let limits = Limits::new().with_max_depth(0);
        let nested = tag(wrapped(2, tag(Shape::Leaf)));
        assert_eq!(to_value_with(&nested, &limits), depth_error());
        assert_eq!(
            to_value_with(&nested, &Limits::new().with_max_depth(1)),
            Ok(tag_chain(2))
        );
    }

    #[test]
    fn variant_wrappers_count_as_levels() {
        let limits = Limits::new().with_max_depth(2);
        assert!(to_value_with(&E::Tuple(1, 2), &limits).is_ok());
        let limits = Limits::new().with_max_depth(1);
        assert_eq!(
            to_value_with(&E::Tuple(1, 2), &limits),
            Err(SerError::new(SerKind::Limit(LimitKind::Depth)))
        );
    }

    #[test]
    fn node_budget_boundary() {
        // A sequence of three integers is four values.
        let items = vec![1_u8, 2, 3];
        assert!(to_value_with(&items, &Limits::new().with_max_nodes(4)).is_ok());
        assert_eq!(
            to_value_with(&items, &Limits::new().with_max_nodes(3)),
            Err(SerError::new(SerKind::Limit(LimitKind::Nodes)))
        );
    }

    #[test]
    fn scalar_budget_boundary() {
        let limits = Limits::new().with_max_scalar_bytes(3);
        assert!(to_value_with("abc", &limits).is_ok());
        assert_eq!(
            to_value_with("abcd", &limits),
            Err(SerError::new(SerKind::Limit(LimitKind::ScalarBytes)))
        );
    }

    #[test]
    fn custom_errors_are_value_free() {
        struct Failing;
        impl Serialize for Failing {
            fn serialize<S: Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
                Err(<S::Error as ser::Error>::custom("SENTINEL-1"))
            }
        }
        let error = to_value(&Failing);
        assert_eq!(error, Err(SerError::new(SerKind::Custom)));
        assert!(!format!("{error:?}").contains("SENTINEL"));
    }

    #[test]
    fn serializer_is_human_readable() {
        let limits = Limits::new();
        let state = State::new(&limits);
        assert!(ValueSerializer::root(&state).is_human_readable());
    }
}
