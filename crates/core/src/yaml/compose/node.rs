//! Composer: the internal node tree and its projection to `Value`.
//!
//! A [`Tree`] is an arena of [`Node`]s built from one document of the CST.
//! A scalar keeps its decoded text; an alias is a node that refers to the
//! anchored node, so an expansion costs nothing until [`Tree::into_value`]
//! copies it, and by then the budget has already accepted its size. The
//! projection consumes the tree: it moves the text, value and tag of every
//! node no alias names and copies only those of alias targets. The rules are
//! in `docs/spec-compose.md`.

use std::collections::BTreeMap;
use std::fmt;

use crate::yaml::error::{SemanticKind, SyntaxKind, YamlError};
use crate::yaml::options::Options;
use crate::yaml::span::{LineIndex, Location, Span};
use crate::yaml::value::{Mapping, Tag, Tagged, Value};

use super::merge;

/// What a node holds.
pub(crate) enum NodeData {
    /// A scalar: the decoded text and, for a non-string scalar, its value. A
    /// string scalar has `value: None` and is the text.
    Scalar {
        /// The decoded text.
        text: String,
        /// The value of null, boolean and number scalars.
        value: Option<Value>,
    },
    /// A sequence: the ids of the items.
    Sequence(Vec<usize>),
    /// A mapping: the ids of key and value, alternating.
    Mapping(Vec<usize>),
    /// An alias: the id of the anchored node.
    Alias(usize),
}

/// One node of the arena.
pub(crate) struct Node {
    /// What the node holds.
    pub(crate) data: NodeData,
    /// Where the node is written (an alias: where the alias is written).
    pub(crate) span: Span,
    /// The resolved tag, when the node has one.
    pub(crate) tag: Option<String>,
    /// Whether the projection wraps the value in `Value::Tagged`.
    pub(crate) wrap: bool,
    /// Whether the node is a plain `<<` scalar (a merge key when it is a key).
    pub(crate) merge_key: bool,
    /// Number of nodes the node expands to; 0 while the node is open.
    pub(crate) size: usize,
    /// Collection levels of the expanded node; 0 for a scalar.
    pub(crate) height: usize,
    /// Scalar bytes of the expanded node.
    pub(crate) bytes: usize,
}

/// The nodes of one composed document.
///
/// `Debug` shows counts only.
pub(crate) struct Tree {
    pub(crate) nodes: Vec<Node>,
    pub(crate) root: usize,
    /// Nodes counted by the budget once the document was built: the nodes
    /// the document expands to, plus those of the earlier documents when the
    /// budget spans a stream.
    pub(crate) produced: usize,
}

impl fmt::Debug for Tree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tree")
            .field("nodes", &self.nodes.len())
            .field("produced", &self.produced)
            .finish()
    }
}

/// What the projection and the entry rules need besides the tree.
///
/// `Debug` shows lengths and counts only, never the source text.
#[derive(Clone, Copy)]
pub(crate) struct Env<'a> {
    /// The source text, for locations.
    pub(crate) text: &'a str,
    /// The options of the composition.
    pub(crate) options: &'a Options,
    /// Number of nodes the document expands to (the budget used so far).
    pub(crate) produced: usize,
}

impl fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Env")
            .field("text_len", &self.text.len())
            .field("produced", &self.produced)
            .finish_non_exhaustive()
    }
}

impl Env<'_> {
    /// Returns the location of `span`.
    pub(crate) fn location(&self, span: Span) -> Location {
        let span = Span::new(
            span.start.min(self.text.len()),
            span.end.min(self.text.len()),
        );
        LineIndex::new(self.text).locate(self.text, span)
    }

    /// Builds a semantic error at `span`.
    pub(crate) fn semantic(&self, kind: SemanticKind, span: Span) -> YamlError {
        YamlError::Semantic {
            kind,
            at: self.location(span),
        }
    }

    /// The error for a corrupt tree.
    pub(super) fn internal(&self) -> YamlError {
        YamlError::Syntax {
            kind: SyntaxKind::Internal,
            at: self.location(Span::new(0, 0)),
        }
    }
}

enum Entered {
    Leaf(Value),
    Open(Frame),
}

struct Frame {
    id: usize,
    next: usize,
    values: Vec<Value>,
}

impl Tree {
    /// Follows an alias to the node it names.
    fn deref(&self, mut id: usize) -> Option<usize> {
        loop {
            match &self.nodes.get(id)?.data {
                NodeData::Alias(target) => {
                    // Targets are older than their aliases; anything else is a
                    // corrupt tree, not an infinite loop.
                    if *target >= id {
                        return None;
                    }
                    id = *target;
                }
                _ => return Some(id),
            }
        }
    }

    fn wrap(tag: Option<String>, wrap: bool, value: Value) -> Value {
        match (tag, wrap) {
            (Some(tag), true) => Value::Tagged(Box::new(Tagged::new(Tag::new(tag), value))),
            _ => value,
        }
    }

    /// Marks the nodes that an alias names (after following alias chains):
    /// their payloads are copied, the others are moved.
    fn alias_targets(&self) -> Vec<bool> {
        let mut targets = vec![false; self.nodes.len()];
        for node in &self.nodes {
            if let NodeData::Alias(target) = node.data
                && let Some(slot) = self.deref(target).and_then(|id| targets.get_mut(id))
            {
                *slot = true;
            }
        }
        targets
    }

    /// Enters node `id`: a scalar becomes its value at once, a collection
    /// opens a frame. The scalar of an alias target is copied, any other is
    /// moved out of the tree; a collection an alias names is taken from
    /// `done` once projected.
    fn enter(
        &mut self,
        id: usize,
        done: &BTreeMap<usize, Value>,
        targets: &[bool],
    ) -> Option<Entered> {
        #[cfg(test)]
        ENTERED.with(|count| count.set(count.get().saturating_add(1)));
        let id = self.deref(id)?;
        if let Some(value) = done.get(&id) {
            return Some(Entered::Leaf(value.clone()));
        }
        let shared = targets.get(id).copied().unwrap_or(false);
        let node = self.nodes.get_mut(id)?;
        Some(match &mut node.data {
            NodeData::Scalar { text, value } => {
                let (value, tag) = if shared {
                    #[cfg(test)]
                    COPIED.with(|count| count.set(count.get().saturating_add(1)));
                    let value = value.clone().unwrap_or_else(|| Value::String(text.clone()));
                    (value, node.tag.clone())
                } else {
                    let value = value
                        .take()
                        .unwrap_or_else(|| Value::String(std::mem::take(text)));
                    (value, node.tag.take())
                };
                Entered::Leaf(Self::wrap(tag, node.wrap, value))
            }
            NodeData::Sequence(children) | NodeData::Mapping(children) => Entered::Open(Frame {
                id,
                next: 0,
                values: Vec::with_capacity(children.len()),
            }),
            NodeData::Alias(_) => return None,
        })
    }

    /// Projects the tree to a [`Value`], consuming it.
    ///
    /// The walk is iterative. The composer has already checked that the
    /// expansion fits the node budget and the depth limit, so no copy is made
    /// for an expansion that would not fit. The text, value and tag of a node
    /// that no alias names are moved into the result. A scalar that an alias
    /// names is copied at each use. A collection that an alias names is
    /// projected once; that value is kept and every alias to it clones it.
    ///
    /// # Errors
    ///
    /// `Semantic(DuplicateKey)` for a repeated key under
    /// `DuplicateKeys::Error` and `Semantic(BadMerge)` (both from
    /// [`merge::resolve`]), and an `Internal` syntax error for a corrupt tree.
    pub(crate) fn into_value(mut self, env: &Env<'_>) -> Result<Value, YamlError> {
        let targets = self.alias_targets();
        let mut done: BTreeMap<usize, Value> = BTreeMap::new();
        let mut stack: Vec<Frame> = Vec::new();
        match self
            .enter(self.root, &done, &targets)
            .ok_or_else(|| env.internal())?
        {
            Entered::Leaf(value) => return Ok(value),
            Entered::Open(frame) => stack.push(frame),
        }
        loop {
            let Some(top) = stack.last_mut() else {
                return Err(env.internal());
            };
            let child = match self.nodes.get(top.id).map(|node| &node.data) {
                Some(NodeData::Sequence(children) | NodeData::Mapping(children)) => {
                    children.get(top.next).copied()
                }
                _ => return Err(env.internal()),
            };
            if let Some(child) = child {
                top.next = top.next.saturating_add(1);
                match self
                    .enter(child, &done, &targets)
                    .ok_or_else(|| env.internal())?
                {
                    Entered::Leaf(value) => top.values.push(value),
                    Entered::Open(frame) => stack.push(frame),
                }
                continue;
            }
            let Some(frame) = stack.pop() else {
                return Err(env.internal());
            };
            let id = frame.id;
            let value = self.finish(frame, env)?;
            if targets.get(id).copied().unwrap_or(false) {
                done.insert(id, value.clone());
            }
            match stack.last_mut() {
                Some(parent) => parent.values.push(value),
                None => return Ok(value),
            }
        }
    }

    /// Builds the value of a collection from its projected children. Each
    /// collection is finished once (an alias to it reads `done`), so its tag
    /// is moved.
    fn finish(&mut self, frame: Frame, env: &Env<'_>) -> Result<Value, YamlError> {
        let node = self.nodes.get_mut(frame.id).ok_or_else(|| env.internal())?;
        let (tag, wrap) = (node.tag.take(), node.wrap);
        let node = self.nodes.get(frame.id).ok_or_else(|| env.internal())?;
        let value = match &node.data {
            NodeData::Sequence(_) => Value::Sequence(frame.values),
            NodeData::Mapping(children) => self.mapping(children, frame.values, env)?,
            NodeData::Scalar { .. } | NodeData::Alias(_) => return Err(env.internal()),
        };
        Ok(Self::wrap(tag, wrap, value))
    }

    fn mapping(
        &self,
        children: &[usize],
        values: Vec<Value>,
        env: &Env<'_>,
    ) -> Result<Value, YamlError> {
        let mut map = Mapping::with_capacity(values.len() / 2);
        merge::resolve(&mut map, self, env, children, values)?;
        Ok(Value::Mapping(map))
    }
}

#[cfg(test)]
thread_local! {
    /// Nodes entered by projections on this thread, for the cost tests.
    static ENTERED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Scalars copied (not moved) by projections on this thread.
    static COPIED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::options::Options;

    fn node(data: NodeData) -> Node {
        Node {
            data,
            span: Span::new(0, 0),
            tag: None,
            wrap: false,
            merge_key: false,
            size: 1,
            height: 0,
            bytes: 0,
        }
    }

    fn scalar(text: &str) -> Node {
        node(NodeData::Scalar {
            text: text.to_owned(),
            value: None,
        })
    }

    fn project(nodes: Vec<Node>, root: usize) -> Result<Value, YamlError> {
        let options = Options::new();
        let tree = Tree {
            nodes,
            root,
            produced: 0,
        };
        let env = Env {
            text: "",
            options: &options,
            produced: 0,
        };
        tree.into_value(&env)
    }

    fn is_internal(result: &Result<Value, YamlError>) -> bool {
        matches!(
            result,
            Err(YamlError::Syntax {
                kind: SyntaxKind::Internal,
                ..
            })
        )
    }

    #[test]
    fn a_corrupt_tree_is_an_internal_error() {
        let cases: Vec<(&str, Vec<Node>, usize)> = vec![
            ("root out of range", vec![scalar("a")], 5),
            ("dangling child", vec![node(NodeData::Sequence(vec![7]))], 0),
            (
                "alias to a later node",
                vec![node(NodeData::Alias(1)), scalar("a")],
                0,
            ),
            ("alias to itself", vec![node(NodeData::Alias(0))], 0),
            (
                "mapping with an odd child count",
                vec![node(NodeData::Mapping(vec![1])), scalar("k")],
                0,
            ),
            (
                "mapping key id out of range",
                vec![node(NodeData::Mapping(vec![1, 9])), scalar("k")],
                0,
            ),
        ];
        for (name, nodes, root) in cases {
            assert!(is_internal(&project(nodes, root)), "{name}");
        }
    }

    #[test]
    fn a_well_formed_hand_built_tree_projects() {
        let nodes = vec![
            node(NodeData::Mapping(vec![1, 2, 3, 4])),
            scalar("a"),
            node(NodeData::Sequence(vec![5])),
            scalar("b"),
            node(NodeData::Alias(2)),
            scalar("x"),
        ];
        let value = project(nodes, 0).expect("projects");
        let map = value.as_mapping().expect("mapping");
        assert_eq!(map.get_str("a"), map.get_str("b"));
        assert_eq!(map.len(), 2);
    }

    /// Nodes entered to project `a` anchored with `width` entries and
    /// `aliases` aliases to it.
    fn entered(width: usize, aliases: usize) -> usize {
        let mut text = String::from("a: &a {");
        for i in 0..width {
            text.push_str(&format!("k{i}: [{i}, {i}], "));
        }
        text.push_str("}\nb: [");
        for _ in 0..aliases {
            text.push_str("*a, ");
        }
        text.push_str("]\n");
        ENTERED.with(|count| count.set(0));
        let options = Options::new();
        let cst = crate::yaml::parser::parse_stream(&text, options.limits()).expect("parses");
        let values = crate::yaml::compose::compose_stream(cst, &options).expect("composes");
        assert!(values.first().and_then(Value::as_mapping).is_some());
        ENTERED.with(std::cell::Cell::get)
    }

    #[test]
    fn aliases_to_one_collection_project_it_once() {
        // Without the kept value each alias would walk the 1 + 3 * 40 nodes
        // of the target again; with it an alias enters one node.
        let small = entered(40, 50);
        let large = entered(40, 200);
        assert!(large - small <= 150 * 2, "{small} -> {large}");
        // Growth in the target is paid once, not once per alias.
        let wide = entered(160, 200);
        assert!(wide - large <= 120 * 3 * 2, "{large} -> {wide}");
    }

    fn tagged(tag: &str, value: Value) -> Value {
        Value::Tagged(Box::new(Tagged::new(Tag::new(tag), value)))
    }

    fn map(entries: Vec<(&str, Value)>) -> Value {
        Value::Mapping(
            entries
                .into_iter()
                .map(|(key, value)| (Value::from(key), value))
                .collect(),
        )
    }

    /// Composes `text` and returns the value and the scalars copied.
    fn compose_counting(text: &str) -> (Value, usize) {
        COPIED.with(|count| count.set(0));
        let options = Options::new();
        let cst = crate::yaml::parser::parse_stream(text, options.limits()).expect("parses");
        let mut values = crate::yaml::compose::compose_stream(cst, &options).expect("composes");
        assert_eq!(values.len(), 1);
        (values.remove(0), COPIED.with(std::cell::Cell::get))
    }

    #[test]
    fn anchors_with_several_aliases_project_every_copy() {
        let text = "s: &s text
t: &t !x tagged
q: &q [1, !y two]
m: &m {k: v, n: !z 3}
uses: [*s, *t, *q, *m, *s, *t, *q, *m]
merged: {<<: *m, own: 1}
merged_twice: {<<: [*m, *m], k: w}
";
        let (value, copied) = compose_counting(text);
        let q = Value::Sequence(vec![Value::from(1_i64), tagged("!y", Value::from("two"))]);
        let m = map(vec![
            ("k", Value::from("v")),
            ("n", tagged("!z", Value::from("3"))),
        ]);
        let s = Value::from("text");
        let t = tagged("!x", Value::from("tagged"));
        let expected = map(vec![
            ("s", s.clone()),
            ("t", t.clone()),
            ("q", q.clone()),
            ("m", m.clone()),
            (
                "uses",
                Value::Sequence(vec![s.clone(), t.clone(), q.clone(), m.clone(), s, t, q, m]),
            ),
            (
                "merged",
                map(vec![
                    ("own", Value::from(1_i64)),
                    ("k", Value::from("v")),
                    ("n", tagged("!z", Value::from("3"))),
                ]),
            ),
            (
                "merged_twice",
                map(vec![
                    ("k", Value::from("w")),
                    ("n", tagged("!z", Value::from("3"))),
                ]),
            ),
        ]);
        assert_eq!(value, expected);
        // Only the two aliased scalars are copied, at their anchor and at each
        // of their two aliases; collections an alias names are cloned whole.
        assert_eq!(copied, 6);
    }

    #[test]
    fn unaliased_nodes_are_moved_with_their_tags() {
        let text = "a: !x one
b: !!str 2
c: !y [!z 3, plain]
d: !w {k: !v 4}
";
        let (value, copied) = compose_counting(text);
        let expected = map(vec![
            ("a", tagged("!x", Value::from("one"))),
            ("b", Value::from("2")),
            (
                "c",
                tagged(
                    "!y",
                    Value::Sequence(vec![tagged("!z", Value::from("3")), Value::from("plain")]),
                ),
            ),
            (
                "d",
                tagged("!w", map(vec![("k", tagged("!v", Value::from("4")))])),
            ),
        ]);
        assert_eq!(value, expected);
        assert_eq!(copied, 0);
    }

    #[test]
    fn env_debug_omits_text() {
        let options = Options::default();
        let env = Env {
            text: "SENTINEL: value",
            options: &options,
            produced: 0,
        };
        let shown = format!("{env:?}");
        assert!(!shown.contains("SENTINEL"), "{shown}");
    }
}
