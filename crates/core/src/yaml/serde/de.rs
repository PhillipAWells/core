//! `NodeDe`: the `serde::Deserializer` over a [`Source`] node.
//!
//! Scalars follow the hint table of `docs/spec-serde.md` (R305 to R308):
//! strict typing by the core schema, with two documented exceptions (a plain
//! scalar requested as a string yields its source text, and a text-origin
//! decimal integer is accepted for a float). Containers dispatch to
//! [`access`](super::access) and [`de_enum`](super::de_enum) one level deeper,
//! never beyond [`MAX_RECURSION`]. `Option` and newtype struct targets read the
//! same node again, so they are counted against [`MAX_WRAPPERS`]. A tagged node
//! is presented to `deserialize_any` as the marker map (R314, R316) and is a
//! type error for every other plain request.

use ::serde::Deserializer;
use ::serde::de::value::{SeqAccessDeserializer, StrDeserializer, StringDeserializer};
use ::serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};

use super::access;
use super::de_enum;
use super::error::{Category, DataKind, DeError};
use super::marker::{TAGGED_FIELD, TAGGED_STRUCT};
use super::source::{MAX_RECURSION, MAX_WRAPPERS, SNode, Source, Typed};
use crate::yaml::error::LimitKind;

/// A deserializer over one node of a [`Source`].
#[derive(Clone, Copy)]
pub(crate) struct NodeDe<'a> {
    pub(crate) src: &'a Source<'a>,
    pub(crate) id: usize,
    pub(crate) depth: usize,
    /// `Some` and newtype struct wrappers on the path from the root.
    pub(crate) wrappers: usize,
}

impl std::fmt::Debug for NodeDe<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeDe")
            .field("id", &self.id)
            .field("depth", &self.depth)
            .field("wrappers", &self.wrappers)
            .finish_non_exhaustive()
    }
}

/// The category a node reports in a type error.
const fn category(node: &SNode) -> Category {
    match node {
        SNode::Scalar { typed, .. } => match typed {
            Typed::Str => Category::String,
            Typed::Null => Category::Null,
            Typed::Bool(_) => Category::Boolean,
            Typed::Int(_) | Typed::UInt(_) => Category::Integer,
            Typed::Float(_) => Category::Float,
        },
        SNode::Seq(_) => Category::Sequence,
        SNode::Map(_) => Category::Mapping,
        SNode::Tagged { .. } => Category::Tagged,
    }
}

/// A type mismatch between the requested and the found category.
const fn mismatch(expected: Category, found: &SNode) -> DeError {
    DeError::data(DataKind::TypeMismatch {
        expected: Some(expected),
        found: category(found),
    })
}

/// Whether `text` is an optional sign followed by decimal digits only.
fn is_decimal_integer(text: &str) -> bool {
    let digits = text
        .strip_prefix('+')
        .or_else(|| text.strip_prefix('-'))
        .unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

impl<'a> NodeDe<'a> {
    /// A deserializer over the root of `src`.
    pub(crate) const fn new(src: &'a Source<'a>) -> Self {
        Self {
            src,
            id: src.root(),
            depth: 0,
            wrappers: 0,
        }
    }

    /// The node this deserializer reads.
    fn node(self) -> Result<&'a SNode<'a>, DeError> {
        self.src
            .node(self.id)
            .ok_or(DeError::data(DataKind::Unsupported {
                what: "dangling node",
            }))
    }

    /// This deserializer one container level deeper, or `Limit(Depth)`.
    fn descend(self) -> Result<Self, DeError> {
        let depth = self.depth.saturating_add(1);
        if depth > MAX_RECURSION {
            return Err(DeError::data(DataKind::Limit(LimitKind::Depth)));
        }
        Ok(Self { depth, ..self })
    }

    /// This deserializer behind one more `Some` or newtype struct, or
    /// `Limit(Depth)`. Nothing lowers the count below this point, so a target
    /// type that wraps itself cannot recurse without bound.
    fn wrapped(self) -> Result<Self, DeError> {
        if self.wrappers >= MAX_WRAPPERS {
            return Err(DeError::data(DataKind::Limit(LimitKind::Depth)));
        }
        let wrappers = self.wrappers.saturating_add(1);
        Ok(Self { wrappers, ..self })
    }

    /// A deserializer over node `id` at this level.
    pub(crate) const fn at(self, id: usize) -> Self {
        Self { id, ..self }
    }

    /// The source text of a scalar for a string request (R306).
    fn text(self) -> Result<&'a str, DeError> {
        match self.node()? {
            SNode::Scalar {
                text: Some(text), ..
            } => Ok(text.as_ref()),
            other => Err(mismatch(Category::String, other)),
        }
    }

    /// Delivers a signed or unsigned integer; the visitor range-checks.
    fn integer<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.node()? {
            SNode::Scalar {
                typed: Typed::Int(i),
                ..
            } => visitor.visit_i64(*i),
            SNode::Scalar {
                typed: Typed::UInt(u),
                ..
            } => visitor.visit_u64(*u),
            other => Err(mismatch(Category::Integer, other)),
        }
    }

    /// Delivers a float, or a text-origin decimal integer read as one (D3b).
    ///
    /// With `narrow` (an `f32` target) a finite value that rounds to an
    /// infinity in `f32` is `InvalidValue` instead of becoming one; a value
    /// that rounds to `f32::MAX` is kept, and infinities and `NaN` pass.
    fn float<'de, V: Visitor<'de>>(self, visitor: V, narrow: bool) -> Result<V::Value, DeError> {
        let (value, found) = match self.node()? {
            SNode::Scalar {
                typed: Typed::Float(f),
                ..
            } => (*f, Category::Float),
            SNode::Scalar {
                text: Some(text),
                typed: Typed::Int(_) | Typed::UInt(_),
            } if is_decimal_integer(text) => match text.parse::<f64>() {
                Ok(f) => (f, Category::Integer),
                Err(_) => {
                    return Err(DeError::data(DataKind::InvalidValue {
                        found: Category::Integer,
                    }));
                }
            },
            other => return Err(mismatch(Category::Float, other)),
        };
        // Narrowing rounds to nearest: only a value that rounds to an infinity
        // overflows; `3.4028235e38` rounds to `f32::MAX` and is kept.
        if narrow && value.is_finite() && (value as f32).is_infinite() {
            return Err(DeError::data(DataKind::InvalidValue { found }));
        }
        visitor.visit_f64(value)
    }

    /// Delivers a sequence.
    fn seq<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.node()? {
            SNode::Seq(items) => access::visit_seq(self.descend()?, items, visitor),
            other => Err(mismatch(Category::Sequence, other)),
        }
    }

    /// Delivers a mapping.
    fn map<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.node()? {
            SNode::Map(entries) => access::visit_map(self.descend()?, entries, visitor),
            other => Err(mismatch(Category::Mapping, other)),
        }
    }

    /// Presents a tagged node as the marker map.
    fn marker<'de, V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.node()? {
            SNode::Tagged { tag, inner } => visitor.visit_map(MarkerMap {
                de: self.at(*inner),
                tag,
                done: false,
            }),
            other => Err(mismatch(Category::Tagged, other)),
        }
    }
}

/// The marker map `{"$pawells-yaml::tagged": (tag, value)}` of a tagged node.
struct MarkerMap<'a> {
    de: NodeDe<'a>,
    tag: &'a str,
    done: bool,
}

impl<'de> MapAccess<'de> for MarkerMap<'_> {
    type Error = DeError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, DeError> {
        if self.done {
            return Ok(None);
        }
        self.done = true;
        seed.deserialize(StrDeserializer::<DeError>::new(TAGGED_FIELD))
            .map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, DeError> {
        seed.deserialize(SeqAccessDeserializer::new(MarkerPair {
            de: self.de,
            tag: self.tag,
            step: 0,
        }))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(usize::from(!self.done))
    }
}

/// The pair `(tag, value)` inside the marker map.
struct MarkerPair<'a> {
    de: NodeDe<'a>,
    tag: &'a str,
    step: u8,
}

impl<'de> SeqAccess<'de> for MarkerPair<'_> {
    type Error = DeError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, DeError> {
        let step = self.step;
        self.step = self.step.saturating_add(1);
        match step {
            0 => seed
                .deserialize(StringDeserializer::<DeError>::new(self.tag.to_owned()))
                .map(Some),
            1 => seed.deserialize(self.de).map(Some),
            _ => Ok(None),
        }
    }

    fn size_hint(&self) -> Option<usize> {
        Some(usize::from(2_u8.saturating_sub(self.step)))
    }
}

impl<'de> Deserializer<'de> for NodeDe<'_> {
    type Error = DeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.node()? {
            SNode::Scalar { text, typed } => match typed {
                Typed::Null => visitor.visit_unit(),
                Typed::Bool(b) => visitor.visit_bool(*b),
                Typed::Int(i) => visitor.visit_i64(*i),
                Typed::UInt(u) => visitor.visit_u64(*u),
                Typed::Float(f) => visitor.visit_f64(*f),
                Typed::Str => match text {
                    Some(text) => visitor.visit_str(text),
                    None => Err(mismatch(Category::String, self.node()?)),
                },
            },
            SNode::Seq(_) => self.seq(visitor),
            SNode::Map(_) => self.map(visitor),
            SNode::Tagged { .. } => self.marker(visitor),
        }
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.node()? {
            SNode::Scalar {
                typed: Typed::Bool(b),
                ..
            } => visitor.visit_bool(*b),
            other => Err(mismatch(Category::Boolean, other)),
        }
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.integer(visitor)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.integer(visitor)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.integer(visitor)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.integer(visitor)
    }

    fn deserialize_i128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let _ = visitor;
        Err(DeError::data(DataKind::Unsupported { what: "i128" }))
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.integer(visitor)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.integer(visitor)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.integer(visitor)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.integer(visitor)
    }

    fn deserialize_u128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        let _ = visitor;
        Err(DeError::data(DataKind::Unsupported { what: "u128" }))
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.float(visitor, true)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.float(visitor, false)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        // The char visitor checks for exactly one scalar value.
        visitor.visit_str(self.text()?)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_str(self.text()?)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_str(self.text()?)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.seq(visitor)
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.seq(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.node()? {
            SNode::Scalar {
                typed: Typed::Null, ..
            } => visitor.visit_none(),
            _ => visitor.visit_some(self.wrapped()?),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        match self.node()? {
            SNode::Scalar {
                typed: Typed::Null, ..
            } => visitor.visit_unit(),
            other => Err(mismatch(Category::Null, other)),
        }
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let _ = name;
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let _ = name;
        visitor.visit_newtype_struct(self.wrapped()?)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.seq(visitor)
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let _ = len;
        self.seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let _ = (name, len);
        self.seq(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        self.map(visitor)
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let _ = fields;
        if name == TAGGED_STRUCT && matches!(self.node()?, SNode::Tagged { .. }) {
            return self.marker(visitor);
        }
        self.map(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        // A scalar unit variant opens no container.
        let de = match self.node()? {
            SNode::Scalar { .. } => self,
            _ => self.descend()?,
        };
        de_enum::visit_enum(de, name, variants, visitor)
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_str(self.text()?)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, DeError> {
        visitor.visit_unit()
    }

    fn is_human_readable(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde::Deserialize;
    use ::serde::de::IgnoredAny;

    fn scalar(text: Option<&str>, typed: Typed) -> Source<'static> {
        let mut src = Source::new();
        let id = src.push(SNode::Scalar {
            text: text.map(|text| text.to_owned().into()),
            typed,
        });
        src.set_root(id);
        src
    }

    /// A text-origin plain scalar typed like the composer would.
    fn plain(text: &str) -> Source<'static> {
        let typed = match text {
            "~" | "null" | "Null" | "NULL" | "" => Typed::Null,
            "true" => Typed::Bool(true),
            "false" => Typed::Bool(false),
            ".inf" => Typed::Float(f64::INFINITY),
            ".nan" => Typed::Float(f64::NAN),
            "0x1F" => Typed::Int(31),
            t => {
                if let Ok(i) = t.parse::<i64>() {
                    Typed::Int(i)
                } else if let Ok(f) = t.parse::<f64>() {
                    Typed::Float(f)
                } else {
                    Typed::Str
                }
            }
        };
        scalar(Some(text), typed)
    }

    fn quoted(text: &str) -> Source<'static> {
        scalar(Some(text), Typed::Str)
    }

    fn read<'de, T: Deserialize<'de>>(src: &Source) -> Result<T, DeError> {
        T::deserialize(NodeDe::new(src))
    }

    fn kind<T: std::fmt::Debug>(r: Result<T, DeError>) -> DataKind {
        r.unwrap_err().kind().unwrap()
    }

    #[test]
    fn bool_is_strict() {
        assert!(read::<bool>(&plain("true")).unwrap());
        assert!(matches!(
            kind(read::<bool>(&quoted("true"))),
            DataKind::TypeMismatch {
                found: Category::String,
                ..
            }
        ));
        assert!(matches!(
            kind(read::<bool>(&plain("1"))),
            DataKind::TypeMismatch { .. }
        ));
    }

    #[test]
    fn integer_widths_and_ranges() {
        assert_eq!(read::<u8>(&plain("200")).unwrap(), 200);
        assert_eq!(read::<i8>(&plain("-128")).unwrap(), -128);
        assert_eq!(read::<i16>(&plain("-300")).unwrap(), -300);
        assert_eq!(read::<u16>(&plain("65535")).unwrap(), 65535);
        assert_eq!(read::<i32>(&plain("70000")).unwrap(), 70000);
        assert_eq!(read::<u32>(&plain("70000")).unwrap(), 70000);
        assert_eq!(read::<i64>(&plain("-5")).unwrap(), -5);
        assert_eq!(read::<u64>(&plain("5")).unwrap(), 5);
        assert!(matches!(
            kind(read::<u8>(&plain("300"))),
            DataKind::InvalidValue { .. }
        ));
        assert!(matches!(
            kind(read::<u8>(&plain("-1"))),
            DataKind::InvalidValue { .. }
        ));
        assert!(matches!(
            kind(read::<i8>(&plain("128"))),
            DataKind::InvalidValue { .. }
        ));
        assert!(matches!(
            kind(read::<i32>(&plain("1.5"))),
            DataKind::TypeMismatch { .. }
        ));
        assert!(matches!(
            kind(read::<i32>(&quoted("5"))),
            DataKind::TypeMismatch { .. }
        ));
    }

    #[test]
    fn unsigned_above_i64_max() {
        let src = scalar(Some("18446744073709551615"), Typed::UInt(u64::MAX));
        assert_eq!(read::<u64>(&src).unwrap(), u64::MAX);
        assert!(matches!(
            kind(read::<i64>(&src)),
            DataKind::InvalidValue { .. }
        ));
    }

    #[test]
    fn wide_integers_are_unsupported() {
        assert!(matches!(
            kind(read::<i128>(&plain("1"))),
            DataKind::Unsupported { .. }
        ));
        assert!(matches!(
            kind(read::<u128>(&plain("1"))),
            DataKind::Unsupported { .. }
        ));
    }

    #[test]
    fn float_rules() {
        assert_eq!(read::<f64>(&plain("1.5")).unwrap(), 1.5);
        assert_eq!(read::<f64>(&plain("5")).unwrap(), 5.0);
        assert_eq!(read::<f64>(&plain("-3")).unwrap(), -3.0);
        assert_eq!(read::<f32>(&plain("+7")).unwrap(), 7.0);
        assert_eq!(read::<f64>(&plain(".inf")).unwrap(), f64::INFINITY);
        assert!(read::<f64>(&plain(".nan")).unwrap().is_nan());
        // Non-decimal integer text does not coerce.
        assert!(matches!(
            kind(read::<f64>(&plain("0x1F"))),
            DataKind::TypeMismatch { .. }
        ));
        // Quoted does not coerce.
        assert!(matches!(
            kind(read::<f64>(&quoted("5"))),
            DataKind::TypeMismatch { .. }
        ));
        // Value-origin integer does not coerce.
        let value_int = scalar(None, Typed::Int(5));
        assert!(matches!(
            kind(read::<f64>(&value_int)),
            DataKind::TypeMismatch { .. }
        ));
        let value_float = scalar(None, Typed::Float(2.5));
        assert_eq!(read::<f64>(&value_float).unwrap(), 2.5);
    }

    #[test]
    fn decimal_integer_text_check() {
        for ok in ["5", "-3", "+7", "007"] {
            assert!(is_decimal_integer(ok), "{ok}");
        }
        for bad in ["", "+", "-", "0x1F", "0o17", "1_0", "5e3", "1.0"] {
            assert!(!is_decimal_integer(bad), "{bad}");
        }
    }

    #[test]
    fn plain_scalars_read_as_strings_by_source_text() {
        for text in ["1.10", "~", "null", "", "true", "0x1F", "word"] {
            assert_eq!(read::<String>(&plain(text)).unwrap(), text);
        }
        assert_eq!(read::<String>(&quoted("true")).unwrap(), "true");
    }

    #[test]
    fn value_origin_non_strings_are_not_strings() {
        for typed in [
            Typed::Int(1),
            Typed::Bool(true),
            Typed::Null,
            Typed::Float(1.0),
        ] {
            let src = scalar(None, typed);
            assert!(matches!(
                kind(read::<String>(&src)),
                DataKind::TypeMismatch { .. }
            ));
        }
        assert_eq!(read::<String>(&scalar(Some("a"), Typed::Str)).unwrap(), "a");
    }

    #[test]
    fn option_and_unit() {
        for text in ["~", "null", "Null", "NULL", ""] {
            let src = plain(text);
            assert_eq!(read::<Option<String>>(&src).unwrap(), None, "{text}");
            read::<()>(&src).unwrap();
        }
        assert_eq!(
            read::<Option<String>>(&quoted("~")).unwrap(),
            Some("~".to_owned())
        );
        assert_eq!(read::<Option<u8>>(&plain("7")).unwrap(), Some(7));
        assert!(matches!(
            kind(read::<()>(&plain("0"))),
            DataKind::TypeMismatch { .. }
        ));
    }

    #[test]
    fn char_requires_one_scalar_value() {
        assert_eq!(read::<char>(&plain("x")).unwrap(), 'x');
        assert_eq!(read::<char>(&quoted("é")).unwrap(), 'é');
        assert!(matches!(
            kind(read::<char>(&plain("xy"))),
            DataKind::InvalidValue { .. }
        ));
        assert!(read::<char>(&scalar(None, Typed::Int(1))).is_err());
    }

    #[test]
    fn bytes_need_a_sequence() {
        use ::serde::de::Deserializer as _;
        struct BytesVisitor;
        impl Visitor<'_> for BytesVisitor {
            type Value = ();
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("bytes")
            }
        }
        let src = plain("abc");
        let err = NodeDe::new(&src)
            .deserialize_bytes(BytesVisitor)
            .unwrap_err();
        assert!(matches!(
            err.kind(),
            Some(DataKind::TypeMismatch {
                expected: Some(Category::Sequence),
                ..
            })
        ));
    }

    #[test]
    fn containers_dispatch_to_the_accessors() {
        // A scalar asked for a sequence or mapping is a type error.
        assert!(matches!(
            kind(read::<Vec<u8>>(&plain("1"))),
            DataKind::TypeMismatch {
                expected: Some(Category::Sequence),
                ..
            }
        ));
        assert!(matches!(
            kind(read::<std::collections::BTreeMap<String, u8>>(&plain("1"))),
            DataKind::TypeMismatch {
                expected: Some(Category::Mapping),
                ..
            }
        ));
    }

    /// Reads through `.0` wrappers, a `Some` when even and a newtype struct
    /// when odd, and then whatever `.1` names.
    #[derive(Clone, Copy)]
    struct Wraps(usize, Then);

    #[derive(Clone, Copy)]
    enum Then {
        /// Ends the path.
        End,
        /// A one-item sequence holding as many further wrappers.
        Seq(usize),
        /// A one-entry mapping read as an enum, with as many further wrappers
        /// in its newtype payload.
        Variant(usize),
    }

    impl<'de> DeserializeSeed<'de> for Wraps {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
            let Self(count, then) = self;
            if count > 0 {
                return if count % 2 == 0 {
                    d.deserialize_option(self)
                } else {
                    d.deserialize_newtype_struct("N", self)
                };
            }
            match then {
                Then::End => IgnoredAny::deserialize(d).map(drop),
                Then::Seq(_) => d.deserialize_seq(self),
                Then::Variant(_) => d.deserialize_enum("E", &["V"], self),
            }
        }
    }

    impl<'de> Visitor<'de> for Wraps {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("wrappers")
        }
        fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
            Wraps(self.0 - 1, self.1).deserialize(d)
        }
        fn visit_newtype_struct<D: Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
            Wraps(self.0 - 1, self.1).deserialize(d)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            let Then::Seq(after) = self.1 else {
                return Ok(());
            };
            while seq.next_element_seed(Wraps(after, Then::End))?.is_some() {}
            Ok(())
        }
        fn visit_enum<A: ::serde::de::EnumAccess<'de>>(self, data: A) -> Result<(), A::Error> {
            use ::serde::de::VariantAccess as _;
            let Then::Variant(after) = self.1 else {
                return Ok(());
            };
            let (_, payload) = data.variant::<IgnoredAny>()?;
            payload.newtype_variant_seed(Wraps(after, Then::End))
        }
    }

    /// Runs `work` on a 16 MiB thread: 1024 wrappers in a debug build need up to
    /// about 8.4 MiB on Windows (R333), and the margin doubles that for other
    /// targets and toolchains. No stack size is guaranteed.
    fn on_deep_stack(work: impl FnOnce() + Send + 'static) {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(work)
            .unwrap()
            .join()
            .unwrap();
    }

    fn is_depth(result: Result<(), DeError>) -> bool {
        result.is_err_and(|e| e.kind() == Some(DataKind::Limit(LimitKind::Depth)))
    }

    #[test]
    fn wrapper_budget_boundary() {
        on_deep_stack(|| {
            let src = plain("x");
            let read = |count| Wraps(count, Then::End).deserialize(NodeDe::new(&src));
            assert!(read(MAX_WRAPPERS).is_ok());
            assert!(is_depth(read(MAX_WRAPPERS + 1)));
        });
    }

    #[test]
    fn containers_and_variants_do_not_restart_the_wrapper_budget() {
        on_deep_stack(|| {
            let mut seq = plain("x");
            let item = seq.root();
            let root = seq.push(SNode::Seq(vec![item, item]));
            seq.set_root(root);
            // Each of the two items may use what the path has left.
            let read = |after| Wraps(1000, Then::Seq(after)).deserialize(NodeDe::new(&seq));
            assert!(read(24).is_ok());
            assert!(is_depth(read(25)));

            let mut map = plain("V");
            let key = map.root();
            let root = map.push(SNode::Map(vec![(key, key)]));
            map.set_root(root);
            let read = |after| Wraps(1000, Then::Variant(after)).deserialize(NodeDe::new(&map));
            assert!(read(24).is_ok());
            assert!(is_depth(read(25)));
        });
    }

    #[test]
    fn depth_ceiling() {
        let mut src = Source::new();
        let id = src.push(SNode::Seq(Vec::new()));
        src.set_root(id);
        let at = |depth| NodeDe {
            src: &src,
            id,
            depth,
            wrappers: 0,
        };
        assert!(at(MAX_RECURSION - 1).descend().is_ok());
        assert_eq!(
            at(MAX_RECURSION).descend().unwrap_err().kind(),
            Some(DataKind::Limit(LimitKind::Depth))
        );
        let err = Vec::<u8>::deserialize(at(MAX_RECURSION)).unwrap_err();
        assert_eq!(err.kind(), Some(DataKind::Limit(LimitKind::Depth)));
    }

    fn tagged_source() -> Source<'static> {
        let mut src = Source::new();
        let inner = src.push(SNode::Scalar {
            text: Some("x".into()),
            typed: Typed::Str,
        });
        let root = src.push(SNode::Tagged {
            tag: "!ref".into(),
            inner,
        });
        src.set_root(root);
        src
    }

    #[test]
    fn tagged_is_a_type_error_for_plain_requests() {
        let src = tagged_source();
        assert!(matches!(
            kind(read::<String>(&src)),
            DataKind::TypeMismatch {
                found: Category::Tagged,
                ..
            }
        ));
        assert!(matches!(
            kind(read::<u8>(&src)),
            DataKind::TypeMismatch {
                found: Category::Tagged,
                ..
            }
        ));
        assert!(read::<bool>(&src).is_err());
        assert!(read::<Vec<u8>>(&src).is_err());
        assert!(read::<std::collections::BTreeMap<String, String>>(&src).is_err());
    }

    #[test]
    fn tagged_is_a_marker_map_for_any_and_the_marker_struct() {
        use ::serde::de::Deserializer as _;
        struct Probe;
        impl<'de> Visitor<'de> for Probe {
            type Value = (String, String, String);
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("marker")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let key: String = map.next_key()?.unwrap();
                let (tag, value): (String, String) = map.next_value()?;
                assert!(map.next_key::<String>()?.is_none());
                Ok((key, tag, value))
            }
        }
        let src = tagged_source();
        let expect = (TAGGED_FIELD.to_owned(), "!ref".to_owned(), "x".to_owned());
        assert_eq!(NodeDe::new(&src).deserialize_any(Probe).unwrap(), expect);
        assert_eq!(
            NodeDe::new(&src)
                .deserialize_struct(TAGGED_STRUCT, &[TAGGED_FIELD], Probe)
                .unwrap(),
            expect
        );
        // Another struct name is a type error.
        assert!(
            NodeDe::new(&src)
                .deserialize_struct("Other", &[], Probe)
                .is_err()
        );
    }

    #[test]
    fn ignored_any_newtype_and_human_readable() {
        read::<IgnoredAny>(&tagged_source()).unwrap();
        read::<IgnoredAny>(&plain("x")).unwrap();
        #[derive(Deserialize, Debug, PartialEq)]
        struct N(u8);
        assert_eq!(read::<N>(&plain("4")).unwrap(), N(4));
        assert!(NodeDe::new(&plain("x")).is_human_readable());
    }

    #[test]
    fn deserialize_any_types_plain_scalars() {
        #[derive(Debug, PartialEq)]
        enum Any {
            Unit,
            Bool(bool),
            Int(i64),
            Float(f64),
            Str(String),
        }
        impl<'de> Deserialize<'de> for Any {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct V;
                impl Visitor<'_> for V {
                    type Value = Any;
                    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                        f.write_str("any")
                    }
                    fn visit_unit<E>(self) -> Result<Any, E> {
                        Ok(Any::Unit)
                    }
                    fn visit_bool<E>(self, v: bool) -> Result<Any, E> {
                        Ok(Any::Bool(v))
                    }
                    fn visit_i64<E>(self, v: i64) -> Result<Any, E> {
                        Ok(Any::Int(v))
                    }
                    fn visit_f64<E>(self, v: f64) -> Result<Any, E> {
                        Ok(Any::Float(v))
                    }
                    fn visit_str<E>(self, v: &str) -> Result<Any, E> {
                        Ok(Any::Str(v.to_owned()))
                    }
                }
                d.deserialize_any(V)
            }
        }
        assert_eq!(read::<Any>(&plain("~")).unwrap(), Any::Unit);
        assert_eq!(read::<Any>(&plain("true")).unwrap(), Any::Bool(true));
        assert_eq!(read::<Any>(&plain("3")).unwrap(), Any::Int(3));
        assert_eq!(read::<Any>(&plain("1.10")).unwrap(), Any::Float(1.1));
        assert_eq!(
            read::<Any>(&quoted("1.10")).unwrap(),
            Any::Str("1.10".into())
        );
        // A value-origin string without text cannot occur, but must not panic.
        assert!(read::<Any>(&scalar(None, Typed::Str)).is_err());
    }

    #[test]
    fn dangling_root_is_an_error_not_a_panic() {
        let src = Source::new();
        assert!(u8::deserialize(NodeDe::new(&src)).is_err());
        assert!(String::deserialize(NodeDe::new(&src)).is_err());
    }
}
