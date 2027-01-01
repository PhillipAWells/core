//! The public lossless API: [`Stream`], [`Document`] and the node views.
//!
//! A [`Stream`] owns the text, its CST and a line index. Documents, nodes and
//! tokens are borrowed views of it. The contract is in
//! `docs/spec-document.md`.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;
use std::sync::OnceLock;

use crate::yaml::compose::node::{Env, Tree};
use crate::yaml::compose::resolve::{Resolved, resolve_plain};
use crate::yaml::compose::{build_tree, compose_document, compose_stream, decode_scalar};
use crate::yaml::cst::{
    Cst, Element, NodeId, NodeKind, NodeRef as CstNode, ScalarStyle, TokenKind,
    TokenRef as CstToken, locate,
};
use crate::yaml::error::{EncodingKind, SemanticKind, YamlError};
use crate::yaml::events::{Event, project};
use crate::yaml::options::Options;
use crate::yaml::parser::parse_stream;
use crate::yaml::span::{LineIndex, Location, Position, Span};
use crate::yaml::value::{Path, Segment, Value};

/// A parsed YAML text: the source, its lossless CST and a line index built on
/// first use.
///
/// Parsing checks syntax only: no schema is applied and duplicate keys are not
/// looked for. [`Stream::text`] always equals the input.
///
/// `Debug` shows counts only, never the text.
#[derive(Clone)]
pub struct Stream {
    cst: Cst,
    /// Line starts, built by the first position or error location asked for.
    index: OnceLock<LineIndex>,
    options: Options,
    /// Anchors by name, built on the first alias lookup.
    anchors: OnceLock<AnchorIndex>,
}

/// The anchors of a stream by name, each name's list in document order:
/// the start offset of the anchor's `Properties` node and its id.
type AnchorIndex = BTreeMap<String, Vec<(usize, NodeId)>>;

impl fmt::Debug for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stream")
            .field("bytes", &self.cst.text().len())
            .field("nodes", &self.cst.node_count())
            .field("tokens", &self.cst.token_count())
            .finish()
    }
}

impl Stream {
    /// The anchors of the whole stream by name, scanned once.
    fn anchor_index(&self) -> &AnchorIndex {
        self.anchors.get_or_init(|| {
            #[cfg(test)]
            ANCHOR_SCANS.with(|scans| scans.set(scans.get() + 1));
            let mut index = AnchorIndex::new();
            let Some(root) = self.cst.root() else {
                return index;
            };
            for node in root.descendant_nodes() {
                if node.kind() != NodeKind::Properties {
                    continue;
                }
                for token in node.tokens() {
                    if token.kind() != TokenKind::Anchor {
                        continue;
                    }
                    if let Some(name) = token.text().strip_prefix('&') {
                        index
                            .entry(name.to_owned())
                            .or_default()
                            .push((node.span().start, node.id()));
                    }
                }
            }
            index
        })
    }

    /// Parses `text` into a lossless stream.
    ///
    /// The options are kept: [`Document::value`] composes under them.
    ///
    /// # Errors
    ///
    /// The first syntax or limit error of the text, located at the offending
    /// token.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{Options, Stream};
    ///
    /// let stream = Stream::parse("a: 1 # note\n", &Options::new())?;
    /// assert_eq!(stream.text(), "a: 1 # note\n");
    /// assert_eq!(stream.documents().count(), 1);
    /// # Ok::<(), pawells_core::yaml::YamlError>(())
    /// ```
    pub fn parse(text: &str, options: &Options) -> Result<Self, YamlError> {
        Self::build(text, options)
    }

    /// Parses `text` into a stream, without recording it.
    fn build(text: &str, options: &Options) -> Result<Self, YamlError> {
        let cst = parse_stream(text, options.limits())?;
        Ok(Self {
            cst,
            index: OnceLock::new(),
            options: *options,
            anchors: OnceLock::new(),
        })
    }

    /// Parses UTF-8 `bytes`; a leading UTF-8 byte order mark is kept as the
    /// first token.
    ///
    /// # Errors
    ///
    /// `Encoding` for invalid UTF-8 and for UTF-16 or UTF-32 input (detected by
    /// its byte order mark); otherwise as [`Stream::parse`].
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{EncodingKind, Options, Stream, YamlError};
    ///
    /// assert!(Stream::from_slice(b"a: 1\n", &Options::new()).is_ok());
    /// assert!(matches!(
    ///     Stream::from_slice(&[0xff, 0xfe, b'a', 0], &Options::new()),
    ///     Err(YamlError::Encoding { kind: EncodingKind::Utf16 })
    /// ));
    /// ```
    pub fn from_slice(bytes: &[u8], options: &Options) -> Result<Self, YamlError> {
        Self::from_slice_bytes(bytes, options)
    }

    /// Parses `bytes` into a stream, without recording it.
    fn from_slice_bytes(bytes: &[u8], options: &Options) -> Result<Self, YamlError> {
        let kind = match bytes {
            [0xff, 0xfe, 0, 0, ..] | [0, 0, 0xfe, 0xff, ..] => Some(EncodingKind::Utf32),
            [0xff, 0xfe, ..] | [0xfe, 0xff, ..] => Some(EncodingKind::Utf16),
            _ => None,
        };
        if let Some(kind) = kind {
            return Err(YamlError::Encoding { kind });
        }
        match std::str::from_utf8(bytes) {
            Ok(text) => Self::build(text, options),
            Err(_) => Err(YamlError::Encoding {
                kind: EncodingKind::InvalidUtf8,
            }),
        }
    }

    /// Returns the source text, byte for byte the input.
    #[must_use]
    pub fn text(&self) -> &str {
        self.cst.text()
    }

    /// Iterates the documents in order. A text of only comments and blank
    /// lines has none.
    #[must_use]
    pub fn documents(&self) -> Documents<'_> {
        Documents {
            stream: self,
            nodes: document_nodes(&self.cst),
        }
    }

    /// Projects the stream to the events of the YAML test-suite vocabulary,
    /// with spans, and iterates them.
    ///
    /// The events hold no input text. The projection is eager: every event of
    /// the stream is built before this returns, so it costs time and memory
    /// linear in the stream once, whatever part of the iterator is used.
    ///
    /// # Errors
    ///
    /// A parser-built tree always projects. A tree of a shape the parser never
    /// builds is an `Internal` syntax error, never a partial list.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{EventKind, Options, Stream};
    ///
    /// let stream = Stream::parse("a\n", &Options::new())?;
    /// let kinds: Vec<EventKind> = stream.events()?.map(|event| event.kind).collect();
    /// assert_eq!(kinds.first(), Some(&EventKind::StreamStart));
    /// # Ok::<(), pawells_core::yaml::YamlError>(())
    /// ```
    pub fn events(&self) -> Result<Events<'_>, YamlError> {
        Ok(Events {
            events: project(&self.cst)?.into_iter(),
            stream: PhantomData,
        })
    }

    /// Returns the line and column of the byte `offset`; an offset past the end
    /// maps to the end.
    #[must_use]
    pub fn position(&self, offset: usize) -> Position {
        self.line_index().position(self.cst.text(), offset)
    }

    fn line_index(&self) -> &LineIndex {
        self.index.get_or_init(|| LineIndex::new(self.cst.text()))
    }

    fn locate(&self, span: Span) -> Location {
        let len = self.cst.text().len();
        let span = Span::new(span.start.min(len), span.end.min(len));
        self.line_index().locate(self.cst.text(), span)
    }
}

/// An iterator over the [`Document`]s of a [`Stream`].
#[derive(Debug, Clone)]
pub struct Documents<'s> {
    stream: &'s Stream,
    nodes: std::vec::IntoIter<CstNode<'s>>,
}

impl<'s> Iterator for Documents<'s> {
    type Item = Document<'s>;

    fn next(&mut self) -> Option<Self::Item> {
        let node = self.nodes.next()?;
        Some(Document {
            stream: self.stream,
            node,
        })
    }
}

/// An iterator over the [`Event`]s of a [`Stream`].
#[derive(Debug, Clone)]
pub struct Events<'s> {
    events: std::vec::IntoIter<Event>,
    stream: PhantomData<&'s Stream>,
}

impl Iterator for Events<'_> {
    type Item = Event;

    fn next(&mut self) -> Option<Self::Item> {
        self.events.next()
    }
}

/// One document of a [`Stream`]: a borrowed view.
#[derive(Clone, Copy)]
pub struct Document<'s> {
    stream: &'s Stream,
    node: CstNode<'s>,
}

impl fmt::Debug for Document<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("span", &self.node.span())
            .finish()
    }
}

impl<'s> Document<'s> {
    /// Returns the source range of the document (markers and directives
    /// included).
    #[must_use]
    pub const fn span(&self) -> Span {
        self.node.span()
    }

    /// Returns the root node, or `None` for an empty document (no content and
    /// no properties).
    ///
    /// An empty node with a property (`--- &a`) is a root. [`Document::value`]
    /// of a document without a root is [`Value::Null`].
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{Options, Stream};
    ///
    /// let stream = Stream::parse("---\n", &Options::new())?;
    /// let doc = stream.documents().next().expect("one document");
    /// assert!(doc.root().is_none());
    /// # Ok::<(), pawells_core::yaml::YamlError>(())
    /// ```
    #[must_use]
    pub fn root(&self) -> Option<NodeRef<'s>> {
        let root = self.root_any()?;
        if root.node.is_empty() && root.props.is_none() {
            None
        } else {
            Some(root)
        }
    }

    fn root_any(&self) -> Option<NodeRef<'s>> {
        content_nodes(self.stream, self.node)
            .filter(|node| node.kind() != NodeKind::Directive)
            .last()
    }

    /// Iterates the `%` directive nodes of the document.
    pub fn directives(&self) -> impl Iterator<Item = NodeRef<'s>> + use<'s> {
        content_nodes(self.stream, self.node).filter(|node| node.kind() == NodeKind::Directive)
    }

    /// Composes the document under the stream's options: aliases expanded,
    /// merge keys applied, scalars typed by the core schema.
    ///
    /// A scalar under a tag that is neither `!` nor a core tag is not typed: it
    /// is a [`Value::Tagged`] around a string, so `!x 3` holds the string `3`.
    ///
    /// # Errors
    ///
    /// `Semantic`, `Limit` or a scalar decoding error; see the composer.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{Options, Stream, Value};
    ///
    /// let stream = Stream::parse("a: [1, two]\n", &Options::new())?;
    /// let doc = stream.documents().next().expect("one document");
    /// let value = doc.value()?;
    /// let list = value.as_mapping().and_then(|m| m.get_str("a")).and_then(Value::as_sequence);
    /// assert_eq!(list.map(<[Value]>::len), Some(2));
    /// # Ok::<(), pawells_core::yaml::YamlError>(())
    /// ```
    pub fn value(&self) -> Result<Value, YamlError> {
        compose_document(&self.stream.cst, self.node, &self.stream.options)
    }

    /// Looks `path` up in the CST through explicit entries only.
    ///
    /// The empty path is the content node of the document, also when
    /// [`Document::root`] is `None`: for such a document (`---` alone) the
    /// result is its empty, zero-width node.
    ///
    /// A key segment matches the last entry whose key is a string with that
    /// decoded text; only when there is none, the last entry whose key is
    /// another scalar written with that text (a plain `1`, `true` or `null`).
    /// A plain `<<` is a merge key, never an entry, while merge keys are on.
    /// An index segment picks a sequence item. A path that crosses an alias or a merge
    /// key has no explicit node: the result is `None` (see
    /// [`Document::span_of`]). A path that ends at an alias node returns it.
    #[must_use]
    pub fn get(&self, path: &Path) -> Option<NodeRef<'s>> {
        let found = self.resolve(path)?;
        if found.site.is_some() {
            None
        } else {
            Some(found.node)
        }
    }

    /// Returns the source range that writes the value at `path`.
    ///
    /// For an explicit path it is the span of the node. When the path crosses
    /// an alias or a merge key the answer is the outermost written site: the
    /// alias node, or the merge source that provides the entry (the alias or
    /// mapping written after `<<:`, or the item of a sequence written there;
    /// for an alias to a sequence, the alias). `None` when the path does not
    /// exist.
    ///
    /// The empty path of a document whose [`Document::root`] is `None` is the
    /// zero-width span of its empty node, as for [`Document::get`].
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{Options, Path, Stream};
    ///
    /// let text = "base: &b {x: 1}\nuse: *b\n";
    /// let stream = Stream::parse(text, &Options::new())?;
    /// let doc = stream.documents().next().expect("one document");
    /// let site = doc.span_of(&Path::root().key("use").key("x")).expect("found");
    /// assert_eq!(&text[site.start..site.end], "*b");
    /// # Ok::<(), pawells_core::yaml::YamlError>(())
    /// ```
    #[must_use]
    pub fn span_of(&self, path: &Path) -> Option<Span> {
        let found = self.resolve(path)?;
        Some(found.site.unwrap_or_else(|| found.node.span()))
    }

    fn resolve(&self, path: &Path) -> Option<Found<'s>> {
        let (found, depth) = self.resolve_longest(path)?;
        (depth == path.len()).then_some(found)
    }

    /// Walks `path` once and stops at the first segment that does not
    /// resolve: the result for the longest resolvable prefix and its number
    /// of segments. `None` only when the document has no content node.
    fn resolve_longest(&self, path: &Path) -> Option<(Found<'s>, usize)> {
        let mut good = Found {
            node: self.root_any()?,
            site: None,
        };
        let mut depth = 0;
        for segment in path.segments() {
            match self.step(good, segment) {
                Some(next) => good = next,
                None => break,
            }
            depth += 1;
        }
        Some((good, depth))
    }

    /// One segment of a lookup from `from`: through an alias first, then the
    /// key or index.
    fn step(&self, from: Found<'s>, segment: &Segment) -> Option<Found<'s>> {
        let Found { mut node, mut site } = from;
        if node.kind() == NodeKind::Alias {
            let target = self.alias_target(node)?;
            site.get_or_insert(node.span());
            node = target;
        }
        match segment {
            Segment::Key(key) => {
                let (next, via) = self.lookup_key(node, key)?;
                if let Some(via) = via {
                    site.get_or_insert(via);
                }
                node = next;
            }
            Segment::Index(index) => {
                node = node.as_sequence()?.get(*index)?;
            }
        }
        Some(Found { node, site })
    }

    /// Finds `key` in the mapping `node`: explicit entries first (the last one
    /// wins), then the merge sources in order. The second field is the written
    /// site of the merge source when the entry came from one.
    fn lookup_key(&self, node: NodeRef<'s>, key: &str) -> Option<(NodeRef<'s>, Option<Span>)> {
        let mapping = node.as_mapping()?;
        let merge_keys = self.stream.options.merge_keys();
        if let Some(value) = explicit_value(mapping, key, merge_keys) {
            return Some((value, None));
        }
        if !merge_keys {
            return None;
        }
        // Depth-first over the merge sources, first source first. A source (a
        // mapping or an aliased sequence) is taken once, when it is reached:
        // a mapping that merges itself ends the search, and any number of
        // aliases to one sequence resolve its items once. A mapping and a
        // sequence never have the same span.
        let mut seen = std::collections::BTreeSet::new();
        let mut stack = self.merge_sources(mapping, None);
        while let Some((source, site)) = stack.pop() {
            let span = source.span();
            if !seen.insert((span.start, span.end)) {
                continue;
            }
            if let Some(mapping) = source.as_mapping() {
                if let Some(value) = explicit_value(mapping, key, merge_keys) {
                    return Some((value, site));
                }
                stack.extend(self.merge_sources(mapping, site));
            } else if let Some(sequence) = source.as_sequence() {
                let first = stack.len();
                stack.extend(
                    sequence
                        .items()
                        .filter_map(|item| self.item_source(item, site)),
                );
                if let Some(added) = stack.get_mut(first..) {
                    added.reverse();
                }
            }
        }
        None
    }

    /// The sources a mapping merges in, last first (so that popping yields
    /// the first source), each with the outermost written site. A source is a
    /// mapping, or the sequence that an alias written after `<<:` names; the
    /// items of a sequence written there are sources of their own.
    fn merge_sources(&self, mapping: MappingRef<'s>, outer: Option<Span>) -> Vec<MergeSource<'s>> {
        let mut sources = Vec::new();
        for entry in mapping.entries() {
            if !entry.key().is_some_and(is_merge_key) {
                continue;
            }
            let Some(value) = entry.value() else {
                continue;
            };
            if let Some(sequence) = value.as_sequence() {
                sources.extend(
                    sequence
                        .items()
                        .filter_map(|item| self.item_source(item, outer)),
                );
                continue;
            }
            let target = if value.kind() == NodeKind::Alias {
                self.alias_target(value)
            } else {
                Some(value)
            };
            if let Some(source) =
                target.filter(|t| t.as_mapping().is_some() || t.as_sequence().is_some())
            {
                sources.push((source, Some(outer.unwrap_or_else(|| value.span()))));
            }
        }
        sources.reverse();
        sources
    }

    /// The source an item of a merge sequence stands for: a mapping, written
    /// there or named by an alias.
    fn item_source(&self, item: NodeRef<'s>, outer: Option<Span>) -> Option<MergeSource<'s>> {
        let target = if item.kind() == NodeKind::Alias {
            self.alias_target(item)?
        } else {
            item
        };
        target.as_mapping()?;
        Some((target, Some(outer.unwrap_or_else(|| item.span()))))
    }

    /// The anchored node an alias refers to: the latest anchor of that name
    /// written before the alias in this document.
    fn alias_target(&self, alias: NodeRef<'s>) -> Option<NodeRef<'s>> {
        let name = alias.node.text().strip_prefix('*')?;
        let before = alias.node.span().start;
        let list = self.stream.anchor_index().get(name)?;
        let upto = list.partition_point(|(start, _)| *start < before);
        let (start, id) = *list.get(upto.checked_sub(1)?)?;
        if start < self.node.span().start {
            return None;
        }
        let found = self.stream.cst.node(id);
        let props = found?;
        let mut seen = false;
        for child in props.parent()?.child_nodes() {
            if seen && child.kind() != NodeKind::Properties {
                return Some(NodeRef {
                    stream: self.stream,
                    node: child,
                    props: Some(props),
                });
            }
            seen = seen || child == props;
        }
        None
    }
}

#[cfg(test)]
thread_local! {
    /// Full-document anchor scans of this thread, for the tests.
    static ANCHOR_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A merge source still to be searched and its outermost written site.
type MergeSource<'s> = (NodeRef<'s>, Option<Span>);

/// The result of a path lookup.
#[derive(Clone, Copy)]
struct Found<'s> {
    node: NodeRef<'s>,
    site: Option<Span>,
}

/// The value of the explicit entry of `mapping` that a key segment `key`
/// names: the last entry whose key is the string `key`, else the last entry
/// whose key is another scalar written as `key` (a plain `1`, `true` or
/// `null`). A merge key (`<<` while `merge_keys` is on) is never an entry.
fn explicit_value<'s>(mapping: MappingRef<'s>, key: &str, merge_keys: bool) -> Option<NodeRef<'s>> {
    let mut string = None;
    let mut other = None;
    for entry in mapping.entries() {
        let Some(node) = entry.key() else {
            continue;
        };
        match key_match(node, key, merge_keys) {
            KeyMatch::String => string = Some(entry.value()),
            KeyMatch::Other => other = Some(entry.value()),
            KeyMatch::No => {}
        }
    }
    string.or(other).flatten()
}

/// How a key node compares with the text of a key segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyMatch {
    /// A string key with that text.
    String,
    /// A non-string scalar key written with that text.
    Other,
    /// Anything else.
    No,
}

/// Compares the key node `node` with `wanted` without composing it. A plain
/// key is a string unless the core schema types it (null, bool, number); a
/// quoted or block key is a string; a key tagged `!` or `!!str` is a string
/// and a key under any other tag is not.
fn key_match(node: NodeRef<'_>, wanted: &str, merge_keys: bool) -> KeyMatch {
    let Some(scalar) = node.as_scalar() else {
        return KeyMatch::No;
    };
    let tag = node.props.and_then(|props| {
        props
            .tokens()
            .find(|token| token.kind() == TokenKind::Tag)
            .map(|token| token.text())
    });
    if merge_keys && tag.is_none() && is_merge_key(node) {
        return KeyMatch::No;
    }
    let Some(text) = scalar.key_text() else {
        return KeyMatch::No;
    };
    if text != wanted {
        return KeyMatch::No;
    }
    let string = match tag {
        Some(tag) => matches!(tag, "!" | "!!str" | "!<tag:yaml.org,2002:str>"),
        None => {
            scalar.style() != ScalarStyle::Plain || matches!(resolve_plain(&text), Resolved::Str)
        }
    };
    if string {
        KeyMatch::String
    } else {
        KeyMatch::Other
    }
}

/// Whether `key` is a plain, untagged `<<` scalar.
fn is_merge_key(key: NodeRef<'_>) -> bool {
    key.kind() == NodeKind::Scalar(ScalarStyle::Plain)
        && key.node.text() == "<<"
        && !key
            .props
            .is_some_and(|p| p.tokens().any(|t| t.kind() == TokenKind::Tag))
}

/// The child nodes of `node` that are not `Properties`, each with the
/// properties written in front of it.
fn content_nodes<'s>(
    stream: &'s Stream,
    node: CstNode<'s>,
) -> impl Iterator<Item = NodeRef<'s>> + use<'s> {
    node.children()
        .scan(None, move |props, element| match element {
            Element::Node(child) if child.kind() == NodeKind::Properties => {
                *props = Some(child);
                Some(None)
            }
            Element::Node(child) => Some(Some(NodeRef {
                stream,
                node: child,
                props: props.take(),
            })),
            Element::Token(_) => Some(None),
        })
        .flatten()
}

/// A borrowed view of a CST node.
///
/// `Debug` shows the kind and span only, never the text.
#[derive(Clone, Copy)]
pub struct NodeRef<'s> {
    stream: &'s Stream,
    node: CstNode<'s>,
    props: Option<CstNode<'s>>,
}

impl fmt::Debug for NodeRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeRef")
            .field("kind", &self.node.kind())
            .field("span", &self.node.span())
            .finish()
    }
}

impl PartialEq for NodeRef<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.stream, other.stream) && self.node == other.node
    }
}

impl Eq for NodeRef<'_> {}

impl<'s> NodeRef<'s> {
    /// Returns what the node is.
    #[must_use]
    pub const fn kind(&self) -> NodeKind {
        self.node.kind()
    }

    /// Returns the source range of the node, its properties not included.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.node.span()
    }

    /// Returns the source text of the node as written.
    #[must_use]
    pub fn text(&self) -> &'s str {
        self.node.text()
    }

    /// Returns `true` for a node with no tokens (an empty key, value or
    /// document root).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.node.is_empty()
    }

    /// Returns the `Properties` node (anchor and tag) written in front of the
    /// node.
    #[must_use]
    pub fn properties(&self) -> Option<NodeRef<'s>> {
        Some(NodeRef {
            stream: self.stream,
            node: self.props?,
            props: None,
        })
    }

    /// Returns the parent node; `None` for the stream node.
    #[must_use]
    pub fn parent(&self) -> Option<NodeRef<'s>> {
        Some(NodeRef {
            stream: self.stream,
            node: self.node.parent()?,
            props: None,
        })
    }

    /// Iterates the child nodes in order, `Properties` nodes excluded (they
    /// are reached through [`NodeRef::properties`]).
    pub fn children(&self) -> impl Iterator<Item = NodeRef<'s>> + use<'s> {
        content_nodes(self.stream, self.node)
    }

    /// Iterates the tokens that are direct children of the node, trivia
    /// included.
    pub fn tokens(&self) -> impl Iterator<Item = TokenRef<'s>> + use<'s> {
        self.node.children().filter_map(|element| match element {
            Element::Token(token) => Some(TokenRef(token)),
            Element::Node(_) => None,
        })
    }

    /// Returns the node as a mapping (block or flow).
    #[must_use]
    pub fn as_mapping(&self) -> Option<MappingRef<'s>> {
        matches!(
            self.node.kind(),
            NodeKind::BlockMapping | NodeKind::FlowMapping
        )
        .then_some(MappingRef(*self))
    }

    /// Returns the node as a sequence (block or flow).
    #[must_use]
    pub fn as_sequence(&self) -> Option<SequenceRef<'s>> {
        matches!(
            self.node.kind(),
            NodeKind::BlockSequence | NodeKind::FlowSequence
        )
        .then_some(SequenceRef(*self))
    }

    /// Returns the node as a scalar.
    #[must_use]
    pub fn as_scalar(&self) -> Option<ScalarRef<'s>> {
        match self.node.kind() {
            NodeKind::Scalar(style) => Some(ScalarRef { node: *self, style }),
            _ => None,
        }
    }

    /// Returns the comment lines directly above the node (comment-only lines
    /// with no blank line between), topmost first.
    #[must_use]
    pub fn leading_comments(&self) -> Vec<TokenRef<'s>> {
        self.node
            .leading_comments()
            .into_iter()
            .map(TokenRef)
            .collect()
    }

    /// Returns the comment on the same line after the node.
    #[must_use]
    pub fn trailing_comment(&self) -> Option<TokenRef<'s>> {
        self.node.trailing_comment().map(TokenRef)
    }
}

/// A borrowed view of a CST token.
///
/// `Debug` shows the kind and span only, never the text.
#[derive(Clone, Copy)]
pub struct TokenRef<'s>(CstToken<'s>);

impl fmt::Debug for TokenRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TokenRef")
            .field("kind", &self.0.kind())
            .field("span", &self.0.span())
            .finish()
    }
}

impl<'s> TokenRef<'s> {
    /// Returns what the token is.
    #[must_use]
    pub const fn kind(&self) -> TokenKind {
        self.0.kind()
    }

    /// Returns the source range of the token.
    #[must_use]
    pub const fn span(&self) -> Span {
        self.0.span()
    }

    /// Returns the source text of the token.
    #[must_use]
    pub fn text(&self) -> &'s str {
        self.0.text()
    }
}

/// A mapping node (block or flow).
#[derive(Clone, Copy)]
pub struct MappingRef<'s>(NodeRef<'s>);

impl fmt::Debug for MappingRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MappingRef")
            .field("span", &self.0.span())
            .finish()
    }
}

impl<'s> MappingRef<'s> {
    /// Returns the mapping as a node.
    #[must_use]
    pub const fn node(&self) -> NodeRef<'s> {
        self.0
    }

    /// Iterates the entries in source order.
    pub fn entries(&self) -> impl Iterator<Item = EntryRef<'s>> + use<'s> {
        self.0
            .children()
            .filter(|node| node.kind() == NodeKind::Entry)
            .map(EntryRef)
    }
}

/// A sequence node (block or flow).
#[derive(Clone, Copy)]
pub struct SequenceRef<'s>(NodeRef<'s>);

impl fmt::Debug for SequenceRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SequenceRef")
            .field("span", &self.0.span())
            .finish()
    }
}

impl<'s> SequenceRef<'s> {
    /// Returns the sequence as a node.
    #[must_use]
    pub const fn node(&self) -> NodeRef<'s> {
        self.0
    }

    /// Iterates the item nodes in source order (the content of each `-` or
    /// flow entry).
    pub fn items(&self) -> impl Iterator<Item = NodeRef<'s>> + use<'s> {
        self.0
            .children()
            .filter(|node| node.kind() == NodeKind::Item)
            .filter_map(|item| item.children().next())
    }

    /// Returns the item at `index`.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<NodeRef<'s>> {
        self.items().nth(index)
    }
}

/// A scalar node.
#[derive(Clone, Copy)]
pub struct ScalarRef<'s> {
    node: NodeRef<'s>,
    style: ScalarStyle,
}

impl fmt::Debug for ScalarRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScalarRef")
            .field("style", &self.style)
            .field("span", &self.node.span())
            .finish()
    }
}

impl<'s> ScalarRef<'s> {
    /// Returns the scalar as a node.
    #[must_use]
    pub const fn node(&self) -> NodeRef<'s> {
        self.node
    }

    /// Returns the presentation style.
    #[must_use]
    pub const fn style(&self) -> ScalarStyle {
        self.style
    }

    /// Returns the scalar as written, quotes and block header included.
    #[must_use]
    pub fn raw(&self) -> &'s str {
        self.node.text()
    }

    /// Decodes the scalar text: escapes, folding and chomping applied; no
    /// schema typing.
    ///
    /// # Errors
    ///
    /// A syntax or limit error of the scalar, located in the source.
    pub fn decode(&self) -> Result<String, YamlError> {
        decode_scalar(
            self.node.node,
            self.style,
            self.node.stream.options.limits().max_scalar_bytes(),
            |span| self.node.stream.locate(span),
        )
    }

    /// The decoded text of a key, read from the source without decoding when
    /// the scalar is one line with no escape (no `''` in a single-quoted
    /// scalar, no backslash in a double-quoted one); `None` when it does not decode.
    fn key_text(&self) -> Option<Cow<'s, str>> {
        let raw = self.raw();
        let one_line = !raw.contains(['\n', '\r']);
        let inner = || raw.get(1..raw.len().checked_sub(1)?);
        let direct = match self.style {
            ScalarStyle::Plain if one_line => Some(raw),
            ScalarStyle::SingleQuoted if one_line => inner().filter(|text| !text.contains('\'')),
            ScalarStyle::DoubleQuoted if one_line => inner().filter(|text| !text.contains('\\')),
            _ => None,
        };
        match direct {
            Some(text) => Some(Cow::Borrowed(text)),
            None => self.decode().ok().map(Cow::Owned),
        }
    }
}

/// One entry of a mapping: a key, an optional value and their comments.
#[derive(Clone, Copy)]
pub struct EntryRef<'s>(NodeRef<'s>);

impl fmt::Debug for EntryRef<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EntryRef")
            .field("span", &self.0.span())
            .finish()
    }
}

impl<'s> EntryRef<'s> {
    /// Returns the entry as a node.
    #[must_use]
    pub const fn node(&self) -> NodeRef<'s> {
        self.0
    }

    /// Returns the key node (an empty node for an empty key). An entry the
    /// parser built always has one, so `None` only comes from a tree of a
    /// shape the parser never builds.
    #[must_use]
    pub fn key(&self) -> Option<NodeRef<'s>> {
        self.parts().0
    }

    /// Returns the value node (an empty node for an empty value), or `None`
    /// for a flow entry written without `:` (`{a}`).
    #[must_use]
    pub fn value(&self) -> Option<NodeRef<'s>> {
        self.parts().1
    }

    /// Returns the comment lines directly above the entry, topmost first.
    #[must_use]
    pub fn leading_comments(&self) -> Vec<TokenRef<'s>> {
        self.0.leading_comments()
    }

    /// Returns the comment on the same line after the entry.
    #[must_use]
    pub fn trailing_comment(&self) -> Option<TokenRef<'s>> {
        self.0.trailing_comment()
    }

    /// Splits the children of the entry into the key and the value node.
    fn parts(&self) -> (Option<NodeRef<'s>>, Option<NodeRef<'s>>) {
        let mut key = None;
        let mut after = None;
        let mut second = None;
        let mut colon = false;
        let mut props = None;
        for element in self.0.node.children() {
            match element {
                Element::Token(token) => {
                    if token.kind() == TokenKind::ValueIndicator {
                        colon = true;
                    }
                }
                Element::Node(node) if node.kind() == NodeKind::Properties => props = Some(node),
                Element::Node(node) => {
                    let view = NodeRef {
                        stream: self.0.stream,
                        node,
                        props: props.take(),
                    };
                    if colon {
                        after.get_or_insert(view);
                    } else if key.is_none() {
                        key = Some(view);
                    } else {
                        second.get_or_insert(view);
                    }
                }
            }
        }
        (key, if colon { after } else { second })
    }
}

/// Parses `text` as exactly one document and composes it.
///
/// # Errors
///
/// A syntax, limit or semantic error; `Semantic(ExpectedOneDocument)` when the
/// text holds no document or more than one.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{Options, parse};
///
/// let value = parse("a: 1\n", &Options::new())?;
/// assert!(value.as_mapping().is_some());
/// assert!(parse("a: 1\n---\nb: 2\n", &Options::new()).is_err());
/// # Ok::<(), pawells_core::yaml::YamlError>(())
/// ```
pub fn parse(text: &str, options: &Options) -> Result<Value, YamlError> {
    parse_document(text, options)
}

fn parse_document(text: &str, options: &Options) -> Result<Value, YamlError> {
    let cst = parse_stream(text, options.limits())?;
    let tree = {
        let mut documents = document_nodes(&cst);
        match (documents.next(), documents.next()) {
            (Some(document), None) => build_tree(&cst, document, options)?,
            (None, _) => return Err(one_document_at(text, text.len())),
            (Some(_), Some(extra)) => return Err(one_document_at(text, extra.span().start)),
        }
    };
    // The tree holds everything the projection reads: the CST goes first.
    drop(cst);
    project_tree(tree, text, options)
}

/// The `Document` nodes of a CST, in order.
fn document_nodes(cst: &Cst) -> std::vec::IntoIter<CstNode<'_>> {
    cst.root()
        .map(|root| {
            root.child_nodes()
                .filter(|node| node.kind() == NodeKind::Document)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
}

/// Projects a document tree built from `text` to its value, consuming the
/// tree.
fn project_tree(tree: Tree, text: &str, options: &Options) -> Result<Value, YamlError> {
    let produced = tree.produced;
    tree.into_value(&Env {
        text,
        options,
        produced,
    })
}

/// The `Semantic(ExpectedOneDocument)` error at byte offset `at` of `text`.
fn one_document_at(text: &str, at: usize) -> YamlError {
    YamlError::Semantic {
        kind: SemanticKind::ExpectedOneDocument,
        at: locate(text, at),
    }
}

/// Crate-internal hooks of the typed (serde) layer.
#[cfg(feature = "yaml-serde")]
impl Stream {
    /// The `Semantic(ExpectedOneDocument)` error at byte offset `at`, as
    /// [`parse`] reports it.
    pub(crate) fn one_document_error(&self, at: usize) -> YamlError {
        one_document_at(self.text(), at)
    }

    /// The options the stream was parsed with.
    pub(crate) const fn options(&self) -> &Options {
        &self.options
    }
}

/// Crate-internal hooks of the typed (serde) layer.
#[cfg(feature = "yaml-serde")]
impl Document<'_> {
    /// Builds the node tree of the document under the stream's options and a
    /// fresh budget (the typed layer's unit tests).
    ///
    /// # Errors
    ///
    /// As [`Document::value`], except for the duplicate-key and merge errors,
    /// which the projection of the tree reports.
    #[cfg(test)]
    pub(crate) fn tree(&self) -> Result<crate::yaml::compose::node::Tree, YamlError> {
        crate::yaml::compose::build_tree(&self.stream.cst, self.node, &self.stream.options)
    }

    /// Builds the node tree of the document, charging `budget` (shared by
    /// the documents of one stream reader).
    ///
    /// # Errors
    ///
    /// As [`Document::tree`].
    pub(crate) fn tree_in(
        &self,
        budget: &mut crate::yaml::compose::alias::Budget,
    ) -> Result<crate::yaml::compose::node::Tree, YamlError> {
        crate::yaml::compose::build_tree_in(
            &self.stream.cst,
            self.node,
            &self.stream.options,
            budget,
        )
    }

    /// The options the stream was parsed with.
    pub(crate) const fn options(&self) -> &Options {
        &self.stream.options
    }

    /// The span [`Document::span_of`] gives the longest prefix of `path` that
    /// resolves, found in one walk; `None` when the document has no content
    /// node.
    pub(crate) fn span_of_longest_prefix(&self, path: &Path) -> Option<Span> {
        let (found, _) = self.resolve_longest(path)?;
        Some(found.site.unwrap_or_else(|| found.node.span()))
    }
}

#[cfg(all(test, feature = "yaml-serde"))]
mod serde_hook_tests {
    use super::*;
    use crate::yaml::compose::node::NodeData;

    #[test]
    fn tree_of_a_small_document() {
        let stream = Stream::parse("a: 1\n", &Options::new()).expect("parses");
        let document = stream.documents().next().expect("one document");
        let tree = document.tree().expect("builds");
        let root = tree.nodes.get(tree.root).expect("root node");
        assert!(matches!(root.data, NodeData::Mapping(_)));
        assert_eq!(tree.produced, 3);
        assert_eq!(document.options().limits(), Options::new().limits());
    }

    #[test]
    fn one_document_error_is_semantic_at_offset() {
        let text = "a: 1\n---\nb: 2\n";
        let stream = Stream::parse(text, &Options::new()).expect("parses");
        let error = stream.one_document_error(5);
        assert_eq!(error, one_document_at(text, 5));
        assert!(matches!(
            error,
            YamlError::Semantic {
                kind: SemanticKind::ExpectedOneDocument,
                ..
            }
        ));
        let expected = parse(text, &Options::new()).expect_err("two documents");
        let extra = stream.documents().nth(1).expect("second").span().start;
        assert_eq!(stream.one_document_error(extra), expected);
    }
}

/// Parses `text` and composes every document, in order.
///
/// # Errors
///
/// The first syntax, limit or semantic error of any document.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{Options, parse_all};
///
/// let values = parse_all("a: 1\n---\nb: 2\n", &Options::new())?;
/// assert_eq!(values.len(), 2);
/// assert!(parse_all("# nothing\n", &Options::new())?.is_empty());
/// # Ok::<(), pawells_core::yaml::YamlError>(())
/// ```
pub fn parse_all(text: &str, options: &Options) -> Result<Vec<Value>, YamlError> {
    compose_stream(parse_stream(text, options.limits())?, options)
}

#[cfg(test)]
mod events_projection_tests {
    use super::*;
    use crate::yaml::cst::TreeBuilder;
    use crate::yaml::limits::Limits;

    #[test]
    fn anchor_index_is_built_once() {
        // Many merge keys and aliases, several lookups: one scan of the
        // document finds every anchor.
        let n = 300;
        let mut text = String::from("m0: &m0\n  k0: 0\n");
        for i in 1..n {
            text.push_str(&format!("m{i}: &m{i}\n  <<: *m{}\n  k{i}: {i}\n", i - 1));
        }
        text.push_str(&format!("use: *m{}\n", n - 1));
        let stream = Stream::parse(&text, &Options::new()).expect("parses");
        let doc = stream.documents().next().expect("one document");
        ANCHOR_SCANS.with(|scans| scans.set(0));
        for key in ["k0", "k150", "none"] {
            let path = Path::root().key("use").key(key);
            assert_eq!(doc.span_of(&path).is_some(), key != "none");
        }
        assert_eq!(ANCHOR_SCANS.with(std::cell::Cell::get), 1);
    }

    #[test]
    fn a_tree_that_does_not_project_is_an_internal_error() {
        // A well-formed document followed by a nested `Stream` node, a shape
        // the parser never builds: the projection fails after it has already
        // produced events.
        let mut builder = TreeBuilder::new("a".to_owned(), &Limits::new());
        builder.start_node(NodeKind::Stream).expect("stream");
        builder.start_node(NodeKind::Document).expect("document");
        let scalar = NodeKind::Scalar(ScalarStyle::Plain);
        builder.start_node(scalar).expect("scalar");
        builder
            .token(TokenKind::Plain, Span::new(0, 1))
            .expect("token");
        builder.finish_node().expect("end of scalar");
        builder.finish_node().expect("end of document");
        builder.start_node(NodeKind::Stream).expect("nested stream");
        builder.finish_node().expect("end of nested stream");
        builder.finish_node().expect("end of stream");
        let cst = builder.finish().expect("builds");
        assert!(project(&cst).is_err());

        let stream = Stream {
            cst,
            index: OnceLock::new(),
            options: Options::new(),
            anchors: OnceLock::new(),
        };
        let error = stream.events().expect_err("corrupt tree");
        assert!(matches!(
            error,
            YamlError::Syntax {
                kind: crate::yaml::error::SyntaxKind::Internal,
                ..
            }
        ));
    }
}
