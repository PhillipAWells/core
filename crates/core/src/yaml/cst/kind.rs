//! Kinds of CST nodes and tokens.

/// The presentation style of a scalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScalarStyle {
    /// An unquoted scalar.
    Plain,
    /// A `'single quoted'` scalar.
    SingleQuoted,
    /// A `"double quoted"` scalar.
    DoubleQuoted,
    /// A `|` literal block scalar.
    Literal,
    /// A `>` folded block scalar.
    Folded,
}

/// The kind of an interior CST node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NodeKind {
    /// The root: every document of the text.
    Stream,
    /// One document: directives, markers and the root node.
    Document,
    /// A `%` directive line.
    Directive,
    /// A block mapping.
    BlockMapping,
    /// A block sequence.
    BlockSequence,
    /// A `{ ... }` flow mapping.
    FlowMapping,
    /// A `[ ... ]` flow sequence.
    FlowSequence,
    /// One mapping entry: key, `:` and value.
    Entry,
    /// One sequence item: the `-` and its node.
    Item,
    /// A scalar in the given style.
    Scalar(ScalarStyle),
    /// An alias (`*name`).
    Alias,
    /// The anchor and tag properties in front of a node.
    Properties,
}

impl NodeKind {
    /// Returns `true` for the four collection kinds, the ones that count toward
    /// the depth limit.
    #[must_use]
    pub const fn is_collection(self) -> bool {
        matches!(
            self,
            Self::BlockMapping | Self::BlockSequence | Self::FlowMapping | Self::FlowSequence
        )
    }

    /// Returns `true` for a mapping entry or a sequence item.
    #[must_use]
    pub const fn is_entry(self) -> bool {
        matches!(self, Self::Entry | Self::Item)
    }
}

/// The kind of a CST token: a maximal piece of source text.
///
/// Tokens tile the whole text. Trivia kinds (`Whitespace`, `LineBreak`,
/// `Comment`, `ByteOrderMark`) are kept like any other token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TokenKind {
    /// Spaces and tabs.
    Whitespace,
    /// One line break: LF, CR or CRLF.
    LineBreak,
    /// A `#` comment up to, not including, the line break.
    Comment,
    /// A leading byte order mark.
    ByteOrderMark,
    /// The `---` marker.
    DocumentStart,
    /// The `...` marker.
    DocumentEnd,
    /// The text of a directive (`%YAML 1.2`).
    Directive,
    /// The `-` of a block sequence item.
    BlockEntry,
    /// The `?` of an explicit key.
    KeyIndicator,
    /// The `:` of a mapping value.
    ValueIndicator,
    /// `[`.
    FlowSequenceStart,
    /// `]`.
    FlowSequenceEnd,
    /// `{`.
    FlowMappingStart,
    /// `}`.
    FlowMappingEnd,
    /// `,`.
    FlowSeparator,
    /// An anchor (`&name`).
    Anchor,
    /// An alias (`*name`).
    Alias,
    /// A tag (`!!str`, `!local`, `!<uri>`).
    Tag,
    /// The text of a plain scalar.
    Plain,
    /// The text of a single-quoted scalar, quotes included.
    SingleQuoted,
    /// The text of a double-quoted scalar, quotes included.
    DoubleQuoted,
    /// The `|` or `>` header of a block scalar.
    BlockScalarHeader,
    /// The content lines of a block scalar.
    BlockScalarContent,
}

impl TokenKind {
    /// Returns `true` for whitespace, line breaks, comments and the byte order
    /// mark.
    #[must_use]
    pub const fn is_trivia(self) -> bool {
        matches!(
            self,
            Self::Whitespace | Self::LineBreak | Self::Comment | Self::ByteOrderMark
        )
    }
}
