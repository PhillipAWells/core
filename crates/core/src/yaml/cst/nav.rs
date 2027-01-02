//! Borrowed views and iterative navigation of a [`Cst`].
//!
//! Comment attachment is a navigation rule, not a tree shape. A node's
//! *leading comments* are the maximal run of comment-only lines directly above
//! the line the node starts on, with no blank line between; the node must be
//! the first thing on its line. Its *trailing comment* is the comment on the
//! same line after its last token. A comment line is a line whose tokens are
//! whitespace and exactly one comment; a line break is one `LineBreak` token.

use std::fmt;

use crate::yaml::span::Span;

use super::{Cst, ElementId, NodeData, NodeId, NodeKind, TokenData, TokenId, TokenKind};

/// A borrowed view of a node.
#[derive(Clone, Copy)]
pub struct NodeRef<'a> {
    cst: &'a Cst,
    id: NodeId,
    data: &'a NodeData,
}

/// A borrowed view of a token.
#[derive(Clone, Copy)]
pub struct TokenRef<'a> {
    cst: &'a Cst,
    id: TokenId,
    data: &'a TokenData,
}

/// A child of a node: a node or a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element<'a> {
    /// A child node.
    Node(NodeRef<'a>),
    /// A child token.
    Token(TokenRef<'a>),
}

impl fmt::Debug for NodeRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeRef")
            .field("id", &self.id)
            .field("kind", &self.data.kind)
            .field("span", &self.data.span())
            .finish()
    }
}

impl fmt::Debug for TokenRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenRef")
            .field("id", &self.id)
            .field("kind", &self.data.kind)
            .field("span", &self.data.span())
            .finish()
    }
}

impl PartialEq for NodeRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.cst, other.cst) && self.id == other.id
    }
}

impl Eq for NodeRef<'_> {}

impl PartialEq for TokenRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.cst, other.cst) && self.id == other.id
    }
}

impl Eq for TokenRef<'_> {}

impl<'a> NodeRef<'a> {
    pub(super) const fn new(cst: &'a Cst, id: NodeId, data: &'a NodeData) -> Self {
        Self { cst, id, data }
    }

    /// Returns the id of the node.
    #[must_use]
    pub const fn id(&self) -> NodeId {
        self.id
    }

    /// Returns the kind of the node.
    #[must_use]
    pub const fn kind(&self) -> NodeKind {
        self.data.kind
    }

    /// Returns the byte span, from the start of the first to the end of the
    /// last token.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.data.span()
    }

    /// Returns the source text of the node.
    #[must_use]
    pub fn text(&self) -> &'a str {
        self.data.span().slice(self.cst.text()).unwrap_or("")
    }

    /// Returns `true` when the node covers no tokens.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.data.tok_start >= self.data.tok_end
    }

    /// Returns the parent node, `None` for the root.
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        self.cst.node(self.data.parent?)
    }

    /// Returns the next sibling element, node or token.
    #[must_use]
    #[allow(
        dead_code,
        reason = "only tests/yaml_cst.rs calls it; that test compiles this module by #[path]"
    )]
    pub fn next_sibling(&self) -> Option<Element<'a>> {
        self.cst.element(self.data.next?)
    }

    /// Iterates the direct children, nodes and tokens, in order.
    #[must_use]
    pub const fn children(&self) -> Children<'a> {
        Children {
            cst: self.cst,
            next: self.data.first_child,
        }
    }

    /// Iterates the direct child nodes.
    pub fn child_nodes(&self) -> impl Iterator<Item = NodeRef<'a>> {
        self.children().filter_map(|element| match element {
            Element::Node(node) => Some(node),
            Element::Token(_) => None,
        })
    }

    /// Iterates the direct child tokens.
    pub fn tokens(&self) -> impl Iterator<Item = TokenRef<'a>> {
        self.children().filter_map(|element| match element {
            Element::Token(token) => Some(token),
            Element::Node(_) => None,
        })
    }

    /// Returns the first token at or below the node, `None` for an empty node.
    #[must_use]
    pub fn first_token(&self) -> Option<TokenRef<'a>> {
        if self.is_empty() {
            return None;
        }
        self.cst.token(TokenId(self.data.tok_start))
    }

    /// Returns the last token at or below the node, `None` for an empty node.
    #[must_use]
    pub fn last_token(&self) -> Option<TokenRef<'a>> {
        if self.is_empty() {
            return None;
        }
        self.cst.token(TokenId(self.data.tok_end.checked_sub(1)?))
    }

    /// Iterates every token at or below the node in document order.
    #[must_use]
    pub const fn descendant_tokens(&self) -> DescendantTokens<'a> {
        DescendantTokens {
            cst: self.cst,
            next: self.data.tok_start,
            end: self.data.tok_end,
        }
    }

    /// Iterates every element below the node (not the node itself) in document
    /// order, parents before their children.
    #[must_use]
    pub const fn descendants(&self) -> Descendants<'a> {
        Descendants {
            cst: self.cst,
            root: self.id,
            next: self.data.first_child,
        }
    }

    /// Iterates the nodes below this one in document order.
    pub fn descendant_nodes(&self) -> impl Iterator<Item = NodeRef<'a>> {
        self.descendants().filter_map(|element| match element {
            Element::Node(node) => Some(node),
            Element::Token(_) => None,
        })
    }

    /// Iterates the ancestors from the parent up to the root.
    #[must_use]
    pub const fn ancestors(&self) -> Ancestors<'a> {
        Ancestors {
            cst: self.cst,
            next: self.data.parent,
        }
    }

    /// Returns the leading comments of the node, topmost first.
    ///
    /// The result is empty when the node is empty, when something other than
    /// whitespace precedes the node on its line, or when no comment line
    /// directly precedes it.
    #[must_use]
    pub fn leading_comments(&self) -> Vec<TokenRef<'a>> {
        match self.first_token() {
            Some(first) => first.leading_comments(),
            None => Vec::new(),
        }
    }

    /// Returns the comment on the same line after the node's last token.
    #[must_use]
    pub fn trailing_comment(&self) -> Option<TokenRef<'a>> {
        let last = self.last_token()?;
        let start = self.data.tok_start as usize;
        // Comments and whitespace at the tail of the node belong to its line.
        let mut anchor = last.id.index();
        while anchor > start
            && self
                .cst
                .tokens
                .get(anchor)
                .is_some_and(|t| matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment))
        {
            anchor = anchor.saturating_sub(1);
        }
        self.cst
            .token(TokenId(u32::try_from(anchor).ok()?))?
            .trailing_comment()
    }
}

impl<'a> TokenRef<'a> {
    pub(super) const fn new(cst: &'a Cst, id: TokenId, data: &'a TokenData) -> Self {
        Self { cst, id, data }
    }

    /// Returns the kind of the token.
    #[must_use]
    pub const fn kind(&self) -> TokenKind {
        self.data.kind
    }

    /// Returns the byte span.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.data.span()
    }

    /// Returns the source text of the token.
    #[must_use]
    pub fn text(&self) -> &'a str {
        self.data.span().slice(self.cst.text()).unwrap_or("")
    }

    /// Returns the node that holds the token.
    #[must_use]
    #[allow(
        dead_code,
        reason = "only tests/yaml_cst.rs calls it; that test compiles this module by #[path]"
    )]
    pub fn parent(&self) -> Option<NodeRef<'a>> {
        self.cst.node(self.data.parent)
    }

    /// Returns the previous token in document order.
    #[must_use]
    #[allow(
        dead_code,
        reason = "only tests/yaml_cst.rs calls it; that test compiles this module by #[path]"
    )]
    pub fn previous(&self) -> Option<Self> {
        self.cst.token(TokenId(self.id.0.checked_sub(1)?))
    }

    /// Returns the next token in document order.
    #[must_use]
    #[allow(
        dead_code,
        reason = "only tests/yaml_cst.rs calls it; that test compiles this module by #[path]"
    )]
    pub fn next(&self) -> Option<Self> {
        self.cst.token(TokenId(self.id.0.checked_add(1)?))
    }

    fn kind_at(&self, index: usize) -> Option<TokenKind> {
        self.cst.tokens.get(index).map(|t| t.kind)
    }

    /// Returns the comment lines directly above the line this token starts,
    /// topmost first, provided the token is the first on its line apart from
    /// whitespace.
    #[must_use]
    pub fn leading_comments(&self) -> Vec<Self> {
        let mut out = Vec::new();
        let mut line_start = self.id.index();
        while line_start > 0 && self.kind_at(line_start - 1) == Some(TokenKind::Whitespace) {
            line_start -= 1;
        }
        if line_start > 0 {
            let before = self.kind_at(line_start - 1);
            let at_file_start = line_start == 1 && before == Some(TokenKind::ByteOrderMark);
            if before != Some(TokenKind::LineBreak) && !at_file_start {
                return out;
            }
        }
        // `line_start` is the first token of the line; look at the line above.
        while let Some(brk) = line_start.checked_sub(1) {
            if self.kind_at(brk) != Some(TokenKind::LineBreak) {
                break;
            }
            let mut comment = None;
            let mut index = brk;
            let first_of_line = loop {
                let Some(previous) = index.checked_sub(1) else {
                    break Some(0);
                };
                index = previous;
                match self.kind_at(index) {
                    Some(TokenKind::Whitespace | TokenKind::ByteOrderMark) => {}
                    Some(TokenKind::Comment) if comment.is_none() => comment = Some(index),
                    Some(TokenKind::LineBreak) => break index.checked_add(1),
                    _ => break None,
                }
            };
            let (Some(found), Some(first)) = (comment, first_of_line) else {
                break;
            };
            let Some(token) = u32::try_from(found)
                .ok()
                .and_then(|i| self.cst.token(TokenId(i)))
            else {
                break;
            };
            out.push(token);
            line_start = first;
        }
        out.reverse();
        out
    }

    /// Returns the comment on the same line after this token, `None` when
    /// something other than whitespace follows, or the token is a line break.
    #[must_use]
    pub fn trailing_comment(&self) -> Option<Self> {
        if self.kind() == TokenKind::LineBreak {
            return None;
        }
        let mut index = self.id.index().checked_add(1)?;
        loop {
            match self.kind_at(index)? {
                TokenKind::Whitespace => index = index.checked_add(1)?,
                TokenKind::Comment => {
                    return self.cst.token(TokenId(u32::try_from(index).ok()?));
                }
                _ => return None,
            }
        }
    }
}

impl<'a> Element<'a> {
    /// Returns the source text of the element.
    #[must_use]
    #[allow(
        dead_code,
        reason = "only tests/yaml_cst.rs calls it; that test compiles this module by #[path]"
    )]
    pub fn text(&self) -> &'a str {
        match self {
            Self::Node(node) => node.text(),
            Self::Token(token) => token.text(),
        }
    }
}

/// Iterator over the direct children of a node.
#[derive(Debug, Clone)]
pub struct Children<'a> {
    cst: &'a Cst,
    next: Option<ElementId>,
}

impl<'a> Iterator for Children<'a> {
    type Item = Element<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let current = self.next?;
        self.next = self.cst.element_next(current);
        self.cst.element(current)
    }
}

/// Iterator over a range of tokens in document order.
#[derive(Debug, Clone)]
pub struct DescendantTokens<'a> {
    cst: &'a Cst,
    next: u32,
    end: u32,
}

impl<'a> Iterator for DescendantTokens<'a> {
    type Item = TokenRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.next >= self.end {
            return None;
        }
        let token = self.cst.token(TokenId(self.next));
        self.next = self.next.saturating_add(1);
        token
    }
}

/// Document-order iterator over the elements below a node.
#[derive(Debug, Clone)]
pub struct Descendants<'a> {
    cst: &'a Cst,
    root: NodeId,
    next: Option<ElementId>,
}

impl Descendants<'_> {
    /// Returns the element after `from` in document order, staying below the
    /// root of the walk.
    fn advance(&self, from: ElementId) -> Option<ElementId> {
        if let ElementId::Node(id) = from
            && let Some(child) = self.cst.node_data(id).and_then(|d| d.first_child)
        {
            return Some(child);
        }
        let mut current = from;
        loop {
            if let Some(sibling) = self.cst.element_next(current) {
                return Some(sibling);
            }
            let parent = self.cst.element_parent(current)?;
            if parent == self.root {
                return None;
            }
            current = ElementId::Node(parent);
        }
    }
}

impl<'a> Iterator for Descendants<'a> {
    type Item = Element<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let current = self.next?;
        self.next = self.advance(current);
        self.cst.element(current)
    }
}

/// Iterator from a node's parent up to the root.
#[derive(Debug, Clone)]
pub struct Ancestors<'a> {
    cst: &'a Cst,
    next: Option<NodeId>,
}

impl<'a> Iterator for Ancestors<'a> {
    type Item = NodeRef<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let node = self.cst.node(self.next?)?;
        self.next = node.data.parent;
        Some(node)
    }
}
