//! Sequence and mapping accessors with path steps.
//!
//! [`visit_seq`] and [`visit_map`] feed the children of a container node to a
//! serde visitor. Children are read through [`NodeDe`] at the depth `de`
//! carries (the caller has already counted the container). Path steps are
//! added only when an error passes through an accessor, so the success path
//! allocates nothing for them.

use ::serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};

use super::de::NodeDe;
use super::error::{DataKind, DeError};
use super::source::{SNode, Source, Typed};
use crate::yaml::value::Segment;

/// The path step of a mapping key, or `None` for a collection, tagged or
/// unknown key (which cannot be addressed).
///
/// A scalar key is its decoded text; a value-origin non-string scalar has no
/// text and is rendered from its typed value.
fn key_segment(src: &Source, id: usize) -> Option<Segment> {
    match src.node(id)? {
        SNode::Scalar {
            text: Some(text), ..
        } => Some(Segment::Key(text.as_ref().to_owned())),
        SNode::Scalar { text: None, typed } => Some(Segment::Key(render(*typed))),
        SNode::Seq(_) | SNode::Map(_) | SNode::Tagged { .. } => None,
    }
}

/// The text of a scalar that has none of its own.
fn render(typed: Typed) -> String {
    match typed {
        Typed::Str => String::new(),
        Typed::Null => "null".to_owned(),
        Typed::Bool(b) => b.to_string(),
        Typed::Int(i) => i.to_string(),
        Typed::UInt(u) => u.to_string(),
        Typed::Float(f) if f.is_nan() => ".nan".to_owned(),
        Typed::Float(f) if f.is_infinite() && f.is_sign_negative() => "-.inf".to_owned(),
        Typed::Float(f) if f.is_infinite() => ".inf".to_owned(),
        Typed::Float(f) => f.to_string(),
    }
}

/// The error for a visitor that returned without consuming every child.
fn leftover(remaining: usize, len: usize) -> Option<DeError> {
    (remaining > 0).then(|| DeError::data(DataKind::InvalidLength { len }))
}

/// Applies the path step of `segment` to an error from a child; no segment
/// cuts the path at the container.
fn step(mut error: DeError, segment: Option<Segment>) -> DeError {
    match segment {
        Some(segment) => error.push_front(segment),
        None => error.clear_path(),
    }
    error
}

struct SeqReader<'a, 's> {
    de: NodeDe<'s>,
    items: &'a [usize],
    next: usize,
}

impl<'de> SeqAccess<'de> for SeqReader<'_, '_> {
    type Error = DeError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, DeError> {
        let Some(&id) = self.items.get(self.next) else {
            return Ok(None);
        };
        let index = self.next;
        self.next += 1;
        let child = NodeDe { id, ..self.de };
        seed.deserialize(child)
            .map(Some)
            .map_err(|e| step(e, Some(Segment::Index(index))))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.items.len().saturating_sub(self.next))
    }
}

/// Feeds the items of a sequence node to `visitor`.
///
/// # Errors
///
/// A data error of the visitor or of an item, with its path step; items the
/// visitor left unread give `InvalidLength`.
pub(crate) fn visit_seq<'de, V: Visitor<'de>>(
    de: NodeDe<'_>,
    items: &[usize],
    visitor: V,
) -> Result<V::Value, DeError> {
    let mut reader = SeqReader { de, items, next: 0 };
    let value = visitor.visit_seq(&mut reader)?;
    match leftover(items.len().saturating_sub(reader.next), items.len()) {
        Some(error) => Err(error),
        None => Ok(value),
    }
}

struct MapReader<'a, 's> {
    de: NodeDe<'s>,
    entries: &'a [(usize, usize)],
    next: usize,
    /// Value id and key id of the entry whose key was just read; the path
    /// step is built from the key only when an error needs it.
    pending: Option<(usize, usize)>,
}

impl<'de> MapAccess<'de> for MapReader<'_, '_> {
    type Error = DeError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, DeError> {
        let Some(&(key, value)) = self.entries.get(self.next) else {
            return Ok(None);
        };
        self.next += 1;
        let child = NodeDe { id: key, ..self.de };
        match seed.deserialize(child) {
            Ok(out) => {
                self.pending = Some((value, key));
                Ok(Some(out))
            }
            Err(e) => Err(step(e, key_segment(self.de.src, key))),
        }
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, DeError> {
        let Some((id, key)) = self.pending.take() else {
            return Err(DeError::data(DataKind::Unsupported {
                what: "value without key",
            }));
        };
        let child = NodeDe { id, ..self.de };
        seed.deserialize(child)
            .map_err(|e| step(e, key_segment(self.de.src, key)))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.entries.len().saturating_sub(self.next))
    }
}

/// Feeds the entries of a mapping node to `visitor`.
///
/// # Errors
///
/// A data error of the visitor or of an entry, with its path step (a
/// collection or tagged key cuts the path at the mapping); entries the
/// visitor left unread give `InvalidLength`.
pub(crate) fn visit_map<'de, V: Visitor<'de>>(
    de: NodeDe<'_>,
    entries: &[(usize, usize)],
    visitor: V,
) -> Result<V::Value, DeError> {
    let mut reader = MapReader {
        de,
        entries,
        next: 0,
        pending: None,
    };
    let value = visitor.visit_map(&mut reader)?;
    match leftover(entries.len().saturating_sub(reader.next), entries.len()) {
        Some(error) => Err(error),
        None => Ok(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde::de::IgnoredAny;
    use std::fmt;

    fn scalar(s: &mut Source, text: Option<&str>, typed: Typed) -> usize {
        s.push(SNode::Scalar {
            text: text.map(|text| text.to_owned().into()),
            typed,
        })
    }

    #[test]
    fn segments_of_every_scalar_type() {
        let mut s = Source::new();
        let cases = [
            (Some("k"), Typed::Str, "k"),
            (Some("1"), Typed::Int(1), "1"),
            (Some("~"), Typed::Null, "~"),
            (None, Typed::Int(-3), "-3"),
            (None, Typed::UInt(u64::MAX), "18446744073709551615"),
            (None, Typed::Bool(true), "true"),
            (None, Typed::Null, "null"),
            (None, Typed::Float(1.5), "1.5"),
            (None, Typed::Float(f64::NAN), ".nan"),
            (None, Typed::Float(f64::INFINITY), ".inf"),
            (None, Typed::Float(f64::NEG_INFINITY), "-.inf"),
        ];
        for (text, typed, want) in cases {
            let id = scalar(&mut s, text, typed);
            assert_eq!(key_segment(&s, id), Some(Segment::Key(want.to_owned())));
        }
    }

    #[test]
    fn collection_tagged_and_missing_keys_have_no_segment() {
        let mut s = Source::new();
        let leaf = scalar(&mut s, Some("x"), Typed::Str);
        let seq = s.push(SNode::Seq(vec![leaf]));
        let map = s.push(SNode::Map(Vec::new()));
        let tagged = s.push(SNode::Tagged {
            tag: "!t".into(),
            inner: leaf,
        });
        for id in [seq, map, tagged, 99] {
            assert_eq!(key_segment(&s, id), None);
        }
    }

    #[test]
    fn leftover_rule() {
        assert!(leftover(0, 3).is_none());
        assert_eq!(
            leftover(2, 3),
            Some(DeError::data(DataKind::InvalidLength { len: 3 }))
        );
    }

    #[test]
    fn step_pushes_or_truncates() {
        let base = DeError::data(DataKind::Custom);
        let inner = step(base, Some(Segment::Index(2)));
        let outer = step(inner, Some(Segment::Key("a".to_owned())));
        assert_eq!(outer.path().len(), 2);
        assert_eq!(step(outer, None).path().len(), 0);
    }

    struct Reads(usize);

    impl<'de> Visitor<'de> for Reads {
        type Value = usize;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("any")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<usize, A::Error> {
            assert_eq!(seq.size_hint(), Some(2));
            for _ in 0..self.0 {
                seq.next_element::<IgnoredAny>()?;
            }
            Ok(self.0)
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<usize, A::Error> {
            assert_eq!(map.size_hint(), Some(2));
            for _ in 0..self.0 {
                map.next_entry::<IgnoredAny, IgnoredAny>()?;
            }
            Ok(self.0)
        }
    }

    fn two_item_source() -> Source<'static> {
        let mut s = Source::new();
        let a = scalar(&mut s, Some("a"), Typed::Str);
        let b = scalar(&mut s, Some("b"), Typed::Str);
        let seq = s.push(SNode::Seq(vec![a, b]));
        s.set_root(seq);
        s
    }

    #[test]
    fn unread_items_and_entries_are_invalid_length() {
        let s = two_item_source();
        let de = NodeDe::new(&s);
        assert_eq!(
            visit_seq(de, &[0, 1], Reads(0)),
            Err(DeError::data(DataKind::InvalidLength { len: 2 }))
        );
        assert_eq!(
            visit_map(de, &[(0, 1), (1, 0)], Reads(0)),
            Err(DeError::data(DataKind::InvalidLength { len: 2 }))
        );
    }

    /// A seed that fails without reading its deserializer.
    struct Fails;

    impl<'de> DeserializeSeed<'de> for Fails {
        type Value = ();

        fn deserialize<D: ::serde::Deserializer<'de>>(self, _: D) -> Result<(), D::Error> {
            Err(::serde::de::Error::custom("seed failure"))
        }
    }

    /// Skips the first seed, then fails the next (or fails the key seed).
    struct FailSecond {
        keys: bool,
    }

    impl<'de> Visitor<'de> for FailSecond {
        type Value = ();

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("any")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
            seq.next_element_seed(Skip)?;
            seq.next_element_seed(Fails)?;
            Ok(())
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            if self.keys {
                map.next_key_seed(Fails)?;
            } else {
                map.next_key_seed(Skip)?;
                map.next_value_seed(Fails)?;
            }
            Ok(())
        }
    }

    /// A seed that succeeds without reading its deserializer.
    struct Skip;

    impl<'de> DeserializeSeed<'de> for Skip {
        type Value = ();

        fn deserialize<D: ::serde::Deserializer<'de>>(self, _: D) -> Result<(), D::Error> {
            Ok(())
        }
    }

    fn path_of(error: &DeError) -> Vec<Segment> {
        error.path().segments().to_vec()
    }

    #[test]
    fn seq_child_error_carries_its_index() {
        let s = two_item_source();
        let e = visit_seq(NodeDe::new(&s), &[0, 1], FailSecond { keys: false }).unwrap_err();
        assert_eq!(path_of(&e), vec![Segment::Index(1)]);
    }

    #[test]
    fn map_value_error_carries_its_scalar_key() {
        let s = two_item_source();
        let e = visit_map(
            NodeDe::new(&s),
            &[(0, 1), (1, 0)],
            FailSecond { keys: false },
        )
        .unwrap_err();
        assert_eq!(path_of(&e), vec![Segment::Key("a".to_owned())]);
    }

    #[test]
    fn map_key_error_carries_its_own_segment() {
        let s = two_item_source();
        let e = visit_map(
            NodeDe::new(&s),
            &[(0, 1), (1, 0)],
            FailSecond { keys: true },
        )
        .unwrap_err();
        assert_eq!(path_of(&e), vec![Segment::Key("a".to_owned())]);
    }

    #[test]
    fn collection_key_cuts_the_path() {
        let mut s = Source::new();
        let leaf = scalar(&mut s, Some("x"), Typed::Str);
        let key = s.push(SNode::Seq(vec![leaf]));
        let map = s.push(SNode::Map(vec![(key, leaf)]));
        s.set_root(map);
        let de = NodeDe::new(&s);
        let e = visit_map(de, &[(key, leaf)], FailSecond { keys: false }).unwrap_err();
        assert!(path_of(&e).is_empty());
        let e = visit_map(de, &[(key, leaf)], FailSecond { keys: true }).unwrap_err();
        assert!(path_of(&e).is_empty());
    }
}
