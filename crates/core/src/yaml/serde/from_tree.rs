//! Builds a [`Source`] from a composed tree (text origin).
//!
//! The composer's [`Tree`] leaves merge keys and duplicate keys to its
//! projection to `Value`. This module walks the tree into [`SNode`]s, so the
//! typed layer keeps the decoded scalar text, and builds each mapping with the
//! composer's own rules (`compose::merge::resolve`) over source ids. The
//! result must equal `Tree::into_value` (requirement R303).
//!
//! An alias shares the source id of the anchored node, so the arena holds at
//! most one node per tree node (plus one per wrapped tag). The arena borrows
//! every scalar text and tag from the tree; nothing is copied. The walk is
//! iterative; nothing recurses on input depth.
//!
//! Key identity follows `Value`'s order without building a `Value` for a
//! scalar key: a [`KeyView`] borrows the key's text from the arena. Only a
//! collection or tagged key is materialised as a `Value`, once per source
//! node, and that one copy is shared between the memo and the per-mapping
//! indexes.

use std::borrow::Cow;
use std::collections::{BTreeMap, btree_map};
use std::rc::Rc;

use super::error::{DataKind, DeError};
use super::marker::TAGGED_FIELD;
use super::source::{SNode, Source, Typed};
use crate::yaml::compose::merge::{self, Host, Shape};
use crate::yaml::compose::node::{Env, Node, NodeData, Tree};
use crate::yaml::error::{SyntaxKind, YamlError};
use crate::yaml::span::Span;
use crate::yaml::value::{Mapping, Number, Tag, Tagged, Value};

/// Resolves merges and duplicate keys of `tree` into a [`Source`].
///
/// # Errors
///
/// The composer's errors as `DeError::Yaml` (`Semantic(DuplicateKey)` at the
/// key, `Semantic(BadMerge)` at the merge key), or `DataKind::ReservedKey` for
/// a mapping holding the key `$pawells-yaml::tagged` (the entry point attaches the
/// location).
pub(crate) fn build<'a>(tree: &'a Tree, env: &Env<'a>) -> Result<Source<'a>, DeError> {
    let mut builder = Builder {
        tree,
        env: *env,
        src: Source::new(),
        memo: vec![None; tree.nodes.len()],
        complex_keys: Vec::new(),
    };
    let root = builder.run()?;
    builder.src.set_root(root);
    Ok(builder.src)
}

/// One collection being built.
struct Frame {
    /// Tree id of the collection (aliases already followed).
    id: usize,
    /// Index of the next child to enter.
    next: usize,
    /// Source ids of the children entered so far.
    items: Vec<usize>,
}

enum Entered {
    /// The source id of a finished node.
    Done(usize),
    /// A collection to walk.
    Open(Frame),
}

struct Builder<'a> {
    tree: &'a Tree,
    env: Env<'a>,
    src: Source<'a>,
    /// Source id per tree id, once the node is finished.
    memo: Vec<Option<usize>>,
    /// The `Value` of each collection or tagged key node, by source id; the
    /// only copy, shared with the per-mapping indexes.
    complex_keys: Vec<Option<Rc<Value>>>,
}

impl<'a> Builder<'a> {
    fn internal(&self) -> DeError {
        DeError::Yaml(YamlError::Syntax {
            kind: SyntaxKind::Internal,
            at: self.env.location(Span::new(0, 0)),
        })
    }

    fn node(&self, id: usize) -> Result<&'a Node, DeError> {
        self.tree.nodes.get(id).ok_or_else(|| self.internal())
    }

    /// Follows aliases to the anchored node. Targets are older than their
    /// aliases; anything else is a corrupt tree.
    fn deref(&self, mut id: usize) -> Result<usize, DeError> {
        loop {
            match &self.node(id)?.data {
                NodeData::Alias(target) => {
                    if *target >= id {
                        return Err(self.internal());
                    }
                    id = *target;
                }
                _ => return Ok(id),
            }
        }
    }

    /// Wraps `inner` in `SNode::Tagged` when the node carries a kept tag and
    /// records the result for the tree id.
    fn finish_node(&mut self, id: usize, inner: usize) -> Result<usize, DeError> {
        let node = self.node(id)?;
        let out = match (&node.tag, node.wrap) {
            (Some(tag), true) => self.src.push(SNode::Tagged {
                tag: Cow::Borrowed(tag.as_str()),
                inner,
            }),
            _ => inner,
        };
        match self.memo.get_mut(id) {
            Some(slot) => *slot = Some(out),
            None => return Err(self.internal()),
        }
        Ok(out)
    }

    fn enter(&mut self, child: usize) -> Result<Entered, DeError> {
        let id = self.deref(child)?;
        if let Some(done) = self.memo.get(id).copied().flatten() {
            return Ok(Entered::Done(done));
        }
        match &self.node(id)?.data {
            NodeData::Scalar { text, value } => {
                let typed = match value {
                    None => Typed::Str,
                    Some(Value::Null) => Typed::Null,
                    Some(Value::Bool(b)) => Typed::Bool(*b),
                    Some(Value::Number(n)) => typed_number(n),
                    Some(_) => return Err(self.internal()),
                };
                let inner = self.src.push(SNode::Scalar {
                    text: Some(Cow::Borrowed(text.as_str())),
                    typed,
                });
                Ok(Entered::Done(self.finish_node(id, inner)?))
            }
            NodeData::Sequence(children) | NodeData::Mapping(children) => {
                Ok(Entered::Open(Frame {
                    id,
                    next: 0,
                    items: Vec::with_capacity(children.len()),
                }))
            }
            NodeData::Alias(_) => Err(self.internal()),
        }
    }

    fn run(&mut self) -> Result<usize, DeError> {
        let mut stack: Vec<Frame> = Vec::new();
        match self.enter(self.tree.root)? {
            Entered::Done(id) => return Ok(id),
            Entered::Open(frame) => stack.push(frame),
        }
        loop {
            let Some(top) = stack.last_mut() else {
                return Err(self.internal());
            };
            let child = match self.node(top.id).map(|node| &node.data) {
                Ok(NodeData::Sequence(children) | NodeData::Mapping(children)) => {
                    children.get(top.next).copied()
                }
                _ => return Err(self.internal()),
            };
            if let Some(child) = child {
                top.next = top.next.saturating_add(1);
                match self.enter(child)? {
                    Entered::Done(id) => {
                        if let Some(top) = stack.last_mut() {
                            top.items.push(id);
                        }
                    }
                    Entered::Open(frame) => stack.push(frame),
                }
                continue;
            }
            let Some(frame) = stack.pop() else {
                return Err(self.internal());
            };
            let id = self.finish(frame)?;
            match stack.last_mut() {
                Some(parent) => parent.items.push(id),
                None => return Ok(id),
            }
        }
    }

    fn finish(&mut self, frame: Frame) -> Result<usize, DeError> {
        let inner = match &self.node(frame.id)?.data {
            NodeData::Sequence(_) => self.src.push(SNode::Seq(frame.items)),
            NodeData::Mapping(children) => {
                let entries = self.mapping(children, &frame.items)?;
                self.src.push(SNode::Map(entries))
            }
            NodeData::Scalar { .. } | NodeData::Alias(_) => return Err(self.internal()),
        };
        self.finish_node(frame.id, inner)
    }

    /// The entries of a mapping node, from the composer's rules
    /// ([`merge::resolve`]).
    fn mapping(
        &mut self,
        children: &[usize],
        items: &[usize],
    ) -> Result<Vec<(usize, usize)>, DeError> {
        let tree = self.tree;
        let env = self.env;
        let mut map = TypedMap {
            src: &self.src,
            complex_keys: &mut self.complex_keys,
            env,
            entries: Vec::with_capacity(items.len() / 2),
            index: BTreeMap::new(),
        };
        merge::resolve(&mut map, tree, &env, children, items.iter().copied())?;
        Ok(map.entries)
    }
}

#[cfg(test)]
thread_local! {
    /// Key values built (memo misses) on this thread, for the cost tests.
    static KEY_VALUES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A scalar key as `Value` would hold it, its text borrowed. The variants are
/// in `Value`'s variant order, so the derived order is `Value`'s.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ScalarKey<'s> {
    Null,
    Bool(bool),
    Number(Number),
    String(&'s str),
}

/// The identity of a key: compares exactly as the key's `Value` does.
///
/// Every scalar orders before every collection or tagged value in `Value`
/// (its variants `Null`, `Bool`, `Number` and `String` come before `Sequence`,
/// `Mapping` and `Tagged`), so the variant order of this enum keeps that.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum KeyView<'s> {
    /// An untagged scalar, read from the arena.
    Scalar(ScalarKey<'s>),
    /// A collection or tagged key, materialised once per source node.
    Complex(Rc<Value>),
}

/// The typed layer's [`Host`]: entries are source ids, and the identity of a
/// key is its [`KeyView`].
struct TypedMap<'b, 'a> {
    src: &'b Source<'a>,
    /// The builder's memo of collection and tagged key values.
    complex_keys: &'b mut Vec<Option<Rc<Value>>>,
    env: Env<'a>,
    /// Key and value ids, in mapping order.
    entries: Vec<(usize, usize)>,
    /// Position in `entries` per key. A complex view holds a `Value`, which
    /// orders and compares by content; its interior mutability is a lazily
    /// built lookup index that never affects `Ord`, so it is a sound
    /// `BTreeMap` key.
    index: BTreeMap<KeyView<'b>, usize>,
}

impl<'b> TypedMap<'b, '_> {
    fn internal(&self) -> DeError {
        DeError::Yaml(YamlError::Syntax {
            kind: SyntaxKind::Internal,
            at: self.env.location(Span::new(0, 0)),
        })
    }

    /// The identity of the key node `id`.
    fn key_view(&mut self, id: usize) -> Result<KeyView<'b>, DeError> {
        let src: &'b Source<'_> = self.src;
        match src.node(id) {
            Some(SNode::Scalar { text, typed }) => {
                let key = match *typed {
                    Typed::Str => ScalarKey::String(text.as_deref().unwrap_or_default()),
                    Typed::Null => ScalarKey::Null,
                    Typed::Bool(b) => ScalarKey::Bool(b),
                    Typed::Int(i) => ScalarKey::Number(Number::from_i64(i)),
                    Typed::UInt(u) => ScalarKey::Number(Number::from_u64(u)),
                    Typed::Float(f) => ScalarKey::Number(Number::from_f64(f)),
                };
                Ok(KeyView::Scalar(key))
            }
            Some(_) => {
                if let Some(Some(value)) = self.complex_keys.get(id) {
                    return Ok(KeyView::Complex(Rc::clone(value)));
                }
                #[cfg(test)]
                KEY_VALUES.with(|count| count.set(count.get().saturating_add(1)));
                let value = Rc::new(node_value(src, id).ok_or_else(|| self.internal())?);
                if self.complex_keys.len() <= id {
                    self.complex_keys.resize(id.saturating_add(1), None);
                }
                if let Some(slot) = self.complex_keys.get_mut(id) {
                    *slot = Some(Rc::clone(&value));
                }
                Ok(KeyView::Complex(value))
            }
            None => Err(self.internal()),
        }
    }
}

impl Host for TypedMap<'_, '_> {
    type Node = usize;
    /// The source id of a mapping.
    type Map = usize;
    type Entries = Vec<(usize, usize)>;
    type Error = DeError;

    /// Rejects the reserved key before the caller applies the duplicate-key
    /// policy. Merged keys need no check: each was set explicitly in the
    /// mapping it comes from.
    fn set(&mut self, key: usize, value: usize) -> Result<bool, DeError> {
        let view = self.key_view(key)?;
        if view == KeyView::Scalar(ScalarKey::String(TAGGED_FIELD)) {
            return Err(DeError::data(DataKind::ReservedKey));
        }
        if let Some(&position) = self.index.get(&view) {
            if let Some(entry) = self.entries.get_mut(position) {
                entry.1 = value;
            }
            return Ok(true);
        }
        self.index.insert(view, self.entries.len());
        self.entries.push((key, value));
        Ok(false)
    }

    fn add_missing(&mut self, key: usize, value: usize) -> Result<(), DeError> {
        let view = self.key_view(key)?;
        if let btree_map::Entry::Vacant(slot) = self.index.entry(view) {
            slot.insert(self.entries.len());
            self.entries.push((key, value));
        }
        Ok(())
    }

    fn shape(&self, node: usize) -> Shape<usize, usize> {
        match self.src.node(node) {
            Some(SNode::Map(_)) => Shape::Mapping(node),
            Some(SNode::Seq(items)) => Shape::Sequence(items.clone()),
            _ => Shape::Other,
        }
    }

    fn entries(&self, map: usize) -> Result<Vec<(usize, usize)>, DeError> {
        match self.src.node(map) {
            Some(SNode::Map(entries)) => Ok(entries.clone()),
            _ => Err(self.internal()),
        }
    }
}

fn typed_number(number: &Number) -> Typed {
    if let Some(value) = number.as_i64() {
        Typed::Int(value)
    } else if let Some(value) = number.as_u64() {
        Typed::UInt(value)
    } else {
        Typed::Float(number.as_f64().unwrap_or(f64::NAN))
    }
}

fn scalar_value(text: Option<&str>, typed: Typed) -> Value {
    match typed {
        Typed::Str => Value::String(text.unwrap_or_default().to_owned()),
        Typed::Null => Value::Null,
        Typed::Bool(b) => Value::Bool(b),
        Typed::Int(i) => Value::Number(Number::from_i64(i)),
        Typed::UInt(u) => Value::Number(Number::from_u64(u)),
        Typed::Float(f) => Value::Number(Number::from_f64(f)),
    }
}

/// One source node being converted to a `Value`.
struct Walk {
    id: usize,
    next: usize,
    values: Vec<Value>,
}

/// The `at`-th child id of a collection or tagged node.
fn child(node: &SNode<'_>, at: usize) -> Option<usize> {
    match node {
        SNode::Seq(items) => items.get(at).copied(),
        SNode::Map(entries) => {
            let (key, value) = entries.get(at / 2)?;
            Some(if at.is_multiple_of(2) { *key } else { *value })
        }
        SNode::Tagged { inner, .. } => (at == 0).then_some(*inner),
        SNode::Scalar { .. } => None,
    }
}

/// A finished scalar value, or a walk for a node that has children.
fn open(src: &Source<'_>, id: usize) -> Option<Result<Value, Walk>> {
    Some(match src.node(id)? {
        SNode::Scalar { text, typed } => Ok(scalar_value(text.as_deref(), *typed)),
        _ => Err(Walk {
            id,
            next: 0,
            values: Vec::new(),
        }),
    })
}

/// The `Value` of the source node `root`, or `None` for a dangling id.
///
/// Iterative; aliases expand by copying, which the composer's node budget has
/// already accepted.
pub(crate) fn node_value(src: &Source<'_>, root: usize) -> Option<Value> {
    let mut stack: Vec<Walk> = Vec::new();
    match open(src, root)? {
        Ok(value) => return Some(value),
        Err(walk) => stack.push(walk),
    }
    loop {
        let top = stack.last_mut()?;
        if let Some(next) = child(src.node(top.id)?, top.next) {
            top.next = top.next.saturating_add(1);
            match open(src, next)? {
                Ok(value) => top.values.push(value),
                Err(walk) => stack.push(walk),
            }
            continue;
        }
        let walk = stack.pop()?;
        let value = match src.node(walk.id)? {
            SNode::Seq(_) => Value::Sequence(walk.values),
            SNode::Map(_) => {
                let mut map = Mapping::with_capacity(walk.values.len() / 2);
                let mut values = walk.values.into_iter();
                while let (Some(key), Some(value)) = (values.next(), values.next()) {
                    map.insert(key, value);
                }
                Value::Mapping(map)
            }
            SNode::Tagged { tag, .. } => {
                let inner = walk.values.into_iter().next()?;
                Value::Tagged(Box::new(Tagged::new(Tag::new(tag.as_ref()), inner)))
            }
            SNode::Scalar { .. } => return None,
        };
        match stack.last_mut() {
            Some(parent) => parent.values.push(value),
            None => return Some(value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::error::SemanticKind;
    use crate::yaml::options::{DuplicateKeys, Options};
    use crate::yaml::stream::Stream;

    /// The source, the tree's node count and the composer's value of the first
    /// document, or `None` when both fail with the same error.
    fn built(
        text: &str,
        options: &Options,
    ) -> Option<(Source<'static>, usize, Result<Value, YamlError>)> {
        let stream = Stream::parse(text, options).ok()?;
        let document = stream.documents().next()?;
        let tree = document.tree().ok()?;
        let env = Env {
            text: stream.text(),
            options,
            produced: tree.produced,
        };
        let expected = document.value();
        match (build(&tree, &env), expected) {
            (Ok(source), expected) => Some((source.into_owned(), tree.nodes.len(), expected)),
            (Err(DeError::Yaml(error)), Err(expected)) => {
                assert_eq!(error, expected, "{text}");
                None
            }
            (Err(_), _) => panic!("build failed where the composer did not: {text}"),
        }
    }

    fn same(text: &str) {
        same_with(text, &Options::new());
    }

    /// Key values built for `width` keys merged into `merges` mappings; the
    /// keys are plain scalars, or one-item flow sequences when `complex`.
    fn key_values(width: usize, merges: usize, complex: bool) -> usize {
        let mut text = String::from("b: &b {");
        for i in 0..width {
            if complex {
                text.push_str(&format!("[k{i}]: {i}, "));
            } else {
                text.push_str(&format!("k{i}: {i}, "));
            }
        }
        text.push('}');
        text.push(char::from(10));
        for j in 0..merges {
            text.push_str(&format!("m{j}: {{<<: *b, own: {j}}}"));
            text.push(char::from(10));
        }
        KEY_VALUES.with(|count| count.set(0));
        assert!(built(&text, &Options::new()).is_some());
        KEY_VALUES.with(std::cell::Cell::get)
    }

    #[test]
    fn scalar_keys_build_no_key_values() {
        // A scalar key is compared through a view of the arena's text.
        assert_eq!(key_values(50, 20, false), 0);
        assert_eq!(key_values(200, 80, false), 0);
    }

    #[test]
    fn key_identity_is_built_once_per_complex_key_node() {
        // A collection key gets its value once, however often a merge looks
        // it up: the count is the number of such key nodes, not keys times
        // merges.
        assert_eq!(key_values(50, 20, true), 50);
        assert_eq!(key_values(200, 20, true), 200);
        assert_eq!(key_values(50, 80, true), 50);
    }

    fn same_with(text: &str, options: &Options) {
        let (source, _, expected) =
            built(text, options).unwrap_or_else(|| panic!("no source for {text}"));
        let value = node_value(&source, source.root()).expect("value");
        assert_eq!(Ok(value), expected, "{text}");
    }

    fn same_error(text: &str, options: &Options) {
        let stream = Stream::parse(text, options).expect("parses");
        let document = stream.documents().next().expect("document");
        let tree = document.tree().expect("tree");
        let env = Env {
            text: stream.text(),
            options,
            produced: tree.produced,
        };
        let expected = document.value().expect_err("composer fails");
        assert_eq!(
            build(&tree, &env).expect_err("build fails"),
            DeError::Yaml(expected),
            "{text}"
        );
    }

    #[test]
    fn plain_documents_equal_the_composer() {
        for text in [
            "a: 1\n",
            "[]\n",
            "{}\n",
            "~\n",
            "a:\n",
            "a: [1, 2.5, true, null, \"x\", 'y']\n",
            "a: 1.10\nb: 0x1F\nc: .inf\nd: -.inf\ne: .nan\n",
            "a: 18446744073709551615\n",
            "- a\n- - b\n  - c\n- {d: e}\n",
            "key: |\n  lit\n  eral\nother: >\n  fol\n  ded\n",
            "? [a, b]\n: 1\n? {c: d}\n: 2\n",
            "? ~\n: 1\n",
            "1: a\n1.0: b\ntrue: c\n\"1\": d\n",
            "a: &x 1\nb: *x\n",
            "a: &x [1, 2]\nb: *x\nc: [*x, *x]\n",
            "&k a: 1\nb: *k\n",
            "- !foo bar\n- !foo {x: 1}\n- !foo [1]\n",
            "a: !!str 5\nb: !!int '5'\nc: !!float 1\nd: !!null ''\n",
            "!local\n",
            "a: !x\n  b: !y c\n",
            "- !!str\n- !!bool true\n",
        ] {
            same(text);
        }
    }

    #[test]
    fn merges_equal_the_composer() {
        for text in [
            "a: &b {x: 1, y: 2}\nc:\n  <<: *b\n  z: 3\n",
            "a: &b {x: 1, y: 2}\nc:\n  <<: *b\n  x: 9\n",
            "a: &b {x: 1}\nd: &e {y: 2}\nc:\n  <<: [*b, *e]\n",
            "a: &b {x: 1}\nd: &e {x: 2}\nc:\n  <<: [*b, *e]\n",
            "a: &b {x: 1}\nc: &c\n  <<: *b\n  y: 2\nd:\n  <<: *c\n  z: 3\n",
            "c:\n  <<: {x: 1}\n  y: 2\n",
            "c:\n  y: 2\n  <<: {x: 1, y: 3}\n",
            "c:\n  <<: []\n  y: 2\n",
            "c:\n  <<: [{a: 1}, {b: 2}, {a: 3}]\n",
            "a: &s [{p: 1}, {q: 2}]\nc:\n  <<: *s\n",
            "c:\n  <<: {[k]: 2, m: 3}\n  ? [k]\n  : 1\n",
        ] {
            same(text);
        }
    }

    #[test]
    fn merge_keys_off_make_the_merge_key_ordinary() {
        let off = Options::new().with_merge_keys(false);
        same_with("a: &b {x: 1}\nc:\n  <<: *b\n", &off);
        let last = off.with_duplicate_keys(DuplicateKeys::LastWins);
        same_with("<<: 1\n<<: 2\n", &last);
    }

    #[test]
    fn duplicate_policies_equal_the_composer() {
        let last = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
        for text in [
            "a: 1\nb: 2\na: 3\n",
            "a: 1\na: 2\na: 3\n",
            "? [x]\n: 1\n? [x]\n: 2\n",
            "1: a\n1: b\n",
            "a: 1\n\"a\": 2\n",
            "n: 1\n~: 2\n~: 3\n",
            "a: &b {x: 1}\nc:\n  <<: *b\n  <<: {x: 2}\n",
        ] {
            same_with(text, &last);
        }
        same_with("1: a\n1.0: b\n", &Options::new());
        same_with("a: 1\nb: 2\n", &Options::new());
    }

    #[test]
    fn duplicate_key_error_equals_the_composer() {
        let options = Options::new();
        same_error("a: 1\nb: 2\na: 3\n", &options);
        same_error("x:\n  a: 1\n  a: 2\n", &options);
        same_error("? [x]\n: 1\n? [x]\n: 2\n", &options);
    }

    #[test]
    fn bad_merge_error_equals_the_composer() {
        let options = Options::new();
        same_error("a:\n  <<: 1\n", &options);
        same_error("a:\n  <<: ~\n", &options);
        same_error("a:\n  <<: [1]\n", &options);
        same_error("a:\n  <<: [[{a: 1}]]\n", &options);
        same_error("a:\n  <<: !t {a: 1}\n", &options);
        same_error("a: &b {x: 1}\nc:\n  <<: *b\n  <<: 5\n", &options);
    }

    #[test]
    fn first_error_of_a_mapping_equals_the_composer() {
        let options = Options::new();
        same_error("a:\n  <<: 1\n  b: 1\n  b: 2\n", &options);
        same_error("a:\n  <<: 1\n  <<: 2\n", &options);
    }

    #[test]
    fn reserved_key_follows_source_order_and_precedes_merges() {
        let error = |text: &str| {
            let options = Options::new();
            let stream = Stream::parse(text, &options).expect("parses");
            let document = stream.documents().next().expect("document");
            let tree = document.tree().expect("tree");
            let env = Env {
                text: stream.text(),
                options: &options,
                produced: tree.produced,
            };
            build(&tree, &env).expect_err("fails")
        };
        // An earlier reserved key wins over a later repeated key.
        let kind = error("$pawells-yaml::tagged: 1\na: 1\na: 2\n").kind();
        assert_eq!(kind, Some(DataKind::ReservedKey));
        // A reserved key wins over a bad merge, wherever the merge is written.
        let kind = error("<<: 1\n$pawells-yaml::tagged: 1\n").kind();
        assert_eq!(kind, Some(DataKind::ReservedKey));
        // An earlier repeated key wins over a later reserved key, and so does
        // any error of a mapping resolved earlier.
        let composer = |text: &str, expected: SemanticKind| {
            assert!(
                matches!(
                    error(text),
                    DeError::Yaml(YamlError::Semantic { kind, .. }) if kind == expected
                ),
                "{text}"
            );
        };
        composer(
            "a: 1\na: 2\n$pawells-yaml::tagged: 1\n",
            SemanticKind::DuplicateKey,
        );
        composer(
            "a: {b: 1, b: 2}\n$pawells-yaml::tagged: 1\n",
            SemanticKind::DuplicateKey,
        );
        composer(
            "a: {<<: 1}\n$pawells-yaml::tagged: 1\n",
            SemanticKind::BadMerge,
        );
        // The reserved key of a mapping resolved earlier wins over the errors
        // of one resolved later, here its host.
        for text in [
            "a: {$pawells-yaml::tagged: 1}\nb: 1\nb: 2\n",
            "a: {$pawells-yaml::tagged: 1}\n<<: 1\n",
        ] {
            assert_eq!(error(text).kind(), Some(DataKind::ReservedKey), "{text}");
        }
    }

    #[test]
    fn last_wins_keeps_the_first_key_for_string_keys() {
        // `1` and `0x1` are one key: the first spelling stays, with the last value.
        let options = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
        let read: BTreeMap<String, String> =
            crate::yaml::serde::entry::from_str_with("1: a\n0x1: b\n", &options).expect("reads");
        assert_eq!(read, BTreeMap::from([("1".to_owned(), "b".to_owned())]));
    }

    #[test]
    fn reserved_key_is_a_data_error() {
        for text in [
            "$pawells-yaml::tagged: 1\n",
            "a:\n  \"$pawells-yaml::tagged\": [x, 1]\n",
            "- {'$pawells-yaml::tagged': 1}\n",
        ] {
            let options = Options::new();
            let stream = Stream::parse(text, &options).expect("parses");
            let document = stream.documents().next().expect("document");
            let tree = document.tree().expect("tree");
            let env = Env {
                text: stream.text(),
                options: &options,
                produced: tree.produced,
            };
            let error = build(&tree, &env).expect_err("reserved");
            assert_eq!(error.kind(), Some(DataKind::ReservedKey), "{text}");
        }
        // Not the exact key: allowed.
        same("$pawells-yaml::tagged2: 1\n$other: 2\n");
    }

    #[test]
    fn tagged_nodes_map_to_tagged_source_nodes() {
        let (source, _, _) = built("!foo bar\n", &Options::new()).expect("source");
        let Some(SNode::Tagged { tag, inner }) = source.node(source.root()) else {
            panic!("root is not tagged");
        };
        assert_eq!(tag, "!foo");
        assert!(matches!(
            source.node(*inner),
            Some(SNode::Scalar { text: Some(t), typed: Typed::Str }) if t == "bar"
        ));
    }

    #[test]
    fn scalar_text_and_type_are_kept() {
        let (source, _, _) = built("v: 1.10\n", &Options::new()).expect("source");
        let Some(SNode::Map(entries)) = source.node(source.root()) else {
            panic!("root is not a mapping");
        };
        let &(_, value) = entries.first().expect("entry");
        assert!(matches!(
            source.node(value),
            Some(SNode::Scalar { text: Some(t), typed: Typed::Float(f) })
                if t == "1.10" && (*f - 1.1).abs() < 1e-12
        ));
    }

    #[test]
    fn aliases_share_source_ids() {
        let (source, _, _) = built("a: &x [1]\nb: *x\n", &Options::new()).expect("source");
        let Some(SNode::Map(entries)) = source.node(source.root()) else {
            panic!("root is not a mapping");
        };
        let ids: Vec<usize> = entries.iter().map(|&(_, v)| v).collect();
        assert_eq!(ids.len(), 2);
        assert_eq!(ids.first(), ids.get(1));
    }

    #[test]
    fn alias_ladder_is_not_expanded() {
        let mut text = String::from("l0: &a0 [x, x, x]\n");
        for level in 1..=9 {
            let prev = level - 1;
            text.push_str(&format!(
                "l{level}: &a{level} [*a{prev}, *a{prev}, *a{prev}]\n"
            ));
        }
        let (source, tree_nodes, expected) = built(&text, &Options::new()).expect("source");
        assert!(
            source.len() <= tree_nodes,
            "{} > {tree_nodes}",
            source.len()
        );
        assert!(expected.is_ok());
    }

    #[test]
    fn scalar_texts_and_tags_are_borrowed_from_the_tree() {
        let options = Options::new();
        let stream = Stream::parse(
            "k: !t v
", &options,
        )
        .expect("parses");
        let document = stream.documents().next().expect("document");
        let tree = document.tree().expect("tree");
        let env = Env {
            text: stream.text(),
            options: &options,
            produced: tree.produced,
        };
        let source = build(&tree, &env).expect("builds");
        let mut texts = 0;
        for id in 0.. {
            match source.node(id) {
                Some(SNode::Scalar { text, .. }) => {
                    assert!(matches!(text, Some(Cow::Borrowed(_))));
                    texts += 1;
                }
                Some(SNode::Tagged { tag, .. }) => {
                    assert!(matches!(tag, Cow::Borrowed("!t")));
                }
                Some(_) => {}
                None => break,
            }
        }
        assert_eq!(texts, 2);
    }

    #[test]
    fn key_identity_equals_the_composer_for_every_key_kind() {
        let last = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
        for text in [
            // Scalars of every type, and the order between them.
            "~: 0\nfalse: 1\ntrue: 2\n-1: 3\n18446744073709551615: 4\n1.5: 5\n.nan: 6\ns: 7\n",
            "1: a\n1.0: b\n\"1\": c\n0x1: d\n",
            // Sequence and mapping keys compare by content.
            "? [a, 1]\n: x\n? [a, 1]\n: y\n? [a, 2]\n: z\n",
            "? {a: 1, b: 2}\n: x\n? {b: 2, a: 1}\n: y\n? {a: 1}\n: z\n",
            "? [[a]]\n: x\n? [[a]]\n: y\n? []\n: z\n",
            // Tagged keys compare by tag and content.
            "!t a: 1\n!t a: 2\n!u a: 3\na: 4\n",
            // Aliased keys are the anchored key.
            "&k [a]: 1\n*k : 2\nb: &s s\n*s : 3\n",
            // Mixed scalars and collections.
            "? [a]\n: 1\na: 2\n? {a: 1}\n: 3\n~: 4\n? [a]\n: 5\n",
        ] {
            same_with(text, &last);
        }
        for text in [
            "? [a, 1]\n: x\n? [a, 1]\n: y\n",
            "? {a: 1, b: 2}\n: x\n? {b: 2, a: 1}\n: y\n",
            "!t a: 1\n!t a: 2\n",
            "&k [a]: 1\n*k : 2\n",
        ] {
            same_error(text, &Options::new());
        }
    }

    #[test]
    fn merged_and_aliased_complex_keys_equal_the_composer() {
        let last = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
        for text in [
            "b: &b {[k]: 1, {m: 1}: 2, s: 3}\nc:\n  <<: *b\n  ? [k]\n  : 9\n",
            "b: &b {[k]: 1}\nd: &d {[k]: 2, [j]: 3}\nc:\n  <<: [*b, *d]\n",
            "b: &b {!t x: 1}\nc:\n  <<: *b\n  !t x: 2\n  !u x: 3\n",
        ] {
            same_with(text, &last);
            same_with(text, &Options::new());
        }
    }

    #[test]
    fn deep_nesting_does_not_recurse() {
        let depth = 60;
        same(&format!("{}1{}\n", "[".repeat(depth), "]".repeat(depth)));
    }
}
