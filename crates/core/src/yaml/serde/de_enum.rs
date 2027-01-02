//! Enum access for tagged, scalar and one-entry mapping forms (R313).
//!
//! Four node forms name a variant:
//!
//! - a scalar: a unit variant, the decoded text names the variant;
//! - a one-entry mapping `Variant: payload`: the scalar key names the variant;
//! - a tagged node `!Name payload` whose tag is a local `!Name` (from text a
//!   scalar payload is always a string, so it expresses no unit variant);
//! - anything else is a data error.
//!
//! The `NodeDe` handed to [`visit_enum`] is the enum node with its container
//! level already counted. A tuple or struct payload is one more container
//! level, so it is read at `depth + 1` after the recursion ceiling check. A
//! unit or newtype payload is read at the same `depth`; the payload's own
//! deserializer counts its level. Every payload deserializer is derived from the
//! enum's, so the wrapper count of `NodeDe` never restarts.

use ::serde::de::value::StrDeserializer;
use ::serde::de::{
    DeserializeSeed, EnumAccess, Error as _, IntoDeserializer, Unexpected, VariantAccess, Visitor,
};

use super::de::NodeDe;
use super::error::{Category, DataKind, DeError};
use super::source::{MAX_RECURSION, SNode, Typed};
use crate::yaml::error::LimitKind;
use crate::yaml::value::Segment;

/// Feeds an enum node to `visitor`.
///
/// # Errors
///
/// A data error when the node is not an enum form or the variant is unknown.
/// A mapping with other than one entry is `InvalidLength`; a tag that is not a
/// local `!Name` is a type mismatch.
pub(crate) fn visit_enum<'de, V: Visitor<'de>>(
    de: NodeDe<'_>,
    name: &'static str,
    variants: &'static [&'static str],
    visitor: V,
) -> Result<V::Value, DeError> {
    let _ = (name, variants);
    let access = EnumDe::new(de)?;
    visitor.visit_enum(access)
}

/// The parts of an enum node: the variant name, its payload and the path step.
struct EnumDe<'a> {
    de: NodeDe<'a>,
    variant: &'a str,
    payload: Option<usize>,
    step: Option<Segment>,
}

impl<'a> EnumDe<'a> {
    fn new(de: NodeDe<'a>) -> Result<Self, DeError> {
        let node = de.src.node(de.id).ok_or_else(DeError::not_implemented)?;
        match node {
            SNode::Scalar {
                text: Some(text), ..
            } => Ok(Self {
                de,
                variant: text,
                payload: None,
                step: None,
            }),
            SNode::Scalar { text: None, typed } => Err(mismatch(typed_category(typed))),
            SNode::Map(entries) => {
                let (key, value) = one_entry(entries)?;
                let text = match de.src.node(key) {
                    Some(SNode::Scalar {
                        text: Some(text), ..
                    }) => text.as_ref(),
                    Some(other) => return Err(mismatch(category_of(other))),
                    None => return Err(DeError::not_implemented()),
                };
                Ok(Self {
                    de,
                    variant: text,
                    payload: Some(value),
                    step: Some(Segment::Key(text.to_owned())),
                })
            }
            SNode::Tagged { tag, inner } => {
                let name = tag_variant(tag).ok_or_else(|| mismatch(Category::Tagged))?;
                Ok(Self {
                    de,
                    variant: name,
                    payload: Some(*inner),
                    step: None,
                })
            }
            SNode::Seq(_) => Err(mismatch(Category::Sequence)),
        }
    }
}

/// Adds the mapping key step to an error, when the form has one.
fn at(step: Option<&Segment>, mut error: DeError) -> DeError {
    if let Some(step) = step {
        error.push_front(step.clone());
    }
    error
}

impl<'a, 'de> EnumAccess<'de> for EnumDe<'a> {
    type Error = DeError;
    type Variant = VariantDe<'a>;

    fn variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> Result<(T::Value, Self::Variant), DeError> {
        let identifier: StrDeserializer<'_, DeError> = self.variant.into_deserializer();
        let value = match seed.deserialize(identifier) {
            Ok(value) => value,
            Err(error) => return Err(at(self.step.as_ref(), error)),
        };
        Ok((
            value,
            VariantDe {
                de: self.de,
                payload: self.payload,
                step: self.step,
            },
        ))
    }
}

/// The payload side of an enum node.
struct VariantDe<'a> {
    de: NodeDe<'a>,
    payload: Option<usize>,
    step: Option<Segment>,
}

impl<'a> VariantDe<'a> {
    /// The payload node, or serde's error for a unit variant used as `what`.
    fn payload(&self, what: &'static str) -> Result<usize, DeError> {
        self.payload
            .ok_or_else(|| DeError::invalid_type(Unexpected::UnitVariant, &what))
    }

    /// A deserializer for a container payload one level below the enum node.
    fn container(&self, id: usize) -> Result<NodeDe<'a>, DeError> {
        let depth = self.de.depth + 1;
        if depth > MAX_RECURSION {
            return Err(DeError::data(DataKind::Limit(LimitKind::Depth)));
        }
        Ok(NodeDe {
            id,
            depth,
            ..self.de
        })
    }
}

impl<'de> VariantAccess<'de> for VariantDe<'_> {
    type Error = DeError;

    fn unit_variant(self) -> Result<(), DeError> {
        let Some(id) = self.payload else {
            return Ok(());
        };
        match self.de.src.node(id) {
            Some(SNode::Scalar {
                typed: Typed::Null, ..
            }) => Ok(()),
            Some(other) => Err(at(
                self.step.as_ref(),
                DeError::data(DataKind::TypeMismatch {
                    expected: Some(Category::Null),
                    found: category_of(other),
                }),
            )),
            None => Err(at(self.step.as_ref(), DeError::not_implemented())),
        }
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, DeError> {
        let id = self.payload("newtype variant")?;
        seed.deserialize(self.de.at(id))
            .map_err(|error| at(self.step.as_ref(), error))
    }

    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, DeError> {
        let _ = len;
        let id = self.payload("tuple variant")?;
        let result = match self.de.src.node(id) {
            Some(SNode::Seq(items)) => self
                .container(id)
                .and_then(|de| super::access::visit_seq(de, items, visitor)),
            Some(other) => Err(mismatch_expecting(Category::Sequence, other)),
            None => Err(DeError::not_implemented()),
        };
        result.map_err(|error| at(self.step.as_ref(), error))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, DeError> {
        let _ = fields;
        let id = self.payload("struct variant")?;
        let result = match self.de.src.node(id) {
            Some(SNode::Map(entries)) => self
                .container(id)
                .and_then(|de| super::access::visit_map(de, entries, visitor)),
            Some(other) => Err(mismatch_expecting(Category::Mapping, other)),
            None => Err(DeError::not_implemented()),
        };
        result.map_err(|error| at(self.step.as_ref(), error))
    }
}

/// The single entry of a one-entry mapping; any other length is `InvalidLength`.
fn one_entry(entries: &[(usize, usize)]) -> Result<(usize, usize), DeError> {
    match entries {
        [entry] => Ok(*entry),
        _ => Err(DeError::data(DataKind::InvalidLength {
            len: entries.len(),
        })),
    }
}

/// The variant name of a local tag `!Name`; `None` for `!!x`, `tag:` forms and
/// tags with a second `!`.
fn tag_variant(tag: &str) -> Option<&str> {
    let name = tag.strip_prefix('!')?;
    if name.is_empty() || name.contains('!') || name.contains(':') {
        None
    } else {
        Some(name)
    }
}

fn mismatch(found: Category) -> DeError {
    DeError::data(DataKind::TypeMismatch {
        expected: Some(Category::Enum),
        found,
    })
}

fn mismatch_expecting(expected: Category, node: &SNode) -> DeError {
    DeError::data(DataKind::TypeMismatch {
        expected: Some(expected),
        found: category_of(node),
    })
}

const fn typed_category(typed: &Typed) -> Category {
    match typed {
        Typed::Str => Category::String,
        Typed::Null => Category::Null,
        Typed::Bool(_) => Category::Boolean,
        Typed::Int(_) | Typed::UInt(_) => Category::Integer,
        Typed::Float(_) => Category::Float,
    }
}

const fn category_of(node: &SNode) -> Category {
    match node {
        SNode::Scalar { typed, .. } => typed_category(typed),
        SNode::Seq(_) => Category::Sequence,
        SNode::Map(_) => Category::Mapping,
        SNode::Tagged { .. } => Category::Tagged,
    }
}

#[cfg(test)]
mod tests {
    use super::super::source::Source;
    use super::*;
    use ::serde::Deserialize;
    use ::serde::Deserializer;

    #[test]
    fn tag_variant_table() {
        assert_eq!(tag_variant("!Name"), Some("Name"));
        assert_eq!(tag_variant("!"), None);
        assert_eq!(tag_variant("!!str"), None);
        assert_eq!(tag_variant("!a!b"), None);
        assert_eq!(tag_variant("tag:yaml.org,2002:str"), None);
        assert_eq!(tag_variant("!a:b"), None);
        assert_eq!(tag_variant("Name"), None);
    }

    #[test]
    fn one_entry_checks_length() {
        assert_eq!(one_entry(&[(1, 2)]).ok(), Some((1, 2)));
        for entries in [&[][..], &[(0, 1), (2, 3)][..]] {
            let error = one_entry(entries).unwrap_err();
            assert_eq!(
                error.kind(),
                Some(DataKind::InvalidLength { len: entries.len() })
            );
        }
    }

    /// A deserializer that sends every enum request to `visit_enum`.
    struct EnumOnly<'a>(NodeDe<'a>);

    impl<'de> Deserializer<'de> for EnumOnly<'_> {
        type Error = DeError;

        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, DeError> {
            Err(DeError::not_implemented())
        }

        fn deserialize_enum<V: Visitor<'de>>(
            self,
            name: &'static str,
            variants: &'static [&'static str],
            visitor: V,
        ) -> Result<V::Value, DeError> {
            visit_enum(self.0, name, variants, visitor)
        }

        ::serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
            bytes byte_buf option unit unit_struct newtype_struct seq tuple
            tuple_struct map struct identifier ignored_any
        }
    }

    #[derive(Debug, PartialEq, Deserialize)]
    enum E {
        A,
        B,
    }

    fn scalar(src: &mut Source, text: &str, typed: Typed) -> usize {
        src.push(SNode::Scalar {
            text: Some(text.to_owned().into()),
            typed,
        })
    }

    fn read(src: &Source) -> Result<E, DeError> {
        E::deserialize(EnumOnly(NodeDe::new(src)))
    }

    #[test]
    fn scalar_names_a_unit_variant() {
        let mut src = Source::new();
        let id = scalar(&mut src, "B", Typed::Str);
        src.set_root(id);
        assert_eq!(read(&src).ok(), Some(E::B));
    }

    #[test]
    fn unknown_variant_keeps_the_static_list() {
        let mut src = Source::new();
        let id = scalar(&mut src, "Z", Typed::Str);
        src.set_root(id);
        let error = read(&src).unwrap_err();
        assert_eq!(
            error.kind(),
            Some(DataKind::UnknownVariant {
                expected: &["A", "B"]
            })
        );
    }

    #[test]
    fn one_entry_mapping_with_null_payload_is_a_unit_variant() {
        let mut src = Source::new();
        let key = scalar(&mut src, "A", Typed::Str);
        let null = scalar(&mut src, "", Typed::Null);
        let map = src.push(SNode::Map(vec![(key, null)]));
        src.set_root(map);
        assert_eq!(read(&src).ok(), Some(E::A));
    }

    #[test]
    fn non_null_unit_payload_is_a_mismatch_with_the_key_step() {
        let mut src = Source::new();
        let key = scalar(&mut src, "A", Typed::Str);
        let one = scalar(&mut src, "1", Typed::Int(1));
        let map = src.push(SNode::Map(vec![(key, one)]));
        src.set_root(map);
        let error = read(&src).unwrap_err();
        assert_eq!(
            error.kind(),
            Some(DataKind::TypeMismatch {
                expected: Some(Category::Null),
                found: Category::Integer
            })
        );
        assert_eq!(error.path().len(), 1);
    }

    #[test]
    fn mapping_with_two_entries_is_invalid_length() {
        let mut src = Source::new();
        let k1 = scalar(&mut src, "A", Typed::Str);
        let k2 = scalar(&mut src, "B", Typed::Str);
        let null = scalar(&mut src, "", Typed::Null);
        let map = src.push(SNode::Map(vec![(k1, null), (k2, null)]));
        src.set_root(map);
        assert_eq!(
            read(&src).unwrap_err().kind(),
            Some(DataKind::InvalidLength { len: 2 })
        );
    }

    #[test]
    fn local_tag_names_the_variant_without_a_path_step() {
        // A null inner value comes from a `Value`; text never produces it (R313).
        let mut src = Source::new();
        let null = scalar(&mut src, "", Typed::Null);
        let tagged = src.push(SNode::Tagged {
            tag: "!B".into(),
            inner: null,
        });
        src.set_root(tagged);
        assert_eq!(read(&src).ok(), Some(E::B));
    }

    #[test]
    fn foreign_tag_sequence_and_valueless_scalar_are_errors() {
        let mut src = Source::new();
        let null = scalar(&mut src, "", Typed::Null);
        let tagged = src.push(SNode::Tagged {
            tag: "!!x".into(),
            inner: null,
        });
        src.set_root(tagged);
        assert!(read(&src).is_err());

        let mut src = Source::new();
        let seq = src.push(SNode::Seq(Vec::new()));
        src.set_root(seq);
        assert!(read(&src).is_err());

        let mut src = Source::new();
        let n = src.push(SNode::Scalar {
            text: None,
            typed: Typed::Int(1),
        });
        src.set_root(n);
        assert!(read(&src).is_err());
    }
}
