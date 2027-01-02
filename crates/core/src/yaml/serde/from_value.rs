//! Builds a [`Source`] from a [`Value`] (value origin).
//!
//! The walk is iterative (an explicit stack), so no algorithm recurses on
//! input depth. Strings keep their text, borrowed from `value` (the arena
//! copies no string); every other scalar has no source text. A tagged value
//! becomes [`SNode::Tagged`] with its tag borrowed. Mapping entries keep their
//! insertion order and are walked in place, never collected first.
//!
//! Budgets (R304): container depth counts the root container as level 1 and
//! is capped at `min(max_depth, MAX_RECURSION)`; a tag directly inside another
//! tag is one more level of that depth; every value, keys included,
//! counts against `max_nodes`; a string over `max_scalar_bytes` is rejected.
//! A mapping with the reserved key `TAGGED_FIELD` is rejected.

use std::borrow::Cow;

use super::error::{DataKind, DeError};
use super::marker::TAGGED_FIELD;
use super::source::{MAX_RECURSION, SNode, Source, Typed};
use crate::yaml::error::LimitKind;
use crate::yaml::limits::Limits;
use crate::yaml::value::{Number, Value};

/// A container being built.
enum Frame<'a> {
    Seq {
        rest: std::slice::Iter<'a, Value>,
        ids: Vec<usize>,
    },
    Map {
        rest: std::slice::Iter<'a, (Value, Value)>,
        /// The value waiting for its key to finish.
        pending: Option<&'a Value>,
        /// The finished key, while its value is being built.
        key: Option<usize>,
        entries: Vec<(usize, usize)>,
    },
    Tagged {
        tag: &'a str,
        /// Whether this tag, being directly inside another, took a level.
        charged: bool,
    },
}

const fn limit(kind: LimitKind) -> DeError {
    DeError::data(DataKind::Limit(kind))
}

fn typed_number(number: &Number) -> Typed {
    if let Some(i) = number.as_i64() {
        Typed::Int(i)
    } else if let Some(u) = number.as_u64() {
        Typed::UInt(u)
    } else {
        Typed::Float(number.as_f64().unwrap_or(f64::NAN))
    }
}

/// Converts `value` into a [`Source`] under `limits`.
///
/// # Errors
///
/// `DataKind::Limit` when a budget is exceeded, or `DataKind::ReservedKey`.
pub(crate) fn build<'v>(value: &'v Value, limits: &Limits) -> Result<Source<'v>, DeError> {
    let max_depth = limits.max_depth().min(MAX_RECURSION);
    let max_nodes = limits.max_nodes();
    let max_scalar = limits.max_scalar_bytes();

    let mut src = Source::new();
    let mut stack: Vec<Frame<'v>> = Vec::new();
    let mut levels = 0usize;
    let mut count = 0usize;
    let mut next: Option<&'v Value> = Some(value);
    let mut done: Option<usize> = None;

    loop {
        if let Some(v) = next.take() {
            count = count.saturating_add(1);
            if count > max_nodes {
                return Err(limit(LimitKind::Nodes));
            }
            match v {
                Value::Null => {
                    done = Some(src.push(SNode::Scalar {
                        text: None,
                        typed: Typed::Null,
                    }));
                }
                Value::Bool(b) => {
                    done = Some(src.push(SNode::Scalar {
                        text: None,
                        typed: Typed::Bool(*b),
                    }));
                }
                Value::Number(n) => {
                    done = Some(src.push(SNode::Scalar {
                        text: None,
                        typed: typed_number(n),
                    }));
                }
                Value::String(s) => {
                    if s.len() > max_scalar {
                        return Err(limit(LimitKind::ScalarBytes));
                    }
                    done = Some(src.push(SNode::Scalar {
                        text: Some(Cow::Borrowed(s.as_str())),
                        typed: Typed::Str,
                    }));
                }
                Value::Sequence(items) => {
                    if levels >= max_depth {
                        return Err(limit(LimitKind::Depth));
                    }
                    levels += 1;
                    stack.push(Frame::Seq {
                        rest: items.iter(),
                        ids: Vec::with_capacity(items.len().min(1024)),
                    });
                }
                Value::Mapping(map) => {
                    if levels >= max_depth {
                        return Err(limit(LimitKind::Depth));
                    }
                    levels += 1;
                    let pairs = map.entries();
                    if pairs
                        .iter()
                        .any(|(k, _)| matches!(k, Value::String(s) if s == TAGGED_FIELD))
                    {
                        return Err(DeError::data(DataKind::ReservedKey));
                    }
                    let entries = Vec::with_capacity(pairs.len().min(1024));
                    stack.push(Frame::Map {
                        rest: pairs.iter(),
                        pending: None,
                        key: None,
                        entries,
                    });
                }
                Value::Tagged(t) => {
                    // A single tag is free; one directly inside another is a
                    // level, which bounds how often the reader recurses.
                    let charged = matches!(stack.last(), Some(Frame::Tagged { .. }));
                    if charged {
                        if levels >= max_depth {
                            return Err(limit(LimitKind::Depth));
                        }
                        levels += 1;
                    }
                    stack.push(Frame::Tagged {
                        tag: t.tag().as_str(),
                        charged,
                    });
                    next = Some(t.value());
                    continue;
                }
            }
        }

        if let Some(id) = done.take() {
            match stack.last_mut() {
                None => {
                    src.set_root(id);
                    return Ok(src);
                }
                Some(Frame::Seq { ids, .. }) => ids.push(id),
                Some(Frame::Map { key, entries, .. }) => match key.take() {
                    Some(k) => entries.push((k, id)),
                    None => *key = Some(id),
                },
                Some(Frame::Tagged { .. }) => {
                    if let Some(Frame::Tagged { tag, charged }) = stack.pop() {
                        levels = levels.saturating_sub(usize::from(charged));
                        done = Some(src.push(SNode::Tagged {
                            tag: Cow::Borrowed(tag),
                            inner: id,
                        }));
                    }
                    continue;
                }
            }
        }

        match stack.last_mut() {
            Some(Frame::Seq { rest, .. }) => match rest.next() {
                Some(v) => next = Some(v),
                None => {
                    if let Some(Frame::Seq { ids, .. }) = stack.pop() {
                        levels = levels.saturating_sub(1);
                        done = Some(src.push(SNode::Seq(ids)));
                    }
                }
            },
            Some(Frame::Map {
                rest, pending, key, ..
            }) => {
                if key.is_some() {
                    next = pending.take();
                } else {
                    match rest.next() {
                        Some((k, v)) => {
                            *pending = Some(v);
                            next = Some(k);
                        }
                        None => {
                            if let Some(Frame::Map { entries, .. }) = stack.pop() {
                                levels = levels.saturating_sub(1);
                                done = Some(src.push(SNode::Map(entries)));
                            }
                        }
                    }
                }
            }
            // A tagged frame is finished as soon as its inner node is built.
            Some(Frame::Tagged { .. }) | None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::value::{Mapping, Tag, Tagged};

    fn ok(v: &Value) -> Source<'_> {
        build(v, &Limits::new()).unwrap()
    }

    fn nested(levels: usize) -> Value {
        let mut v = Value::Null;
        for _ in 0..levels {
            v = Value::Sequence(vec![v]);
        }
        v
    }

    fn root<'s>(s: &'s Source<'_>) -> &'s SNode<'s> {
        s.node(s.root()).unwrap()
    }

    fn scalar(text: Option<&str>, typed: Typed) -> SNode<'_> {
        SNode::Scalar {
            text: text.map(Cow::Borrowed),
            typed,
        }
    }

    #[test]
    fn scalars() {
        assert_eq!(root(&ok(&Value::Null)), &scalar(None, Typed::Null));
        assert_eq!(
            root(&ok(&Value::Bool(true))),
            &scalar(None, Typed::Bool(true))
        );
        assert_eq!(
            root(&ok(&Value::from(-3i64))),
            &scalar(None, Typed::Int(-3))
        );
        assert_eq!(
            root(&ok(&Value::from(u64::MAX))),
            &scalar(None, Typed::UInt(u64::MAX))
        );
        assert_eq!(
            root(&ok(&Value::from(1.5))),
            &scalar(None, Typed::Float(1.5))
        );
        assert_eq!(root(&ok(&Value::from("a"))), &scalar(Some("a"), Typed::Str));
    }

    #[test]
    fn nan_key_and_value() {
        let mut m = Mapping::new();
        m.insert(Value::from(f64::NAN), Value::from(f64::NAN));
        let value = Value::Mapping(m);
        let s = ok(&value);
        let SNode::Map(entries) = root(&s) else {
            panic!("not a map")
        };
        assert_eq!(entries.len(), 1);
        let (k, _) = entries[0];
        let Some(SNode::Scalar {
            typed: Typed::Float(f),
            ..
        }) = s.node(k)
        else {
            panic!("not a float")
        };
        assert!(f.is_nan());
    }

    #[test]
    fn empty_collections() {
        let value = Value::Sequence(Vec::new());
        let s = ok(&value);
        assert_eq!(root(&s), &SNode::Seq(Vec::new()));
        let value = Value::Mapping(Mapping::new());
        let s = ok(&value);
        assert_eq!(root(&s), &SNode::Map(Vec::new()));
    }

    #[test]
    fn mapping_keeps_insertion_order() {
        let mut m = Mapping::new();
        m.insert(Value::from("z"), Value::from(1i64));
        m.insert(Value::from("a"), Value::from(2i64));
        let value = Value::Mapping(m);
        let s = ok(&value);
        let SNode::Map(entries) = root(&s) else {
            panic!("not a map")
        };
        let texts: Vec<_> = entries
            .iter()
            .map(|(k, _)| match s.node(*k) {
                Some(SNode::Scalar { text, .. }) => text.clone().unwrap().into_owned(),
                _ => panic!("key"),
            })
            .collect();
        assert_eq!(texts, ["z", "a"]);
    }

    #[test]
    fn nested_tags() {
        let inner = Value::Tagged(Box::new(Tagged::new(Tag::new("!a"), Value::from(1i64))));
        let outer = Value::Tagged(Box::new(Tagged::new(Tag::new("!b"), inner)));
        let value = Value::Sequence(vec![outer]);
        let s = ok(&value);
        let SNode::Seq(items) = root(&s) else {
            panic!("seq")
        };
        let Some(SNode::Tagged { tag, inner }) = s.node(items[0]) else {
            panic!("tagged")
        };
        assert_eq!(tag, "!b");
        let Some(SNode::Tagged { tag, inner }) = s.node(*inner) else {
            panic!("tagged inner")
        };
        assert_eq!(tag, "!a");
        assert_eq!(s.node(*inner), Some(&scalar(None, Typed::Int(1))));
    }

    fn tags(links: usize, mut v: Value) -> Value {
        for _ in 0..links {
            v = Value::Tagged(Box::new(Tagged::new(Tag::new("!t"), v)));
        }
        v
    }

    #[test]
    fn only_directly_nested_tags_take_a_level() {
        let none = Limits::new().with_max_depth(0);
        assert!(build(&tags(1, Value::Null), &none).is_ok());
        let e = build(&tags(2, Value::Null), &none).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::Limit(LimitKind::Depth)));
    }

    #[test]
    fn tag_levels_are_released_between_siblings() {
        // Each item needs the sequence and one level for its inner tag.
        let items = Value::Sequence((0..100).map(|_| tags(2, Value::Null)).collect());
        assert!(build(&items, &Limits::new().with_max_depth(2)).is_ok());
        let e = build(&items, &Limits::new().with_max_depth(1)).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::Limit(LimitKind::Depth)));
        // A tag around a sequence of tags is not directly around them.
        let around = tags(1, Value::Sequence(vec![tags(1, Value::Null)]));
        assert!(build(&around, &Limits::new().with_max_depth(1)).is_ok());
    }

    #[test]
    fn reserved_key_rejected() {
        let mut m = Mapping::new();
        m.insert(Value::from(TAGGED_FIELD), Value::Null);
        let e = build(&Value::Mapping(m), &Limits::new()).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::ReservedKey));
        let mut m = Mapping::new();
        m.insert(Value::from("$pawells-yaml::other"), Value::Null);
        assert!(build(&Value::Mapping(m), &Limits::new()).is_ok());
    }

    #[test]
    fn depth_boundary_default() {
        assert!(build(&nested(64), &Limits::new()).is_ok());
        let e = build(&nested(65), &Limits::new()).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::Limit(LimitKind::Depth)));
    }

    #[test]
    fn depth_ceiling_with_raised_limits() {
        let l = Limits::new()
            .with_max_depth(1_000_000)
            .with_max_nodes(10_000_000);
        assert!(build(&nested(256), &l).is_ok());
        let e = build(&nested(257), &l).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::Limit(LimitKind::Depth)));
    }

    #[test]
    fn depth_counts_mapping_levels_and_siblings_reset() {
        let mut v = Value::Null;
        for _ in 0..65 {
            let mut m = Mapping::new();
            m.insert(Value::from("k"), v);
            v = Value::Mapping(m);
        }
        let e = build(&v, &Limits::new()).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::Limit(LimitKind::Depth)));
        // Many sibling containers at depth 2 do not accumulate.
        let siblings = Value::Sequence((0..100).map(|_| Value::Sequence(Vec::new())).collect());
        assert!(build(&siblings, &Limits::new().with_max_depth(2)).is_ok());
    }

    #[test]
    fn node_boundary() {
        let v = Value::Sequence(vec![Value::Null, Value::Null, Value::Null]);
        assert!(build(&v, &Limits::new().with_max_nodes(4)).is_ok());
        let e = build(&v, &Limits::new().with_max_nodes(3)).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::Limit(LimitKind::Nodes)));
        let mut m = Mapping::new();
        m.insert(Value::from("k"), Value::Null);
        let v = Value::Mapping(m);
        assert!(build(&v, &Limits::new().with_max_nodes(3)).is_ok());
        assert!(build(&v, &Limits::new().with_max_nodes(2)).is_err());
    }

    #[test]
    fn scalar_bytes_boundary() {
        let v = Value::from("abcd");
        assert!(build(&v, &Limits::new().with_max_scalar_bytes(4)).is_ok());
        let e = build(&v, &Limits::new().with_max_scalar_bytes(3)).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::Limit(LimitKind::ScalarBytes)));
    }

    #[test]
    fn sequence_ids_are_in_order() {
        let v = Value::Sequence(vec![Value::from(1i64), Value::from(2i64)]);
        let s = ok(&v);
        let SNode::Seq(items) = root(&s) else {
            panic!("seq")
        };
        assert_eq!(items.len(), 2);
        assert_eq!(s.len(), 3);
    }

    #[test]
    fn strings_and_tags_are_borrowed_from_the_value() {
        let mut m = Mapping::new();
        m.insert(Value::from("key"), Value::from("text"));
        let tagged = Value::Tagged(Box::new(Tagged::new(Tag::new("!t"), Value::Mapping(m))));
        let s = ok(&tagged);
        let Some(SNode::Tagged { tag, inner }) = s.node(s.root()) else {
            panic!("tagged")
        };
        assert!(matches!(tag, Cow::Borrowed("!t")));
        let Some(SNode::Map(entries)) = s.node(*inner) else {
            panic!("map")
        };
        let &(k, v) = entries.first().unwrap();
        for (id, want) in [(k, "key"), (v, "text")] {
            let Some(SNode::Scalar { text, .. }) = s.node(id) else {
                panic!("scalar")
            };
            assert!(matches!(text, Some(Cow::Borrowed(t)) if *t == want));
        }
    }

    #[test]
    fn reserved_key_is_found_after_other_entries_and_nested() {
        // The reserved key is rejected wherever it stands in the mapping and
        // however deep the mapping is.
        let mut m = Mapping::new();
        m.insert(Value::from("a"), Value::Null);
        m.insert(Value::from("b"), Value::Null);
        m.insert(Value::from(TAGGED_FIELD), Value::Null);
        let mut outer = Mapping::new();
        outer.insert(Value::from("x"), Value::Mapping(m));
        let v = Value::Sequence(vec![Value::Null, Value::Mapping(outer)]);
        let e = build(&v, &Limits::new()).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::ReservedKey));
        // A tagged string with the reserved text is not the reserved key.
        let mut m = Mapping::new();
        let key = Value::Tagged(Box::new(Tagged::new(
            Tag::new("!t"),
            Value::from(TAGGED_FIELD),
        )));
        m.insert(key, Value::Null);
        assert!(build(&Value::Mapping(m), &Limits::new()).is_ok());
    }

    #[test]
    fn nested_mappings_keep_insertion_order_and_values() {
        let mut inner = Mapping::new();
        inner.insert(Value::from("q"), Value::from("1"));
        inner.insert(Value::from("p"), Value::from("2"));
        let mut m = Mapping::new();
        m.insert(Value::from("z"), Value::Mapping(inner));
        m.insert(Value::from("a"), Value::from("3"));
        let value = Value::Mapping(m.clone());
        let s = ok(&value);
        let text = |id: usize| match s.node(id) {
            Some(SNode::Scalar { text, .. }) => text.as_deref().unwrap().to_owned(),
            _ => panic!("scalar"),
        };
        let SNode::Map(entries) = root(&s) else {
            panic!("map")
        };
        let &[(z, inner), (a, three)] = entries.as_slice() else {
            panic!("two entries")
        };
        assert_eq!(
            (text(z), text(a), text(three)),
            ("z".into(), "a".into(), "3".into())
        );
        let Some(SNode::Map(inner)) = s.node(inner) else {
            panic!("inner map")
        };
        let read: Vec<_> = inner.iter().map(|&(k, v)| (text(k), text(v))).collect();
        assert_eq!(read, [("q".into(), "1".into()), ("p".into(), "2".into())]);
        // Every value and key counts against the node limit: the root, its two
        // keys and two values, and the inner mapping's four.
        let v = Value::Mapping(m);
        assert!(build(&v, &Limits::new().with_max_nodes(9)).is_ok());
        let e = build(&v, &Limits::new().with_max_nodes(8)).unwrap_err();
        assert_eq!(e.kind(), Some(DataKind::Limit(LimitKind::Nodes)));
    }
}
