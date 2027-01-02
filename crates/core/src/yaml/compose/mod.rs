//! Composer: the CST of a document to its semantic value.
//!
//! The composer walks one `Document` node of the [`Cst`] and builds a
//! [`Tree`] (scalar text, tags, spans; aliases as references to the anchored
//! node), then projects it to a [`Value`]. Tag handles are expanded under the
//! document's `%TAG` directives, scalars are decoded by the scanner's
//! `decode_*` functions and typed by the core schema (`resolve.rs`), and the
//! node and byte budgets are charged before any alias expansion is copied.
//! Both the build and the projection are iterative. The rules are in
//! `docs/spec-compose.md`.

pub(crate) mod alias;
pub(crate) mod merge;
pub(crate) mod node;
pub(crate) mod resolve;
mod tags;

use crate::yaml::cst::{Cst, Element, NodeKind, NodeRef, ScalarStyle, TokenKind};
use crate::yaml::error::{LimitKind, SemanticKind, SyntaxKind, YamlError};
use crate::yaml::options::Options;
use crate::yaml::scanner::block_scalar::decode_block_scalar;
use crate::yaml::scanner::plain::decode_plain;
use crate::yaml::scanner::quoted::{decode_double_quoted, decode_single_quoted};
use crate::yaml::scanner::token::{Hint, Reason};
use crate::yaml::span::{LineIndex, Location, Span};
use crate::yaml::value::Value;

use alias::{Anchors, Budget};
use node::{Env, Node, NodeData, Tree};
use tags::{Handles, TagError, TypeError, Typed, check_collection, type_scalar};

/// The prefix of the core-schema tags, for code outside the composer.
// Only the emitter calls it, and the integration tests that compile this module
// by `#[path]` leave the emitter out.
#[allow(dead_code)]
pub(crate) const fn core_tag_prefix() -> &'static str {
    tags::CORE_PREFIX
}

/// Composes every document of the stream, in order.
///
/// Every document tree is built first (up to the first build error), then the
/// nodes and tokens of the CST are dropped and the trees are projected in
/// document order, so the CST and the values are never alive together. An
/// error of an earlier projection still comes before a build error of a
/// later document. One [`Budget`] counts the nodes and copied bytes of every
/// document, so `max_nodes` and the copy part of `max_bytes` bound the whole
/// stream (R204).
///
/// # Errors
///
/// The first error of any document: `Semantic` (duplicate key, unknown or
/// recursive alias, tag mismatch, integer out of range, bad merge
/// value), `Limit` (nodes, scalar bytes, depth) or a syntax error from decoding
/// a scalar.
pub(crate) fn compose_stream(cst: Cst, options: &Options) -> Result<Vec<Value>, YamlError> {
    let Some(root) = cst.root() else {
        return Err(cst.internal_at(0));
    };
    let mut trees = Vec::new();
    let mut failed = None;
    let mut budget = Budget::for_limits(options.limits());
    for document in root
        .child_nodes()
        .filter(|node| node.kind() == NodeKind::Document)
    {
        match build_tree_in(&cst, document, options, &mut budget) {
            Ok(tree) => trees.push(tree),
            Err(error) => {
                failed = Some(error);
                break;
            }
        }
    }
    let Cst { text, .. } = cst;
    let mut out = Vec::with_capacity(trees.len());
    for tree in trees {
        let env = Env {
            text: &text,
            options,
            produced: tree.produced,
        };
        out.push(tree.into_value(&env)?);
    }
    match failed {
        Some(error) => Err(error),
        None => Ok(out),
    }
}

/// Composes one `Document` node to its value.
///
/// # Errors
///
/// As [`compose_stream`].
pub(crate) fn compose_document(
    cst: &Cst,
    document: NodeRef<'_>,
    options: &Options,
) -> Result<Value, YamlError> {
    let tree = build_tree(cst, document, options)?;
    let env = Env {
        text: cst.text(),
        options,
        produced: tree.produced,
    };
    tree.into_value(&env)
}

/// Builds the node tree of one `Document` node under a fresh budget.
///
/// # Errors
///
/// As [`compose_stream`], except for the duplicate-key and merge errors,
/// which both projections of the tree (`Tree::into_value` and the typed layer)
/// report through [`merge::resolve`].
pub(crate) fn build_tree(
    cst: &Cst,
    document: NodeRef<'_>,
    options: &Options,
) -> Result<Tree, YamlError> {
    let mut budget = Budget::for_limits(options.limits());
    build_tree_in(cst, document, options, &mut budget)
}

/// Builds the node tree of one `Document` node, charging `budget`.
///
/// The stream entry points pass one budget to every document, so the node
/// and copy budgets span the stream. `budget` keeps what the document
/// charged, also when the build fails. `Tree::produced` is the budget's count
/// after this document.
///
/// # Errors
///
/// As [`build_tree`].
pub(crate) fn build_tree_in(
    cst: &Cst,
    document: NodeRef<'_>,
    options: &Options,
    budget: &mut Budget,
) -> Result<Tree, YamlError> {
    let mut composer = Composer {
        cst,
        options,
        handles: Handles::from_document(document),
        anchors: Anchors::default(),
        budget: *budget,
        nodes: Vec::new(),
        index: None,
    };
    let first = match content(document) {
        Some(group) => Task::Compose {
            group,
            parent: None,
        },
        None => Task::Empty {
            at: Span::new(document.span().end, document.span().end),
            parent: None,
        },
    };
    let result = composer.run(first);
    *budget = composer.budget;
    result?;
    Ok(Tree {
        nodes: composer.nodes,
        root: 0,
        produced: composer.budget.produced(),
    })
}

/// A node with the `Properties` node written in front of it.
#[derive(Clone, Copy)]
struct Group<'a> {
    props: Option<NodeRef<'a>>,
    node: NodeRef<'a>,
}

/// A unit of work of the build; the stack of tasks replaces recursion.
enum Task<'a> {
    /// Create the node of a group and, for a collection, queue its children.
    Compose {
        group: Group<'a>,
        parent: Option<usize>,
    },
    /// Create a null scalar where the tree has no node.
    Empty { at: Span, parent: Option<usize> },
    /// All children of the collection are built: compute its size and depth.
    Close(usize),
}

/// The content node of a document with its properties.
fn content(document: NodeRef<'_>) -> Option<Group<'_>> {
    let mut props = None;
    let mut found = None;
    for node in document.child_nodes() {
        match node.kind() {
            NodeKind::Directive => {}
            NodeKind::Properties => props = Some(node),
            _ => {
                found = Some(Group {
                    props: props.take(),
                    node,
                });
            }
        }
    }
    found
}

/// The nodes among the children of `parent` after the first `:` token (or
/// before it), each with its properties.
fn entry_tasks<'a>(entry: NodeRef<'a>, parent: usize, out: &mut Vec<Task<'a>>) {
    let mut before: Vec<Group<'a>> = Vec::new();
    let mut after: Vec<Group<'a>> = Vec::new();
    let mut colon = false;
    let mut props = None;
    for element in entry.children() {
        match element {
            Element::Token(token) => {
                if token.kind() == TokenKind::ValueIndicator {
                    colon = true;
                }
            }
            Element::Node(node) if node.kind() == NodeKind::Properties => props = Some(node),
            Element::Node(node) => {
                let group = Group {
                    props: props.take(),
                    node,
                };
                if colon {
                    after.push(group);
                } else {
                    before.push(group);
                }
            }
        }
    }
    let end = entry.span().end;
    let missing = Span::new(end, end);
    let (key, value) = if colon {
        (before.first().copied(), after.first().copied())
    } else {
        (before.first().copied(), before.get(1).copied())
    };
    for group in [key, value] {
        out.push(match group {
            Some(group) => Task::Compose {
                group,
                parent: Some(parent),
            },
            None => Task::Empty {
                at: missing,
                parent: Some(parent),
            },
        });
    }
}

fn item_tasks<'a>(item: NodeRef<'a>, parent: usize, out: &mut Vec<Task<'a>>) {
    let mut props = None;
    for node in item.child_nodes() {
        if node.kind() == NodeKind::Properties {
            props = Some(node);
            continue;
        }
        out.push(Task::Compose {
            group: Group { props, node },
            parent: Some(parent),
        });
        return;
    }
    let end = item.span().end;
    out.push(Task::Empty {
        at: Span::new(end, end),
        parent: Some(parent),
    });
}

struct Composer<'a> {
    cst: &'a Cst,
    options: &'a Options,
    handles: Handles,
    anchors: Anchors,
    budget: Budget,
    nodes: Vec<Node>,
    /// Built on the first error (or block-scalar indentation lookup).
    index: Option<LineIndex>,
}

impl<'a> Composer<'a> {
    fn line_index(&mut self) -> &LineIndex {
        let text = self.cst.text();
        self.index.get_or_insert_with(|| LineIndex::new(text))
    }

    fn location(&mut self, span: Span) -> Location {
        let text = self.cst.text();
        let span = Span::new(span.start.min(text.len()), span.end.min(text.len()));
        self.line_index().locate(text, span)
    }

    fn syntax(&mut self, kind: SyntaxKind, span: Span) -> YamlError {
        YamlError::Syntax {
            kind,
            at: self.location(span),
        }
    }

    fn semantic(&mut self, kind: SemanticKind, span: Span) -> YamlError {
        YamlError::Semantic {
            kind,
            at: self.location(span),
        }
    }

    fn limit(&mut self, limit: LimitKind, span: Span) -> YamlError {
        YamlError::Limit {
            limit,
            at: self.location(span),
        }
    }

    fn charge(&mut self, span: Span) -> Result<(), YamlError> {
        match self.budget.node() {
            Ok(()) => Ok(()),
            Err(kind) => Err(self.limit(kind, span)),
        }
    }

    /// Runs the build to completion.
    fn run(&mut self, first: Task<'a>) -> Result<(), YamlError> {
        let mut stack = vec![first];
        while let Some(task) = stack.pop() {
            match task {
                Task::Close(id) => self.close(id)?,
                Task::Empty { at, parent } => {
                    self.charge(at)?;
                    let node = Node {
                        data: NodeData::Scalar {
                            text: String::new(),
                            value: Some(Value::Null),
                        },
                        span: at,
                        tag: None,
                        wrap: false,
                        merge_key: false,
                        size: 1,
                        height: 0,
                        bytes: 0,
                    };
                    self.alloc(node, parent, at)?;
                }
                Task::Compose { group, parent } => self.compose(group, parent, &mut stack)?,
            }
        }
        Ok(())
    }

    /// Adds `node` to the arena and to the children of `parent`.
    fn alloc(&mut self, node: Node, parent: Option<usize>, at: Span) -> Result<usize, YamlError> {
        let id = self.nodes.len();
        if let Some(parent) = parent {
            let children = match self.nodes.get_mut(parent).map(|p| &mut p.data) {
                Some(NodeData::Sequence(children) | NodeData::Mapping(children)) => Some(children),
                _ => None,
            };
            match children {
                Some(children) => children.push(id),
                None => return Err(self.syntax(SyntaxKind::Internal, at)),
            }
        }
        self.nodes.push(node);
        Ok(id)
    }

    /// Reads the anchor and tag of a `Properties` node.
    fn properties(
        &mut self,
        props: Option<NodeRef<'a>>,
    ) -> Result<(Option<&'a str>, Option<String>), YamlError> {
        let mut anchor = None;
        let mut tag = None;
        let Some(props) = props else {
            return Ok((None, None));
        };
        for token in props.tokens() {
            let text = token.text();
            match token.kind() {
                TokenKind::Anchor => anchor = Some(text.strip_prefix('&').unwrap_or(text)),
                TokenKind::Tag => match self.handles.resolve(text) {
                    Ok(resolved) => tag = Some(resolved),
                    Err(TagError::Undefined) => {
                        return Err(self.syntax(SyntaxKind::UndefinedTagHandle, token.span()));
                    }
                    Err(TagError::Invalid) => {
                        return Err(self.syntax(SyntaxKind::InvalidTag, token.span()));
                    }
                },
                _ => {}
            }
        }
        Ok((anchor, tag))
    }

    fn compose(
        &mut self,
        group: Group<'a>,
        parent: Option<usize>,
        stack: &mut Vec<Task<'a>>,
    ) -> Result<(), YamlError> {
        let (anchor, tag) = self.properties(group.props)?;
        let node = group.node;
        match node.kind() {
            NodeKind::Scalar(style) => self.scalar(node, style, anchor, tag, parent),
            NodeKind::Alias => self.alias(node, parent),
            NodeKind::BlockMapping | NodeKind::FlowMapping => {
                self.collection(node, anchor, tag, parent, true, stack)
            }
            NodeKind::BlockSequence | NodeKind::FlowSequence => {
                self.collection(node, anchor, tag, parent, false, stack)
            }
            _ => Err(self.syntax(SyntaxKind::Internal, node.span())),
        }
    }

    fn scalar(
        &mut self,
        node: NodeRef<'a>,
        style: ScalarStyle,
        anchor: Option<&str>,
        tag: Option<String>,
        parent: Option<usize>,
    ) -> Result<(), YamlError> {
        let span = node.span();
        let text = self.decode(node, style)?;
        let (typed, wrap) = match type_scalar(&text, style, tag.as_deref()) {
            Ok(found) => found,
            Err(TypeError::Mismatch) => return Err(self.semantic(SemanticKind::TagMismatch, span)),
            Err(TypeError::Overflow) => {
                return Err(self.semantic(SemanticKind::IntegerOutOfRange, span));
            }
        };
        self.charge(span)?;
        let merge_key = self.options.merge_keys()
            && style == ScalarStyle::Plain
            && tag.is_none()
            && !node.is_empty()
            && text == "<<";
        // A tag is copied with the scalar on every expansion (R204).
        let bytes = text
            .len()
            .saturating_add(tag.as_ref().map_or(0, String::len));
        let value = match typed {
            Typed::Str => None,
            Typed::Value(value) => Some(value),
        };
        let id = self.alloc(
            Node {
                data: NodeData::Scalar { text, value },
                span,
                tag,
                wrap,
                merge_key,
                size: 1,
                height: 0,
                bytes,
            },
            parent,
            span,
        )?;
        self.define(anchor, id);
        Ok(())
    }

    fn define(&mut self, anchor: Option<&str>, id: usize) {
        if let Some(name) = anchor {
            self.anchors.define(name, id);
        }
    }

    fn alias(&mut self, node: NodeRef<'a>, parent: Option<usize>) -> Result<(), YamlError> {
        let span = node.span();
        let text = node.text();
        let name = text.strip_prefix('*').unwrap_or(text);
        let Some(target) = self.anchors.lookup(name) else {
            return Err(self.semantic(SemanticKind::UnknownAlias, span));
        };
        let Some((size, height, bytes)) =
            self.nodes.get(target).map(|n| (n.size, n.height, n.bytes))
        else {
            return Err(self.syntax(SyntaxKind::Internal, span));
        };
        if size == 0 {
            // The anchored node is still being built: the alias is inside it.
            return Err(self.semantic(SemanticKind::RecursiveAlias, span));
        }
        if let Err(kind) = self.budget.expand(size, bytes) {
            return Err(self.limit(kind, span));
        }
        self.alloc(
            Node {
                data: NodeData::Alias(target),
                span,
                tag: None,
                wrap: false,
                merge_key: false,
                size,
                height,
                bytes,
            },
            parent,
            span,
        )?;
        Ok(())
    }

    fn collection(
        &mut self,
        node: NodeRef<'a>,
        anchor: Option<&str>,
        tag: Option<String>,
        parent: Option<usize>,
        is_map: bool,
        stack: &mut Vec<Task<'a>>,
    ) -> Result<(), YamlError> {
        let span = node.span();
        let wrap = match check_collection(tag.as_deref(), is_map) {
            Ok(wrap) => wrap,
            Err(_) => return Err(self.semantic(SemanticKind::TagMismatch, span)),
        };
        self.charge(span)?;
        let data = if is_map {
            NodeData::Mapping(Vec::new())
        } else {
            NodeData::Sequence(Vec::new())
        };
        // The collection's own tag; `close` adds the children's bytes.
        let bytes = tag.as_ref().map_or(0, String::len);
        let id = self.alloc(
            Node {
                data,
                span,
                tag,
                wrap,
                merge_key: false,
                size: 0,
                height: 0,
                bytes,
            },
            parent,
            span,
        )?;
        self.define(anchor, id);
        stack.push(Task::Close(id));
        let wanted = if is_map {
            NodeKind::Entry
        } else {
            NodeKind::Item
        };
        // The children's tasks go on the stack in source order and are then
        // reversed in place, so the first child is popped first.
        let first = stack.len();
        for child in node.child_nodes().filter(|child| child.kind() == wanted) {
            if is_map {
                entry_tasks(child, id, stack);
            } else {
                item_tasks(child, id, stack);
            }
        }
        if let Some(added) = stack.get_mut(first..) {
            added.reverse();
        }
        Ok(())
    }

    /// Computes the size, depth and bytes of a collection from its children
    /// (the bytes of its own tag are set when it is opened).
    ///
    /// The depth limit is `max_depth`, capped at
    /// [`Limits::MAX_COMPOSE_DEPTH`](crate::yaml::limits::Limits::MAX_COMPOSE_DEPTH):
    /// dropping, cloning, comparing and hashing a [`Value`] recurse once per
    /// level, so the cap bounds their stack use (R213).
    fn close(&mut self, id: usize) -> Result<(), YamlError> {
        let mut size = 1usize;
        let mut height = 0usize;
        let span = self.nodes.get(id).map(|n| n.span);
        let (Some(node), Some(span)) = (self.nodes.get(id), span) else {
            return Err(self.syntax(SyntaxKind::Internal, Span::new(0, 0)));
        };
        let mut bytes = node.bytes;
        if let NodeData::Sequence(children) | NodeData::Mapping(children) = &node.data {
            for child in children {
                if let Some(child) = self.nodes.get(*child) {
                    size = size.saturating_add(child.size);
                    height = height.max(child.height);
                    bytes = bytes.saturating_add(child.bytes);
                }
            }
        }
        height = height.saturating_add(1);
        let max_depth = self
            .options
            .limits()
            .max_depth()
            .min(crate::yaml::limits::Limits::MAX_COMPOSE_DEPTH);
        if height > max_depth {
            return Err(self.limit(LimitKind::Depth, span));
        }
        if let Some(node) = self.nodes.get_mut(id) {
            node.size = size;
            node.height = height;
            node.bytes = bytes;
        }
        Ok(())
    }

    /// Decodes the text of a scalar node through [`decode_scalar`].
    fn decode(&mut self, node: NodeRef<'a>, style: ScalarStyle) -> Result<String, YamlError> {
        let max_scalar_bytes = self.options.limits().max_scalar_bytes();
        decode_scalar(node, style, max_scalar_bytes, |span| self.location(span))
    }
}

/// Decodes the text of a scalar node: escapes, folding and chomping applied,
/// no schema typing. The one decoder of both the composer and
/// `ScalarRef::decode` in `src/yaml/stream.rs`.
///
/// The node's text is a token the scanner accepted, so the hint carries only
/// what the decoders still read: the limit, and for a block scalar whose
/// header has an indentation indicator the column of the enclosing block
/// collection, on which the content indentation depends. Without an indicator
/// the content indentation is the first content line's, which the scanner has
/// already checked against the enclosing block. `in_flow` and `json_like`
/// steer only scanning and are left off. `locate` turns a source span into a
/// location; it gives the column of the enclosing collection and the location
/// of an error, which is placed at the error's offset inside the scalar.
pub(crate) fn decode_scalar(
    node: NodeRef<'_>,
    style: ScalarStyle,
    max_scalar_bytes: usize,
    mut locate: impl FnMut(Span) -> Location,
) -> Result<String, YamlError> {
    if node.is_empty() {
        return Ok(String::new());
    }
    let raw = node.text();
    let mut hint = Hint {
        indent: -1,
        in_flow: false,
        json_like: false,
        max_scalar_bytes,
    };
    let decoded = match style {
        ScalarStyle::Plain => decode_plain(raw, hint),
        ScalarStyle::SingleQuoted => decode_single_quoted(raw, hint),
        ScalarStyle::DoubleQuoted => decode_double_quoted(raw, hint),
        ScalarStyle::Literal | ScalarStyle::Folded => {
            if has_indentation_indicator(raw) {
                hint.indent = block_indent(node, &mut locate);
            }
            decode_block_scalar(raw, hint)
        }
    };
    decoded.map_err(|error| {
        let at = node.span().start.saturating_add(error.offset);
        let at = locate(Span::new(at, at));
        match error.reason {
            Reason::Syntax(kind) => YamlError::Syntax { kind, at },
            Reason::Limit(limit) => YamlError::Limit { limit, at },
        }
    })
}

/// The column (0-based) of the block collection that encloses `node`, or -1.
fn block_indent(node: NodeRef<'_>, locate: &mut impl FnMut(Span) -> Location) -> i64 {
    let start = node
        .ancestors()
        .find(|ancestor| {
            matches!(
                ancestor.kind(),
                NodeKind::BlockMapping | NodeKind::BlockSequence
            )
        })
        .map(|ancestor| ancestor.span().start);
    let Some(start) = start else {
        return -1;
    };
    let column = locate(Span::new(start, start)).position.column;
    i64::try_from(column.saturating_sub(1)).unwrap_or(-1)
}

/// Whether the header of a block scalar carries an indentation indicator.
fn has_indentation_indicator(raw: &str) -> bool {
    raw.chars()
        .skip(1)
        .take_while(|c| matches!(c, '+' | '-' | '0'..='9'))
        .any(|c| matches!(c, '1'..='9'))
}
