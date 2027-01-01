//! Incremental construction of a [`Cst`].

use crate::yaml::error::{LimitKind, YamlError};
use crate::yaml::limits::Limits;
use crate::yaml::span::Span;

use super::{
    Cst, ElementId, NodeData, NodeId, NodeKind, RawSpan, TokenData, TokenId, TokenKind,
    internal_error, locate,
};

/// Bytes of text per token reserved by [`TreeBuilder::new`].
const TOKEN_RESERVE_BYTES: usize = 16;

/// Builds a [`Cst`] from `start_node`, `token` and `finish_node` calls in
/// document order.
///
/// Tokens must be contiguous: each token starts where the previous one ended
/// (the first at offset 0), and the last one ends at the end of the text. A
/// gap or an overlap is a `SyntaxKind::Internal` error. The builder holds
/// the source text, so the finished tree owns it.
pub struct TreeBuilder {
    text: String,
    max_depth: usize,
    nodes: Vec<NodeData>,
    tokens: Vec<TokenData>,
    open: Vec<NodeId>,
    collection_depth: usize,
    cursor: usize,
}

impl core::fmt::Debug for TreeBuilder {
    /// Shows counts and the cursor only, never the source text.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TreeBuilder")
            .field("bytes", &self.text.len())
            .field("nodes", &self.nodes.len())
            .field("tokens", &self.tokens.len())
            .field("open", &self.open.len())
            .field("cursor", &self.cursor)
            .finish()
    }
}

impl TreeBuilder {
    /// Creates a builder for `text`. Collection nodes nest at most
    /// `limits.max_depth()` levels.
    ///
    /// Room for one token per `TOKEN_RESERVE_BYTES` bytes of text is
    /// reserved up front; block-style configuration text has about one per 10
    /// bytes, so the reservation rarely exceeds what the text needs.
    #[must_use]
    pub fn new(text: String, limits: &Limits) -> Self {
        let tokens = Vec::with_capacity(text.len() / TOKEN_RESERVE_BYTES);
        Self {
            text,
            max_depth: limits.max_depth(),
            nodes: Vec::new(),
            tokens,
            open: Vec::new(),
            collection_depth: 0,
            cursor: 0,
        }
    }

    /// Returns the offset where the next token must start.
    #[must_use]
    pub const fn cursor(&self) -> usize {
        self.cursor
    }

    /// Returns the number of nodes currently open.
    #[must_use]
    #[allow(
        dead_code,
        reason = "only tests/yaml_cst.rs calls it; that test compiles this module by #[path]"
    )]
    pub fn open_nodes(&self) -> usize {
        self.open.len()
    }

    fn internal(&self) -> YamlError {
        internal_error(&self.text, self.cursor)
    }

    fn tree_size(&self) -> YamlError {
        YamlError::Limit {
            limit: LimitKind::TreeSize,
            at: locate(&self.text, self.cursor),
        }
    }

    /// Appends `element` as the last child of the open node `parent`.
    fn attach(&mut self, parent: NodeId, element: ElementId) -> Result<(), YamlError> {
        let previous = self
            .nodes
            .get(parent.index())
            .ok_or_else(|| self.internal())?
            .last_child;
        match previous {
            Some(ElementId::Node(id)) => {
                let slot = self
                    .nodes
                    .get_mut(id.index())
                    .ok_or_else(|| internal_error(&self.text, self.cursor))?;
                slot.next = Some(element);
            }
            Some(ElementId::Token(id)) => {
                let slot = self
                    .tokens
                    .get_mut(id.index())
                    .ok_or_else(|| internal_error(&self.text, self.cursor))?;
                slot.next = Some(element);
            }
            None => {
                let slot = self
                    .nodes
                    .get_mut(parent.index())
                    .ok_or_else(|| internal_error(&self.text, self.cursor))?;
                slot.first_child = Some(element);
            }
        }
        let slot = self
            .nodes
            .get_mut(parent.index())
            .ok_or_else(|| internal_error(&self.text, self.cursor))?;
        slot.last_child = Some(element);
        Ok(())
    }

    /// Opens a node of `kind` as the next child of the innermost open node.
    ///
    /// The first call creates the root; once the root is closed no further
    /// node can start.
    ///
    /// # Errors
    ///
    /// A second root, an id overflow ([`LimitKind::TreeSize`]) or a collection
    /// nested deeper than the depth limit ([`LimitKind::Depth`]).
    pub fn start_node(&mut self, kind: NodeKind) -> Result<NodeId, YamlError> {
        if self.open.is_empty() && !self.nodes.is_empty() {
            return Err(self.internal());
        }
        let id = NodeId(u32::try_from(self.nodes.len()).map_err(|_| self.tree_size())?);
        let tok_start = u32::try_from(self.tokens.len()).map_err(|_| self.tree_size())?;
        if kind.is_collection() {
            if self.collection_depth >= self.max_depth {
                return Err(YamlError::Limit {
                    limit: LimitKind::Depth,
                    at: locate(&self.text, self.cursor),
                });
            }
            self.collection_depth = self.collection_depth.saturating_add(1);
        }
        let parent = self.open.last().copied();
        let span = RawSpan::new(self.cursor, self.cursor).ok_or_else(|| self.tree_size())?;
        self.nodes.push(NodeData {
            kind,
            parent,
            span,
            tok_start,
            tok_end: tok_start,
            first_child: None,
            last_child: None,
            next: None,
        });
        if let Some(parent) = parent {
            self.attach(parent, ElementId::Node(id))?;
        }
        self.open.push(id);
        Ok(id)
    }

    /// Appends a token of `kind` covering `span` to the innermost open node.
    ///
    /// # Errors
    ///
    /// No open node, a gap before the token, an overlap, a span past the end of
    /// the text or off a character boundary, or an id overflow.
    pub fn token(&mut self, kind: TokenKind, span: Span) -> Result<TokenId, YamlError> {
        let parent = self.open.last().copied().ok_or_else(|| self.internal())?;
        if span.start != self.cursor
            || span.end < span.start
            || span.end > self.text.len()
            || !self.text.is_char_boundary(span.end)
        {
            return Err(self.internal());
        }
        let id = TokenId(u32::try_from(self.tokens.len()).map_err(|_| self.tree_size())?);
        let stored = RawSpan::new(span.start, span.end).ok_or_else(|| self.tree_size())?;
        self.tokens.push(TokenData {
            kind,
            parent,
            span: stored,
            next: None,
        });
        self.attach(parent, ElementId::Token(id))?;
        self.cursor = span.end;
        Ok(id)
    }

    /// Appends a token of `kind` covering the next `len` bytes.
    ///
    /// # Errors
    ///
    /// As [`TreeBuilder::token`].
    #[cfg(test)]
    pub fn token_len(&mut self, kind: TokenKind, len: usize) -> Result<TokenId, YamlError> {
        let end = self
            .cursor
            .checked_add(len)
            .ok_or_else(|| self.internal())?;
        self.token(kind, Span::new(self.cursor, end))
    }

    /// Closes the innermost open node.
    ///
    /// # Errors
    ///
    /// No open node.
    pub fn finish_node(&mut self) -> Result<NodeId, YamlError> {
        let id = self.open.pop().ok_or_else(|| self.internal())?;
        let tok_end = u32::try_from(self.tokens.len()).map_err(|_| self.tree_size())?;
        let cursor = self.cursor;
        let end = u32::try_from(cursor).map_err(|_| self.tree_size())?;
        let slot = self
            .nodes
            .get_mut(id.index())
            .ok_or_else(|| internal_error(&self.text, cursor))?;
        slot.tok_end = tok_end;
        slot.span.end = end;
        if slot.kind.is_collection() {
            self.collection_depth = self.collection_depth.saturating_sub(1);
        }
        Ok(id)
    }

    /// Finishes the tree.
    ///
    /// # Errors
    ///
    /// A node is still open, no root was created, or the tokens do not reach
    /// the end of the text.
    pub fn finish(self) -> Result<Cst, YamlError> {
        if !self.open.is_empty() || self.nodes.is_empty() || self.cursor != self.text.len() {
            return Err(internal_error(&self.text, self.cursor));
        }
        Ok(Cst {
            text: self.text,
            nodes: self.nodes,
            tokens: self.tokens,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tiny() -> Cst {
        let mut b = TreeBuilder::new("a: b".to_owned(), &Limits::new());
        assert!(b.start_node(NodeKind::Stream).is_ok());
        assert!(b.token_len(TokenKind::Plain, 1).is_ok());
        assert!(b.token_len(TokenKind::ValueIndicator, 1).is_ok());
        assert!(b.token_len(TokenKind::Whitespace, 1).is_ok());
        assert!(b.token_len(TokenKind::Plain, 1).is_ok());
        assert!(b.finish_node().is_ok());
        match b.finish() {
            Ok(cst) => cst,
            Err(_) => unreachable!("tiny tree builds"),
        }
    }

    #[test]
    fn untouched_tree_verifies() {
        assert!(tiny().verify().is_ok());
    }

    #[test]
    fn verify_rejects_each_corruption() {
        let corruptions: [fn(&mut Cst); 8] = [
            |c| {
                if let Some(t) = c.tokens.get_mut(1) {
                    t.span.start = 2;
                }
            },
            |c| {
                if let Some(t) = c.tokens.get_mut(1) {
                    t.span.end = 3;
                }
            },
            |c| {
                if let Some(n) = c.nodes.get_mut(0) {
                    n.span.end = 3;
                }
            },
            |c| {
                if let Some(n) = c.nodes.get_mut(0) {
                    n.tok_end = 3;
                }
            },
            |c| {
                if let Some(t) = c.tokens.get_mut(2) {
                    t.parent = NodeId(7);
                }
            },
            |c| {
                if let Some(t) = c.tokens.get_mut(3) {
                    t.next = Some(ElementId::Token(TokenId(0)));
                }
            },
            |c| {
                if let Some(n) = c.nodes.get_mut(0) {
                    n.last_child = None;
                }
            },
            |c| c.nodes.clear(),
        ];
        for (index, corrupt) in corruptions.iter().enumerate() {
            let mut cst = tiny();
            corrupt(&mut cst);
            assert!(cst.verify().is_err(), "corruption {index} not detected");
        }
    }
}
