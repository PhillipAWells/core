//! Scanner tokens and the contract between the scanner and its concern modules.
//!
//! A [`Token`] is a kind and a byte span. The texts of all tokens of a scan,
//! in order, concatenate to the input exactly: trivia (whitespace, line breaks,
//! comments, the byte order mark) are tokens, and synthesised structure tokens
//! have an empty span.

use crate::yaml::error::{LimitKind, SyntaxKind};
use crate::yaml::span::Span;

/// What a token is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TokenKind {
    /// The byte order mark U+FEFF (trivia).
    Bom,
    /// A run of spaces and tabs (trivia).
    Whitespace,
    /// One line break: LF, CR or CRLF (trivia).
    LineBreak,
    /// A comment from `#` to the end of the line, break excluded (trivia).
    Comment,
    /// The end of the stream; empty span at the end of the text.
    StreamEnd,
    /// `---` at column 0.
    DocumentStart,
    /// `...` at column 0.
    DocumentEnd,
    /// A `%` directive line, comment excluded.
    Directive,
    /// Synthesised (empty): a block sequence starts here.
    BlockSequenceStart,
    /// Synthesised (empty): a block mapping starts here.
    BlockMappingStart,
    /// Synthesised (empty): the innermost open block collection ends here.
    BlockEnd,
    /// `-` followed by whitespace or the end of the line.
    BlockEntry,
    /// An explicit key indicator `?`.
    Key,
    /// Synthesised (empty): the scalar or flow collection that follows is an
    /// implicit key. Inserted before the key once its `:` is found.
    ImplicitKey,
    /// A value indicator `:`.
    Value,
    /// `[`.
    FlowSequenceStart,
    /// `]`.
    FlowSequenceEnd,
    /// `{`.
    FlowMappingStart,
    /// `}`.
    FlowMappingEnd,
    /// `,`.
    FlowEntry,
    /// `&name`.
    Anchor,
    /// `*name`.
    Alias,
    /// A tag: `!`, `!suffix`, `!!suffix`, `!handle!suffix` or `!<uri>`.
    Tag,
    /// A plain scalar, line folding included, trailing whitespace excluded.
    Plain,
    /// A single-quoted scalar with its quotes.
    SingleQuoted,
    /// A double-quoted scalar with its quotes.
    DoubleQuoted,
    /// A literal block scalar (`|`): header and body.
    Literal,
    /// A folded block scalar (`>`): header and body.
    Folded,
}

impl TokenKind {
    /// Returns `true` for tokens that carry no syntax: whitespace, line breaks,
    /// comments and the byte order mark.
    pub(crate) const fn is_trivia(self) -> bool {
        matches!(
            self,
            Self::Bom | Self::Whitespace | Self::LineBreak | Self::Comment
        )
    }

    /// Returns `true` for tokens the scanner invents; their span is empty.
    pub(crate) const fn is_synthetic(self) -> bool {
        matches!(
            self,
            Self::BlockSequenceStart | Self::BlockMappingStart | Self::BlockEnd | Self::ImplicitKey
        )
    }
}

/// A token: its kind and the byte range of the input it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token {
    /// What the token is.
    pub(crate) kind: TokenKind,
    /// The bytes it covers; empty for synthesised tokens and `StreamEnd`.
    pub(crate) span: Span,
}

impl Token {
    /// Creates a token.
    pub(crate) const fn new(kind: TokenKind, start: usize, end: usize) -> Self {
        Self {
            kind,
            span: Span::new(start, end),
        }
    }

    /// Returns the covered text, or `None` when the span does not fit `text`.
    #[cfg(test)]
    pub(crate) fn text<'a>(&self, text: &'a str) -> Option<&'a str> {
        self.span.slice(text)
    }
}

/// Why a concern function failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    /// The text is not well-formed.
    Syntax(SyntaxKind),
    /// A resource limit was exceeded.
    Limit(LimitKind),
}

/// A failure of a concern function: the reason and the byte offset it points at.
///
/// The scanner turns it into a `YamlError` with the line and column of `offset`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ScanError {
    /// What went wrong.
    pub(crate) reason: Reason,
    /// Byte offset of the problem in the scanned text.
    pub(crate) offset: usize,
}

impl ScanError {
    /// A syntax failure at `offset`.
    pub(crate) const fn syntax(kind: SyntaxKind, offset: usize) -> Self {
        Self {
            reason: Reason::Syntax(kind),
            offset,
        }
    }

    /// A limit failure at `offset`.
    pub(crate) const fn limit(kind: LimitKind, offset: usize) -> Self {
        Self {
            reason: Reason::Limit(kind),
            offset,
        }
    }
}

/// What the scanner tells a concern function besides the text and the offset.
///
/// This is the whole "indentation hint" of the dispatch contract: concern
/// functions are pure over `&str`, an offset and a `Hint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Hint {
    /// Indentation of the enclosing block collection, `-1` outside any. A
    /// continuation line of a multi-line scalar must be indented more than this.
    pub(crate) indent: i64,
    /// Whether the scalar is inside a flow collection.
    pub(crate) in_flow: bool,
    /// Whether the previous significant token was a quoted scalar or a flow
    /// collection end (a JSON-like node, after which `:` needs no space).
    pub(crate) json_like: bool,
    /// Limit for decoded scalars and for the length of anchors, aliases and tags.
    pub(crate) max_scalar_bytes: usize,
}
