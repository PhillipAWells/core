//! Cursor over the input text.
//!
//! The reader tracks the byte offset, the line and the column. The column
//! counts Unicode scalar values from the start of the line and is what the
//! scanner uses as indentation, so the byte order mark is zero-width wherever
//! it appears and a tab is one column. Line breaks are LF, CR and CRLF; CRLF
//! counts as one break.

/// The byte order mark character U+FEFF.
pub(crate) const BOM: char = '\u{feff}';

/// A cursor over `&str` that never panics: every access is checked.
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    text: &'a str,
    pos: usize,
    line: usize,
    column: usize,
    /// Characters consumed; counts the work done for the step-counter tests.
    #[cfg(test)]
    steps: usize,
}

/// Prints positions and the input length only, never the input text.
impl std::fmt::Debug for Reader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("len", &self.text.len())
            .field("pos", &self.pos)
            .field("line", &self.line)
            .field("column", &self.column)
            .finish()
    }
}

impl<'a> Reader<'a> {
    /// Creates a reader at the start of `text`.
    pub(crate) const fn new(text: &'a str) -> Self {
        Self {
            text,
            pos: 0,
            line: 0,
            column: 0,
            #[cfg(test)]
            steps: 0,
        }
    }

    /// Byte offset of the cursor.
    pub(crate) const fn pos(&self) -> usize {
        self.pos
    }

    /// 0-based line of the cursor.
    pub(crate) const fn line(&self) -> usize {
        self.line
    }

    /// 0-based column of the cursor in characters, byte order marks excluded.
    pub(crate) const fn column(&self) -> usize {
        self.column
    }

    /// Characters consumed so far (test builds only).
    #[cfg(test)]
    pub(crate) const fn steps(&self) -> usize {
        self.steps
    }

    /// Returns `true` at the end of the text.
    #[cfg(test)]
    pub(crate) const fn is_eof(&self) -> bool {
        self.pos >= self.text.len()
    }

    /// The text from the cursor to the end.
    pub(crate) fn rest(&self) -> &'a str {
        self.text.get(self.pos..).unwrap_or("")
    }

    /// The character at the cursor.
    pub(crate) fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// The byte `delta` bytes after the cursor.
    pub(crate) fn byte_at(&self, delta: usize) -> Option<u8> {
        self.text
            .as_bytes()
            .get(self.pos.checked_add(delta)?)
            .copied()
    }

    /// The byte just before the cursor.
    pub(crate) fn prev_byte(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos.checked_sub(1)?).copied()
    }

    /// Returns `true` when the cursor is at the end of the text or `delta` bytes
    /// after it is a space, a tab, LF, CR or the end of the text.
    pub(crate) fn blank_or_end_at(&self, delta: usize) -> bool {
        matches!(
            self.byte_at(delta),
            None | Some(b' ' | b'\t' | b'\n' | b'\r')
        )
    }

    /// Consumes one character and returns it.
    pub(crate) fn advance(&mut self) -> Option<char> {
        let c = self.peek()?;
        match c {
            '\r' => {
                self.line = self.line.saturating_add(1);
                self.column = 0;
            }
            '\n' => {
                // The LF of a CRLF belongs to the break the CR already counted.
                if self.prev_byte() != Some(b'\r') {
                    self.line = self.line.saturating_add(1);
                }
                self.column = 0;
            }
            BOM => {}
            _ => self.column = self.column.saturating_add(1),
        }
        self.pos = self.pos.saturating_add(c.len_utf8());
        #[cfg(test)]
        {
            self.steps = self.steps.saturating_add(1);
        }
        Some(c)
    }

    /// Consumes characters up to byte offset `end` (clamped to the text end).
    /// An `end` inside a character consumes the whole character.
    pub(crate) fn advance_to(&mut self, end: usize) {
        let end = end.min(self.text.len());
        while self.pos < end {
            if self.advance().is_none() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_lines_and_columns() {
        let mut r = Reader::new("ab\r\ncé\rd\ne");
        r.advance_to(2);
        assert_eq!((r.line(), r.column()), (0, 2));
        r.advance_to(4);
        assert_eq!((r.line(), r.column()), (1, 0));
        r.advance_to(7);
        assert_eq!((r.line(), r.column()), (1, 2));
        r.advance_to(8);
        assert_eq!((r.line(), r.column()), (2, 0));
        r.advance_to(100);
        assert_eq!((r.line(), r.column()), (3, 1));
        assert!(r.is_eof());
        assert_eq!(r.advance(), None);
    }

    #[test]
    fn split_crlf_counts_one_break() {
        let mut r = Reader::new("a\r\nb");
        r.advance_to(2);
        assert_eq!(r.line(), 1);
        r.advance_to(3);
        assert_eq!((r.line(), r.column()), (1, 0));
    }

    #[test]
    fn byte_order_mark_is_zero_width() {
        let mut r = Reader::new("\u{feff}a");
        assert_eq!(r.advance(), Some(BOM));
        assert_eq!((r.pos(), r.column()), (3, 0));
        assert_eq!(r.advance(), Some('a'));
        assert_eq!(r.column(), 1);
    }

    #[test]
    fn lookahead_is_checked() {
        let r = Reader::new("a b");
        assert_eq!(r.byte_at(1), Some(b' '));
        assert_eq!(r.byte_at(3), None);
        assert_eq!(r.byte_at(usize::MAX), None);
        assert_eq!(r.prev_byte(), None);
        assert!(r.blank_or_end_at(1));
        assert!(!r.blank_or_end_at(0));
        assert!(r.blank_or_end_at(9));
        assert_eq!(Reader::new("").peek(), None);
    }
}
