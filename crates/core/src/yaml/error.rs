//! Error type.
//!
//! [`YamlError`] carries a fixed reason and, where the input is at fault, the
//! [`Location`] of the problem. No error, `Display` or `Debug` output contains
//! input text, a key or a value.

use crate::yaml::span::Location;

/// Why the text is not well-formed YAML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SyntaxKind {
    /// A broken internal invariant; never expected for any input.
    #[error("internal invariant violated")]
    Internal,
    /// A construct the parser does not support.
    #[error("unsupported construct")]
    Unsupported,
    /// A character that cannot start or continue the construct.
    #[error("unexpected character")]
    UnexpectedCharacter,
    /// A token that is not allowed at this point of the grammar.
    #[error("unexpected token")]
    UnexpectedToken,
    /// A control character that YAML does not allow in a stream.
    #[error("control character not allowed")]
    ControlCharacter,
    /// A byte order mark anywhere but the start of the stream.
    #[error("byte order mark not at start of stream")]
    MisplacedByteOrderMark,
    /// A reserved indicator (`@` or a backtick) starting a plain scalar.
    #[error("reserved indicator")]
    ReservedIndicator,
    /// A tab used as indentation.
    #[error("tab used as indentation")]
    TabIndentation,
    /// Indentation that does not match the enclosing structure.
    #[error("invalid indentation")]
    BadIndentation,
    /// A quoted scalar without its closing quote.
    #[error("unterminated quoted scalar")]
    UnterminatedQuoted,
    /// A flow collection without its closing bracket.
    #[error("unterminated flow collection")]
    UnterminatedFlow,
    /// A closing bracket that does not match the open one.
    #[error("mismatched bracket")]
    MismatchedBracket,
    /// An escape sequence that is not valid in a double-quoted scalar.
    #[error("invalid escape sequence")]
    InvalidEscape,
    /// A document marker (`---` or `...`) inside a scalar.
    #[error("document marker inside scalar")]
    DocumentMarkerInScalar,
    /// An implicit key longer than 1024 characters.
    #[error("implicit key too long")]
    ImplicitKeyTooLong,
    /// An implicit key that spans more than one line.
    #[error("implicit key spans lines")]
    ImplicitKeyMultiline,
    /// A mapping key with no value indicator where one is required.
    #[error("missing mapping value")]
    MissingValue,
    /// Content after the end of a node or document where none is allowed.
    #[error("unexpected content after node")]
    TrailingContent,
    /// A malformed directive.
    #[error("invalid directive")]
    InvalidDirective,
    /// A `%YAML` directive repeated in one document.
    #[error("duplicate %YAML directive")]
    DuplicateDirective,
    /// A `%YAML` directive with a major version other than 1.
    #[error("unsupported YAML version")]
    UnsupportedVersion,
    /// A malformed tag.
    #[error("invalid tag")]
    InvalidTag,
    /// A tag handle with no `%TAG` directive.
    #[error("undefined tag handle")]
    UndefinedTagHandle,
    /// An empty or malformed anchor or alias name.
    #[error("invalid anchor name")]
    InvalidAnchorName,
    /// Properties (an anchor or tag) on an alias node.
    #[error("properties on alias")]
    PropertiesOnAlias,
    /// A malformed block scalar header.
    #[error("invalid block scalar header")]
    InvalidBlockScalarHeader,
    /// A block scalar whose indentation cannot be determined.
    #[error("invalid block scalar indentation")]
    InvalidBlockScalarIndent,
}

/// Which resource limit was exceeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum LimitKind {
    /// A text is larger than `max_bytes`: the input of a parse, or the output
    /// of the emitter, all its documents together.
    ///
    /// It displays as "text too large" in both cases.
    #[error("text too large")]
    Bytes,
    /// Collections nest deeper than `max_depth`; composing, emitting and the
    /// serde layer cap that depth at 256 (`Limits::MAX_COMPOSE_DEPTH`).
    ///
    /// Serializing to a value and deserializing from one also report it when
    /// tags directly inside other tags, each counted as a level, pass that
    /// depth. Serializing, and reading into a type, report it when one path
    /// from the root holds more than 1024 `Some` and newtype struct wrappers.
    #[error("nesting too deep")]
    Depth,
    /// More than `max_nodes` nodes would be composed: in one document for
    /// `parse` and `Document::value`, in the whole stream for `parse_all` and
    /// the typed stream readers.
    #[error("too many nodes")]
    Nodes,
    /// A scalar, or other text bounded like one, is larger than
    /// `max_scalar_bytes`, or alias expansion would copy more bytes (scalar
    /// text and resolved tags) than `max_bytes` allows: in one document for
    /// `parse` and `Document::value`, in the whole stream for `parse_all` and
    /// the typed stream readers.
    ///
    /// `max_scalar_bytes` bounds:
    ///
    /// - in parsing: a decoded scalar, an anchor, alias or tag token, and a
    ///   directive up to its last parameter;
    /// - in emitting: the decoded text of a string, the written text of a null,
    ///   bool or number, and a tag as it is written;
    /// - in the typed layer (feature `yaml-serde`): every string produced by
    ///   serializing to a value, field names, variant names and tag text
    ///   included, and every string value or key of a value that is deserialized
    ///   from (its tag text is not checked).
    ///
    /// The alias copy budget is `max_bytes`, not `max_scalar_bytes`: raising
    /// `max_scalar_bytes` does not lift it. Every alias to a tagged node is
    /// charged the tag's length again, since the tag is copied with it.
    #[error("scalar too large")]
    ScalarBytes,
    /// More than `max_documents` documents.
    #[error("too many documents")]
    Documents,
    /// More than `max_anchors` anchors.
    #[error("too many anchors")]
    Anchors,
    /// More than `max_tag_directives` `%TAG` directives in one document.
    #[error("too many tag directives")]
    TagDirectives,
    /// The syntax tree outgrew its 32-bit identifiers.
    #[error("syntax tree too large")]
    TreeSize,
}

/// Why well-formed YAML has no valid value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum SemanticKind {
    /// A construct the composer does not support.
    #[error("unsupported construct")]
    Unsupported,
    /// A mapping repeats a key.
    #[error("duplicate mapping key")]
    DuplicateKey,
    /// An alias names no anchor defined before it.
    #[error("unknown alias")]
    UnknownAlias,
    /// An alias refers to an anchor that is still open (its own ancestor).
    #[error("recursive alias")]
    RecursiveAlias,
    /// An explicit tag does not fit the scalar or collection it tags.
    #[error("tag does not match node")]
    TagMismatch,
    /// An integer literal outside `i64` and `u64`.
    #[error("integer out of range")]
    IntegerOutOfRange,
    /// A merge key whose value is not a mapping or a sequence of mappings.
    #[error("invalid merge key value")]
    BadMerge,
    /// The input holds a number of documents other than one where one is required.
    #[error("expected exactly one document")]
    ExpectedOneDocument,
}

/// Why bytes are not accepted as text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum EncodingKind {
    /// The bytes are not valid UTF-8.
    #[error("invalid UTF-8")]
    InvalidUtf8,
    /// The bytes start with a UTF-16 byte order mark.
    #[error("UTF-16 input not supported")]
    Utf16,
    /// The bytes start with a UTF-32 byte order mark.
    #[error("UTF-32 input not supported")]
    Utf32,
}

/// An error from parsing or composing YAML.
///
/// Every variant carries a fixed reason; those that point into the input also
/// carry the [`Location`]. `Display` and `Debug` never contain input text.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum YamlError {
    /// The text is not well-formed YAML.
    #[error("syntax error: {kind} at line {}, column {}", .at.position.line, .at.position.column)]
    Syntax {
        /// The reason.
        kind: SyntaxKind,
        /// Where the problem is.
        at: Location,
    },
    /// A resource limit was exceeded.
    #[error("limit exceeded: {limit} at line {}, column {}", .at.position.line, .at.position.column)]
    Limit {
        /// The limit.
        limit: LimitKind,
        /// Where the limit was hit.
        at: Location,
    },
    /// The document is well-formed but has no valid value.
    #[error("semantic error: {kind} at line {}, column {}", .at.position.line, .at.position.column)]
    Semantic {
        /// The reason.
        kind: SemanticKind,
        /// Where the problem is.
        at: Location,
    },
    /// The bytes are not accepted as text.
    #[error("encoding error: {kind}")]
    Encoding {
        /// The reason.
        kind: EncodingKind,
    },
}

impl YamlError {
    /// The class of the error: `syntax`, `limit`, `semantic` or `encoding`. A closed, value-free label.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::yaml::{Options, parse};
    ///
    /// let error = parse("a: [1\n", &Options::new()).unwrap_err();
    /// assert_eq!(error.kind(), "syntax");
    /// ```
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Syntax { .. } => "syntax",
            Self::Limit { .. } => "limit",
            Self::Semantic { .. } => "semantic",
            Self::Encoding { .. } => "encoding",
        }
    }

    /// Returns the location of the problem, or `None` for an encoding error.
    #[must_use]
    pub const fn location(&self) -> Option<Location> {
        match self {
            Self::Syntax { at, .. } | Self::Limit { at, .. } | Self::Semantic { at, .. } => {
                Some(*at)
            }
            Self::Encoding { .. } => None,
        }
    }
}
