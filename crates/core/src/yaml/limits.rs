//! Security limits.
//!
//! Every limit has a default (8 MiB of text, depth 64, 1 000 000 composed
//! nodes, 1 MiB per scalar, 10 000 documents, 10 000 anchors, 64 tag
//! directives) and callers may raise or lower each one. Values are clamped to
//! `u32::MAX`, so a 32-bit `usize` behaves like a 64-bit one.

/// Clamps a requested limit to `u32::MAX`; a 32-bit `usize` is returned unchanged.
///
/// The comparison runs in `u64` so it is never an absurd comparison on 32-bit targets.
const fn clamp(value: usize) -> usize {
    if value as u64 > u32::MAX as u64 {
        u32::MAX as usize
    } else {
        value
    }
}

/// Resource limits applied while parsing and composing, while emitting and by
/// the typed layer (feature `yaml-serde`).
///
/// - Parsing and composing apply every limit; `max_bytes` bounds the input and
///   the scalar and tag bytes that alias expansion copies. The per-document
///   entry points ([`parse`](crate::yaml::parse),
///   [`Document::value`](crate::yaml::Document::value)) count `max_nodes` and the
///   copied bytes per document; the stream entry points
///   ([`parse_all`](crate::yaml::parse_all) and, with feature `yaml-serde`,
///   `from_str_all` and `DocumentDeserializers`) count them across every
///   document of the stream. Composing caps `max_depth` at
///   [`MAX_COMPOSE_DEPTH`](Self::MAX_COMPOSE_DEPTH); parsing to a
///   [`Stream`](crate::yaml::Stream) does not.
/// - Emitting applies `max_bytes` and `max_nodes` to the whole output (all
///   documents together, as `parse_all` counts), `max_documents`, `max_depth`
///   (capped at [`MAX_COMPOSE_DEPTH`](Self::MAX_COMPOSE_DEPTH), so the text
///   composes under the same limits) and `max_scalar_bytes` (written tags
///   included); it writes no anchor or directive.
/// - Serializing to a value and deserializing from a value apply `max_depth`
///   (capped at 256), `max_nodes` and `max_scalar_bytes`. Both also count a tag
///   directly inside another tag as one level of depth (a single tag adds
///   none). Serializing, and reading text or a value into a type, allow at most
///   1024 `Some` and newtype struct wrappers on one path from the root, a fixed
///   ceiling that no builder changes.
///
/// [`LimitKind`](crate::yaml::LimitKind) says which limit was exceeded.
///
/// Callers may raise or lower every limit with the `with_*` builders; a value
/// above `u32::MAX` is clamped to `u32::MAX`. A limit of zero rejects any input
/// that needs the resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    max_bytes: usize,
    max_depth: usize,
    max_nodes: usize,
    max_scalar_bytes: usize,
    max_documents: usize,
    max_anchors: usize,
    max_tag_directives: usize,
}

impl Limits {
    /// Default text size limit (input of a parse, output of the emitter): 8 MiB.
    ///
    /// Memory: a [`Stream`](crate::yaml::Stream) holds a copy of the text and its
    /// syntax tree, whose records (`u32` offsets) take about 6 bytes per input
    /// byte for block-style configuration text and up to about 80 for dense
    /// flow text such as `[a,a,a]`, so an input at this limit needs up to
    /// several hundred MiB. The line index (8 bytes per line) is built on the
    /// first position or error location asked for.
    pub const DEFAULT_MAX_BYTES: usize = 8 * 1024 * 1024;
    /// Default collection nesting depth limit.
    pub const DEFAULT_MAX_DEPTH: usize = 64;
    /// The deepest collection nesting that composing to a [`Value`](crate::yaml::Value)
    /// or to a typed target accepts, and the deepest the emitter writes,
    /// whatever `max_depth` says: 256.
    ///
    /// Dropping, cloning, comparing and hashing a `Value` (and the duplicate-key
    /// check of the composer) recurse once per nesting level, so this cap bounds
    /// their stack use. It matches the depth cap of the typed layer.
    pub const MAX_COMPOSE_DEPTH: usize = 256;
    /// Default composed node limit.
    pub const DEFAULT_MAX_NODES: usize = 1_000_000;
    /// Default decoded scalar size limit: 1 MiB.
    pub const DEFAULT_MAX_SCALAR_BYTES: usize = 1024 * 1024;
    /// Default document count limit.
    pub const DEFAULT_MAX_DOCUMENTS: usize = 10_000;
    /// Default anchor count limit.
    pub const DEFAULT_MAX_ANCHORS: usize = 10_000;
    /// Default `%TAG` directive count limit per document.
    pub const DEFAULT_MAX_TAG_DIRECTIVES: usize = 64;

    /// Creates the default limits.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            max_bytes: Self::DEFAULT_MAX_BYTES,
            max_depth: Self::DEFAULT_MAX_DEPTH,
            max_nodes: Self::DEFAULT_MAX_NODES,
            max_scalar_bytes: Self::DEFAULT_MAX_SCALAR_BYTES,
            max_documents: Self::DEFAULT_MAX_DOCUMENTS,
            max_anchors: Self::DEFAULT_MAX_ANCHORS,
            max_tag_directives: Self::DEFAULT_MAX_TAG_DIRECTIVES,
        }
    }

    /// Returns the limits with the text size limit (bytes of the parsed input
    /// or of the emitted output) set to `n`.
    ///
    /// Composing also charges the scalar and tag bytes that alias expansion
    /// copies against `n`: per document for [`parse`](crate::yaml::parse) and
    /// [`Document::value`](crate::yaml::Document::value), across the whole stream
    /// for [`parse_all`](crate::yaml::parse_all) and the typed stream readers.
    #[must_use]
    pub const fn with_max_bytes(mut self, n: usize) -> Self {
        self.max_bytes = clamp(n);
        self
    }

    /// Returns the limits with the collection nesting depth limit set to `n`.
    ///
    /// Parsing to a [`Stream`](crate::yaml::Stream) is iterative and accepts any
    /// depth up to `n`. Composing a document (to a [`Value`](crate::yaml::Value) or
    /// a typed target) applies the smaller of `n` and
    /// [`MAX_COMPOSE_DEPTH`](Self::MAX_COMPOSE_DEPTH), because the
    /// operations on a composed `Value` recurse per level; a stack of a few
    /// hundred KiB holds a value at that cap. Emitting applies the same cap,
    /// so emitted text composes under the same limits. A `Value` built by hand deeper
    /// than the cap needs a stack to match when it is dropped, cloned or
    /// compared.
    #[must_use]
    pub const fn with_max_depth(mut self, n: usize) -> Self {
        self.max_depth = clamp(n);
        self
    }

    /// Returns the limits with the composed node limit (alias expansions and
    /// merged entries included) set to `n`.
    ///
    /// [`parse`](crate::yaml::parse) and [`Document::value`](crate::yaml::Document::value)
    /// apply it per document; [`parse_all`](crate::yaml::parse_all) and the typed
    /// stream readers apply it to the sum over every document of the stream.
    #[must_use]
    pub const fn with_max_nodes(mut self, n: usize) -> Self {
        self.max_nodes = clamp(n);
        self
    }

    /// Returns the limits with the decoded scalar size limit (bytes) set to `n`.
    #[must_use]
    pub const fn with_max_scalar_bytes(mut self, n: usize) -> Self {
        self.max_scalar_bytes = clamp(n);
        self
    }

    /// Returns the limits with the document count limit set to `n`.
    #[must_use]
    pub const fn with_max_documents(mut self, n: usize) -> Self {
        self.max_documents = clamp(n);
        self
    }

    /// Returns the limits with the anchor count limit set to `n`.
    #[must_use]
    pub const fn with_max_anchors(mut self, n: usize) -> Self {
        self.max_anchors = clamp(n);
        self
    }

    /// Returns the limits with the `%TAG` directive count limit set to `n`.
    #[must_use]
    pub const fn with_max_tag_directives(mut self, n: usize) -> Self {
        self.max_tag_directives = clamp(n);
        self
    }

    /// Returns the text size limit in bytes.
    #[must_use]
    pub const fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Returns the collection nesting depth limit.
    #[must_use]
    pub const fn max_depth(&self) -> usize {
        self.max_depth
    }

    /// Returns the composed node limit.
    #[must_use]
    pub const fn max_nodes(&self) -> usize {
        self.max_nodes
    }

    /// Returns the decoded scalar size limit in bytes.
    #[must_use]
    pub const fn max_scalar_bytes(&self) -> usize {
        self.max_scalar_bytes
    }

    /// Returns the document count limit.
    #[must_use]
    pub const fn max_documents(&self) -> usize {
        self.max_documents
    }

    /// Returns the anchor count limit.
    #[must_use]
    pub const fn max_anchors(&self) -> usize {
        self.max_anchors
    }

    /// Returns the `%TAG` directive count limit.
    #[must_use]
    pub const fn max_tag_directives(&self) -> usize {
        self.max_tag_directives
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::new()
    }
}
