//! Lossless concrete syntax tree.
//!
//! The tree is an arena of nodes and tokens addressed by `u32` ids. Tokens
//! tile the source text without gaps or overlaps (trivia included), and nodes
//! group consecutive tokens. Navigation is through the borrowed views
//! [`NodeRef`] and [`TokenRef`]; every walk is iterative.
//!
//! Invariants, checked by [`Cst::verify`]:
//!
//! - I1: the token texts, in order, concatenate to the source text.
//! - I2: a node's span runs from the start of its first token to the end of
//!   its last token (an empty node is an empty span at its position).
//! - I3: trivia is never dropped; it is a token like any other.
//!
//! The tree depends on neither the scanner nor the parser: they drive a
//! [`TreeBuilder`].

use std::fmt;

use crate::yaml::error::{SyntaxKind, YamlError};
use crate::yaml::span::{LineIndex, Location, Span};

mod builder;
mod kind;
mod nav;

pub use builder::TreeBuilder;
pub use kind::{NodeKind, ScalarStyle, TokenKind};
// `Children` is named by `events.rs`; test crates that compile this module alone do
// not use it.
#[allow(unused_imports)]
pub use nav::Children;
pub use nav::{Element, NodeRef, TokenRef};

/// Identifies a node of one [`Cst`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(u32);

impl NodeId {
    /// Returns the position of the node in creation (pre-)order.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// Identifies a token of one [`Cst`]; ids increase in document order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TokenId(u32);

impl TokenId {
    /// Returns the position of the token in document order.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// A child of a node: a node or a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ElementId {
    Node(NodeId),
    Token(TokenId),
}

/// A byte range stored as `u32` offsets, half the size of a [`Span`].
///
/// A text the builder accepts is at most `u32::MAX` bytes: `Limits` caps
/// `max_bytes` there, and the builder checks every offset it stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RawSpan {
    pub(crate) start: u32,
    pub(crate) end: u32,
}

impl RawSpan {
    /// The span `start..end`, or `None` when an offset exceeds `u32::MAX`.
    pub(crate) fn new(start: usize, end: usize) -> Option<Self> {
        Some(Self {
            start: u32::try_from(start).ok()?,
            end: u32::try_from(end).ok()?,
        })
    }

    /// The span as byte offsets.
    pub(crate) const fn get(self) -> Span {
        Span::new(self.start as usize, self.end as usize)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct NodeData {
    pub(crate) kind: NodeKind,
    pub(crate) parent: Option<NodeId>,
    pub(crate) span: RawSpan,
    /// Range of the tokens below this node, in document order.
    pub(crate) tok_start: u32,
    pub(crate) tok_end: u32,
    pub(crate) first_child: Option<ElementId>,
    pub(crate) last_child: Option<ElementId>,
    pub(crate) next: Option<ElementId>,
}

#[derive(Debug, Clone)]
pub(crate) struct TokenData {
    pub(crate) kind: TokenKind,
    pub(crate) parent: NodeId,
    pub(crate) span: RawSpan,
    pub(crate) next: Option<ElementId>,
}

impl NodeData {
    /// The byte range of the node.
    pub(crate) const fn span(&self) -> Span {
        self.span.get()
    }
}

impl TokenData {
    /// The byte range of the token.
    pub(crate) const fn span(&self) -> Span {
        self.span.get()
    }
}

/// A lossless concrete syntax tree that owns its source text.
///
/// `Debug` shows counts only, never text.
#[derive(Clone)]
pub struct Cst {
    pub(crate) text: String,
    pub(crate) nodes: Vec<NodeData>,
    pub(crate) tokens: Vec<TokenData>,
}

impl fmt::Debug for Cst {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cst")
            .field("bytes", &self.text.len())
            .field("nodes", &self.nodes.len())
            .field("tokens", &self.tokens.len())
            .finish()
    }
}

impl Cst {
    /// Returns the source text, equal to the input the tree was built from.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the number of nodes.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the number of tokens.
    #[must_use]
    pub fn token_count(&self) -> usize {
        self.tokens.len()
    }

    /// Returns the root node, or `None` for a tree that was never finished
    /// properly (a finished tree always has one).
    #[must_use]
    pub fn root(&self) -> Option<NodeRef<'_>> {
        self.node(NodeId(0))
    }

    /// Returns a view of the node `id`, or `None` when it is not part of this
    /// tree.
    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<NodeRef<'_>> {
        let data = self.nodes.get(id.index())?;
        Some(NodeRef::new(self, id, data))
    }

    /// Returns a view of the token `id`, or `None` when it is not part of this
    /// tree.
    #[must_use]
    pub fn token(&self, id: TokenId) -> Option<TokenRef<'_>> {
        let data = self.tokens.get(id.index())?;
        Some(TokenRef::new(self, id, data))
    }

    /// Returns every token in document order.
    #[cfg(test)]
    pub fn tokens(&self) -> impl Iterator<Item = TokenRef<'_>> {
        self.tokens.iter().enumerate().filter_map(|(index, data)| {
            let id = TokenId(u32::try_from(index).ok()?);
            Some(TokenRef::new(self, id, data))
        })
    }

    /// Concatenates the token texts in order. By invariant I1 the result equals
    /// [`Cst::text`].
    #[must_use]
    #[cfg(test)]
    pub fn concat_tokens(&self) -> String {
        let mut out = String::with_capacity(self.text.len());
        for token in self.tokens() {
            out.push_str(token.text());
        }
        out
    }

    /// Checks the invariants I1 to I3 and the consistency of the links.
    ///
    /// The check is linear and iterative. A finished [`TreeBuilder`] product
    /// always passes; the check guards hand-assembled or corrupted trees.
    ///
    /// # Errors
    ///
    /// Returns a [`SyntaxKind::Internal`] error located at the offending
    /// offset when an invariant does not hold.
    #[cfg(test)]
    pub fn verify(&self) -> Result<(), YamlError> {
        let fail = |offset: usize| self.internal_at(offset);
        let Some(root) = self.nodes.first() else {
            return Err(fail(0));
        };
        if root.parent.is_some()
            || root.tok_start != 0
            || usize::try_from(root.tok_end).ok() != Some(self.tokens.len())
            || root.span() != Span::new(0, self.text.len())
        {
            return Err(fail(0));
        }
        let mut seen_nodes = 1usize;
        let mut seen_tokens = 0usize;
        for (index, node) in self.nodes.iter().enumerate() {
            let id = NodeId(u32::try_from(index).map_err(|_| fail(node.span().start))?);
            let (tok_start, tok_end) = (node.tok_start as usize, node.tok_end as usize);
            if tok_start > tok_end || tok_end > self.tokens.len() {
                return Err(fail(node.span().start));
            }
            if node.span().end < node.span().start
                || self.text.get(node.span().start..node.span().end).is_none()
            {
                return Err(fail(node.span().start));
            }
            // I2: the span is the span of the first to the last token.
            if tok_start < tok_end {
                let first = self.tokens.get(tok_start).map(|t| t.span().start);
                let last = tok_end
                    .checked_sub(1)
                    .and_then(|i| self.tokens.get(i))
                    .map(|t| t.span().end);
                if first != Some(node.span().start) || last != Some(node.span().end) {
                    return Err(fail(node.span().start));
                }
            } else if node.span().start != node.span().end {
                return Err(fail(node.span().start));
            }
            // The children tile the token range and the byte range.
            let mut cursor_tok = tok_start;
            let mut cursor_byte = node.span().start;
            let mut child = node.first_child;
            let mut last_seen = None;
            let mut steps = 0usize;
            while let Some(element) = child {
                steps = steps.saturating_add(1);
                if steps > self.nodes.len().saturating_add(self.tokens.len()) {
                    return Err(fail(cursor_byte));
                }
                last_seen = Some(element);
                match element {
                    ElementId::Token(token_id) => {
                        let Some(token) = self.tokens.get(token_id.index()) else {
                            return Err(fail(cursor_byte));
                        };
                        if token_id.index() != cursor_tok
                            || token.parent != id
                            || token.span().start != cursor_byte
                            || token.span().end < token.span().start
                            || self
                                .text
                                .get(token.span().start..token.span().end)
                                .is_none()
                        {
                            return Err(fail(cursor_byte));
                        }
                        cursor_tok = cursor_tok.saturating_add(1);
                        cursor_byte = token.span().end;
                        seen_tokens = seen_tokens.saturating_add(1);
                        child = token.next;
                    }
                    ElementId::Node(child_id) => {
                        let Some(inner) = self.nodes.get(child_id.index()) else {
                            return Err(fail(cursor_byte));
                        };
                        if inner.parent != Some(id)
                            || inner.tok_start as usize != cursor_tok
                            || inner.span().start != cursor_byte
                        {
                            return Err(fail(cursor_byte));
                        }
                        cursor_tok = inner.tok_end as usize;
                        cursor_byte = inner.span().end;
                        seen_nodes = seen_nodes.saturating_add(1);
                        child = inner.next;
                    }
                }
            }
            if node.last_child != last_seen
                || cursor_tok != tok_end
                || cursor_byte != node.span().end
            {
                return Err(fail(cursor_byte));
            }
        }
        // Every node and token is reachable from the root exactly once.
        if seen_nodes != self.nodes.len() || seen_tokens != self.tokens.len() {
            return Err(fail(0));
        }
        Ok(())
    }

    /// Builds the internal-invariant error located at `offset`.
    pub(crate) fn internal_at(&self, offset: usize) -> YamlError {
        internal_error(&self.text, offset)
    }

    pub(crate) fn node_data(&self, id: NodeId) -> Option<&NodeData> {
        self.nodes.get(id.index())
    }

    pub(crate) fn element_next(&self, element: ElementId) -> Option<ElementId> {
        match element {
            ElementId::Node(id) => self.nodes.get(id.index())?.next,
            ElementId::Token(id) => self.tokens.get(id.index())?.next,
        }
    }

    pub(crate) fn element_parent(&self, element: ElementId) -> Option<NodeId> {
        match element {
            ElementId::Node(id) => self.nodes.get(id.index())?.parent,
            ElementId::Token(id) => Some(self.tokens.get(id.index())?.parent),
        }
    }

    pub(crate) fn element(&self, element: ElementId) -> Option<Element<'_>> {
        match element {
            ElementId::Node(id) => self.node(id).map(Element::Node),
            ElementId::Token(id) => self.token(id).map(Element::Token),
        }
    }
}

/// Builds a [`SyntaxKind::Internal`] error at `offset` of `text`.
pub(crate) fn internal_error(text: &str, offset: usize) -> YamlError {
    YamlError::Syntax {
        kind: SyntaxKind::Internal,
        at: locate(text, offset),
    }
}

/// Returns the location of the empty span at `offset` of `text`.
pub(crate) fn locate(text: &str, offset: usize) -> Location {
    let offset = offset.min(text.len());
    LineIndex::new(text).locate(text, Span::new(offset, offset))
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn records_store_u32_offsets() {
        // The memory multiplier documented at `Limits::DEFAULT_MAX_BYTES`
        // rests on these sizes.
        assert_eq!(std::mem::size_of::<RawSpan>(), 8);
        assert!(
            std::mem::size_of::<TokenData>() <= 24,
            "{}",
            std::mem::size_of::<TokenData>()
        );
        assert!(
            std::mem::size_of::<NodeData>() <= 52,
            "{}",
            std::mem::size_of::<NodeData>()
        );
    }

    #[test]
    fn spans_past_u32_are_refused() {
        assert_eq!(
            RawSpan::new(0, usize::try_from(u32::MAX).unwrap_or(usize::MAX))
                .map(RawSpan::get)
                .map(|s| s.end),
            usize::try_from(u32::MAX).ok()
        );
        #[cfg(target_pointer_width = "64")]
        assert!(RawSpan::new(0, 1 << 32).is_none());
    }
}
