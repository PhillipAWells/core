//! Source spans, line and column positions, and the line index.
//!
//! Offsets are byte offsets into the original text. Line breaks are LF, CR
//! and CRLF only (YAML 1.2); NEL, LS and PS are content. Columns are 1-based
//! and count Unicode scalar values; a leading byte order mark is zero-width
//! and a tab is one column.

/// The byte order mark character U+FEFF.
const BOM: char = '\u{feff}';

/// A half-open byte range `start..end` of the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Span {
    /// First byte of the range.
    pub start: usize,
    /// One past the last byte of the range.
    pub end: usize,
}

impl Span {
    /// Creates the span `start..end`.
    #[must_use]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// Returns the number of bytes covered, zero when `end <= start`.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Returns `true` when the span covers no bytes.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.end <= self.start
    }

    /// Returns the text the span covers, or `None` when it is out of range or
    /// does not fall on character boundaries.
    #[must_use]
    pub fn slice<'a>(&self, text: &'a str) -> Option<&'a str> {
        text.get(self.start..self.end)
    }
}

/// A 1-based line and column.
///
/// The column counts Unicode scalar values from the start of the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Position {
    /// 1-based line number.
    pub line: usize,
    /// 1-based column in Unicode scalar values.
    pub column: usize,
}

impl Position {
    /// Creates a position.
    #[must_use]
    pub const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// A byte span together with the position of its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Location {
    /// The byte range.
    pub span: Span,
    /// The line and column of `span.start`.
    pub position: Position,
}

impl Location {
    /// Creates a location from its parts.
    #[must_use]
    pub const fn new(span: Span, position: Position) -> Self {
        Self { span, position }
    }
}

/// Line start offsets of one text, for offset to line and column lookups.
///
/// The index stores only offsets; lookups take the text it was built from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    /// Byte offset of the first byte of every line; always starts with 0.
    starts: Vec<usize>,
}

impl LineIndex {
    /// Builds the index of `text` in time linear in its length.
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        let mut previous_cr = false;
        for (offset, byte) in text.bytes().enumerate() {
            let next = offset.saturating_add(1);
            match byte {
                b'\n' => {
                    if previous_cr {
                        // The LF completes a CRLF: the line starts after it, not after the CR.
                        if let Some(last) = starts.last_mut() {
                            *last = next;
                        }
                    } else {
                        starts.push(next);
                    }
                    previous_cr = false;
                }
                b'\r' => {
                    starts.push(next);
                    previous_cr = true;
                }
                _ => previous_cr = false,
            }
        }
        Self { starts }
    }

    /// Returns the number of lines, at least one (an empty text has one empty line).
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// Returns the byte offset where the 1-based `line` starts, or `None` when
    /// the line does not exist.
    #[must_use]
    pub fn line_start(&self, line: usize) -> Option<usize> {
        self.starts.get(line.checked_sub(1)?).copied()
    }

    /// Returns the line and column of the byte `offset` in `text`.
    ///
    /// `text` must be the text the index was built from. An offset past the end
    /// maps to the end of the text; an offset inside a multi-byte character maps
    /// to that character. A leading byte order mark counts zero columns, so the
    /// offsets of the mark and of the first character after it are both column 1.
    #[must_use]
    pub fn position(&self, text: &str, offset: usize) -> Position {
        let mut offset = offset.min(text.len());
        while !text.is_char_boundary(offset) {
            offset = offset.saturating_sub(1);
        }
        let line_index = self
            .starts
            .partition_point(|&start| start <= offset)
            .saturating_sub(1);
        let start = self.starts.get(line_index).copied().unwrap_or(0);
        let before = text.get(start..offset).unwrap_or("");
        let mut columns = before.chars().count();
        if start == 0 && offset > 0 && text.starts_with(BOM) {
            columns = columns.saturating_sub(1);
        }
        Position::new(line_index.saturating_add(1), columns.saturating_add(1))
    }

    /// Returns the location of `span` in `text`: the span and the position of
    /// its start.
    #[must_use]
    pub fn locate(&self, text: &str, span: Span) -> Location {
        Location::new(span, self.position(text, span.start))
    }
}
