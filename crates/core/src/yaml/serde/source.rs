//! The arena a `NodeDe` reads: resolved nodes with their source text.
//!
//! The arena borrows its texts where it can: the text origin borrows each
//! scalar text and tag from the composed tree, the value origin from the
//! `Value` it reads, so building the arena copies no string.

use std::borrow::Cow;

/// Hard ceiling on container depth in serde code.
pub(crate) const MAX_RECURSION: usize = 256;

/// Hard ceiling on the `Some` and newtype struct wrappers on one path from the
/// root, in both directions. It leaves four wrappers for each of
/// `MAX_RECURSION` levels.
pub(crate) const MAX_WRAPPERS: usize = 4 * MAX_RECURSION;

/// The core-schema type of a scalar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Typed {
    /// A string.
    Str,
    /// Null.
    Null,
    /// A boolean.
    Bool(bool),
    /// A signed integer.
    Int(i64),
    /// An unsigned integer above `i64::MAX`.
    UInt(u64),
    /// A float.
    Float(f64),
}

/// One resolved node; `'v` is the lifetime of the tree or value its texts
/// are borrowed from.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SNode<'v> {
    /// A scalar; `text` is `None` only for value-origin non-strings.
    Scalar {
        /// Decoded source text.
        text: Option<Cow<'v, str>>,
        /// The typed reading.
        typed: Typed,
    },
    /// A sequence of node ids.
    Seq(Vec<usize>),
    /// Resolved entries (merges applied, duplicates resolved) as key and value ids.
    Map(Vec<(usize, usize)>),
    /// A node with a tag the composer keeps.
    Tagged {
        /// The expanded tag.
        tag: Cow<'v, str>,
        /// The tagged node.
        inner: usize,
    },
}

/// An arena of nodes. An alias shares the id of the anchored node.
///
/// `Debug` shows counts only.
pub(crate) struct Source<'v> {
    nodes: Vec<SNode<'v>>,
    root: usize,
}

impl std::fmt::Debug for Source<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Source")
            .field("nodes", &self.nodes.len())
            .field("root", &self.root)
            .finish()
    }
}

impl<'v> Source<'v> {
    /// An empty arena with root id 0.
    pub(crate) const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            root: 0,
        }
    }

    /// Adds a node and returns its id.
    pub(crate) fn push(&mut self, node: SNode<'v>) -> usize {
        let id = self.nodes.len();
        self.nodes.push(node);
        id
    }

    /// Sets the root id.
    pub(crate) fn set_root(&mut self, id: usize) {
        self.root = id;
    }

    /// The root id.
    pub(crate) const fn root(&self) -> usize {
        self.root
    }

    /// The node with `id`, or `None` when out of range.
    pub(crate) fn node(&self, id: usize) -> Option<&SNode<'v>> {
        self.nodes.get(id)
    }

    /// The arena with every text owned, detached from what it borrowed.
    #[cfg(test)]
    pub(crate) fn into_owned(self) -> Source<'static> {
        let own = |text: Cow<'_, str>| Cow::Owned(text.into_owned());
        let nodes = self
            .nodes
            .into_iter()
            .map(|node| match node {
                SNode::Scalar { text, typed } => SNode::Scalar {
                    text: text.map(own),
                    typed,
                },
                SNode::Seq(items) => SNode::Seq(items),
                SNode::Map(entries) => SNode::Map(entries),
                SNode::Tagged { tag, inner } => SNode::Tagged {
                    tag: own(tag),
                    inner,
                },
            })
            .collect();
        Source {
            nodes,
            root: self.root,
        }
    }

    /// The number of nodes.
    #[cfg(test)]
    pub(crate) const fn len(&self) -> usize {
        self.nodes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_returns_sequential_ids_and_node_reads_back() {
        let mut s = Source::new();
        assert_eq!(s.len(), 0);
        let a = s.push(SNode::Scalar {
            text: Some(Cow::Borrowed("x")),
            typed: Typed::Str,
        });
        let b = s.push(SNode::Seq(vec![a]));
        assert_eq!((a, b), (0, 1));
        assert_eq!(s.len(), 2);
        assert_eq!(s.node(b), Some(&SNode::Seq(vec![0])));
    }

    #[test]
    fn root_is_settable() {
        let mut s = Source::new();
        assert_eq!(s.root(), 0);
        let id = s.push(SNode::Map(Vec::new()));
        s.set_root(id);
        assert_eq!(s.root(), id);
    }

    #[test]
    fn out_of_range_node_is_none() {
        let s = Source::new();
        assert!(s.node(0).is_none());
        assert!(s.node(usize::MAX).is_none());
    }

    #[test]
    fn debug_shows_counts_only() {
        let mut s = Source::new();
        s.push(SNode::Scalar {
            text: Some(Cow::Borrowed("secret")),
            typed: Typed::Str,
        });
        assert!(!format!("{s:?}").contains("secret"));
    }
}
