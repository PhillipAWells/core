//! Scanner: text to a contiguous token stream.
//!
//! The scanner turns the input into [`Token`]s whose spans tile the input
//! without gap or overlap (trivia included), so concatenating the token texts
//! reproduces the input. It keeps an indentation stack, the flow depth and the
//! simple-key candidates, and synthesises empty structure tokens
//! (`BlockSequenceStart`, `BlockMappingStart`, `BlockEnd`, `ImplicitKey`).
//! The design is the well-known token scanner with possible simple keys, at
//! most one per flow level; a candidate is promoted by inserting an
//! `ImplicitKey` token (and a `BlockMappingStart` when the column opens a
//! mapping) in front of the already scanned key, without re-scanning it.
//!
//! The scanner is iterative and never recurses on input depth. Scalars,
//! properties and directives are scanned by the concern modules `plain`,
//! `quoted`, `block_scalar` and `props`, through the contract documented in
//! `docs/spec-scanner.md`: `scan_*(text, start, hint)` returns one token,
//! `decode_*(raw, hint)` returns the decoded text, both pure.

pub(crate) mod block_scalar;
pub(crate) mod plain;
mod props;
pub(crate) mod quoted;
mod reader;
pub(crate) mod token;
mod trivia;

use std::collections::VecDeque;

use crate::yaml::error::{LimitKind, SyntaxKind, YamlError};
use crate::yaml::limits::Limits;
use crate::yaml::span::{LineIndex, Span};
use candidates::SimpleKeys;
use reader::{BOM, Reader};
use token::{Hint, Reason, ScanError, Token, TokenKind};
use trivia::{break_len, is_printable, scan_comment, scan_whitespace};

/// An implicit key is at most this many characters long (YAML 1.2).
const MAX_IMPLICIT_KEY: usize = 1024;

/// A concern function that scans one token.
type ScanFn = fn(&str, usize, Hint) -> Result<Token, ScanError>;

/// A place where a simple key may start.
#[derive(Debug, Clone, Copy)]
struct SimpleKey {
    /// Flow level the candidate belongs to, `0` for the block context.
    level: usize,
    /// Number of the token the key starts with, counted from the stream start.
    token_number: usize,
    /// Byte offset of the key.
    pos: usize,
    /// 0-based line of the key.
    line: usize,
    /// 0-based column of the key.
    column: usize,
    /// The key must be followed by `:` (block context, at the block indent).
    required: bool,
    /// Offset of a tab in the whitespace in front of the key, which cannot
    /// then indent a block collection.
    tab: Option<usize>,
}

/// The candidate container. A module of its own keeps the deque out of the
/// scanner's reach, so test builds count every candidate it hands out.
mod candidates {
    use std::collections::VecDeque;

    use super::SimpleKey;

    /// The candidates, oldest first.
    #[derive(Default)]
    pub(super) struct SimpleKeys {
        keys: VecDeque<SimpleKey>,
        /// Candidates examined or removed one by one.
        #[cfg(test)]
        visits: std::cell::Cell<usize>,
    }

    impl SimpleKeys {
        /// Records one candidate handed out; does nothing outside tests.
        fn visit(&self) {
            #[cfg(test)]
            self.visits.set(self.visits.get().saturating_add(1));
        }

        /// The only way to read candidates; each one yielded is counted.
        fn iter(&self) -> impl DoubleEndedIterator<Item = &SimpleKey> {
            self.keys.iter().inspect(|_| self.visit())
        }

        pub(super) fn oldest(&self) -> Option<SimpleKey> {
            self.iter().next().copied()
        }

        pub(super) fn newest(&self) -> Option<SimpleKey> {
            self.iter().next_back().copied()
        }

        pub(super) fn push_newest(&mut self, key: SimpleKey) {
            self.keys.push_back(key);
        }

        pub(super) fn pop_oldest(&mut self) -> Option<SimpleKey> {
            self.keys.pop_front().inspect(|_| self.visit())
        }

        pub(super) fn pop_newest(&mut self) -> Option<SimpleKey> {
            self.keys.pop_back().inspect(|_| self.visit())
        }

        pub(super) fn clear(&mut self) {
            self.keys.clear();
        }

        #[cfg(test)]
        pub(super) fn visits(&self) -> usize {
            self.visits.get()
        }
    }
}

/// The token scanner.
pub(crate) struct Scanner<'a> {
    text: &'a str,
    reader: Reader<'a>,
    max_depth: usize,
    max_scalar_bytes: usize,
    /// Indentation of the innermost block collection, `-1` outside any.
    indent: i64,
    /// Indentations of the enclosing block collections.
    indents: Vec<i64>,
    flow_level: usize,
    simple_key_allowed: bool,
    /// The live candidates, at most one per flow level, ordered by level;
    /// levels without one take no entry. A level's candidate is saved before
    /// any deeper level opens and cannot be replaced while one is open, so
    /// this is also age order: token number and position increase from front
    /// to back. Hence only the front can be at the queue head or be required
    /// (block context), and the stale candidates are a prefix.
    simple_keys: SimpleKeys,
    /// Scanned tokens not yet handed out.
    queue: VecDeque<Token>,
    /// Number of tokens handed out.
    tokens_taken: usize,
    /// A byte order mark may start here (stream start, after `...`).
    bom_allowed: bool,
    /// The last significant token was a quoted scalar or a flow collection end.
    json_like: bool,
    /// The last candidate dropped as too long or multi-line, for the error of a
    /// `:` that then has no key.
    dropped: Option<(SyntaxKind, usize)>,
    /// Offset of a tab in the whitespace since the last line start or
    /// significant token (block context).
    tab_ws: Option<usize>,
    /// The `tab_ws` of the token being fetched.
    tab_token: Option<usize>,
    /// The last significant token was a block scalar, so the lines after it
    /// that hold only whitespace belong to its trailing empty lines.
    after_block_scalar: bool,
    /// The stream end was queued, or scanning failed.
    finished: bool,
    pending_error: Option<YamlError>,
    #[cfg(test)]
    fetches: usize,
}

/// Prints positions and counts only, never the input text or token text.
impl std::fmt::Debug for Scanner<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scanner")
            .field("len", &self.text.len())
            .field("pos", &self.reader.pos())
            .field("indent", &self.indent)
            .field("flow_level", &self.flow_level)
            .field("queued", &self.queue.len())
            .field("tokens_taken", &self.tokens_taken)
            .field("finished", &self.finished)
            .finish()
    }
}

impl<'a> Scanner<'a> {
    /// Creates a scanner over `text`.
    ///
    /// # Errors
    ///
    /// Returns `Limit(Bytes)` when the text is longer than `limits.max_bytes()`.
    pub(crate) fn new(text: &'a str, limits: &Limits) -> Result<Self, YamlError> {
        if text.len() > limits.max_bytes() {
            return Err(error_at(text, Reason::Limit(LimitKind::Bytes), 0));
        }
        Ok(Self {
            text,
            reader: Reader::new(text),
            max_depth: limits.max_depth(),
            max_scalar_bytes: limits.max_scalar_bytes(),
            indent: -1,
            indents: Vec::new(),
            flow_level: 0,
            simple_key_allowed: true,
            simple_keys: SimpleKeys::default(),
            queue: VecDeque::new(),
            tokens_taken: 0,
            bom_allowed: true,
            json_like: false,
            dropped: None,
            tab_ws: None,
            tab_token: None,
            after_block_scalar: false,
            finished: false,
            pending_error: None,
            #[cfg(test)]
            fetches: 0,
        })
    }

    /// Work done so far: fetch calls plus characters consumed (test builds only).
    #[cfg(test)]
    pub(crate) const fn steps(&self) -> usize {
        self.fetches.saturating_add(self.reader.steps())
    }

    /// Returns the next token, `None` after the `StreamEnd` token.
    ///
    /// After an error the tokens already complete are returned first, then the
    /// error, then `None`.
    ///
    /// # Errors
    ///
    /// Returns the first syntax or limit error of the text.
    pub(crate) fn next_token(&mut self) -> Result<Option<Token>, YamlError> {
        loop {
            if !self.queue.is_empty() && !self.head_may_get_key() {
                self.tokens_taken = self.tokens_taken.saturating_add(1);
                return Ok(self.queue.pop_front());
            }
            if self.finished {
                return match self.pending_error.take() {
                    Some(error) => Err(error),
                    None => Ok(None),
                };
            }
            if let Err(error) = self.fetch_next_token() {
                self.finished = true;
                self.pending_error = Some(error);
                self.simple_keys.clear();
            }
        }
    }

    /// Returns `true` while the first queued token may still get an
    /// `ImplicitKey` (and `BlockMappingStart`) inserted in front of it.
    fn head_may_get_key(&self) -> bool {
        self.simple_keys
            .oldest()
            .is_some_and(|key| key.token_number == self.tokens_taken)
    }

    // ---- errors ----------------------------------------------------------

    fn syntax(&self, kind: SyntaxKind, offset: usize) -> YamlError {
        error_at(self.text, Reason::Syntax(kind), offset)
    }

    fn convert(&self, error: ScanError) -> YamlError {
        error_at(self.text, error.reason, error.offset)
    }

    // ---- fetching --------------------------------------------------------

    fn fetch_next_token(&mut self) -> Result<(), YamlError> {
        #[cfg(test)]
        {
            self.fetches = self.fetches.saturating_add(1);
        }
        self.stale_simple_keys()?;
        let Some(c) = self.reader.peek() else {
            return self.fetch_stream_end();
        };
        match c {
            ' ' | '\t' => self.fetch_whitespace(),
            '\n' | '\r' => {
                self.fetch_line_break();
                Ok(())
            }
            '#' => self.fetch_comment(),
            BOM => self.fetch_bom(),
            _ => self.fetch_significant(c),
        }
    }

    fn fetch_stream_end(&mut self) -> Result<(), YamlError> {
        self.unroll_indent(-1);
        if let Some(key) = self.simple_keys.oldest().filter(|key| key.required) {
            return Err(self.syntax(SyntaxKind::MissingValue, key.pos));
        }
        self.simple_keys.clear();
        let end = self.text.len();
        self.queue
            .push_back(Token::new(TokenKind::StreamEnd, end, end));
        self.finished = true;
        Ok(())
    }

    fn fetch_whitespace(&mut self) -> Result<(), YamlError> {
        let start = self.reader.pos();
        let end = scan_whitespace(self.text, start);
        let tab = self
            .text
            .get(start..end)
            .and_then(|run| run.find('\t'))
            .map(|offset| start.saturating_add(offset));
        if self.flow_level == 0 {
            if self.reader.column() == 0
                && let Some(tab) = tab
            {
                let next = self.text.get(end..).and_then(|rest| rest.chars().next());
                let content = !matches!(next, None | Some('\n' | '\r' | '#'));
                // Indentation is spaces only: the empty lines after a block
                // scalar and the content lines of a block collection cannot
                // start with a tab. A tab before the content of the top
                // level (a flow node) separates.
                let leading = tab == start;
                if self.after_block_scalar || (content && leading && self.indent >= 0) {
                    return Err(self.syntax(SyntaxKind::TabIndentation, tab));
                }
            }
            if tab.is_some() {
                self.tab_ws = tab;
            }
        }
        self.push_advance(TokenKind::Whitespace, start, end);
        Ok(())
    }

    fn fetch_line_break(&mut self) {
        let start = self.reader.pos();
        let end = start.saturating_add(break_len(self.text, start));
        self.push_advance(TokenKind::LineBreak, start, end);
        self.tab_ws = None;
        if self.flow_level == 0 {
            self.simple_key_allowed = true;
        }
    }

    fn fetch_comment(&mut self) -> Result<(), YamlError> {
        let start = self.reader.pos();
        // A comment starts a line or follows whitespace.
        let after_white =
            self.reader.column() == 0 || matches!(self.reader.prev_byte(), Some(b' ' | b'\t'));
        if !after_white {
            return Err(self.syntax(SyntaxKind::UnexpectedCharacter, start));
        }
        let end = scan_comment(self.text, start).map_err(|error| self.convert(error))?;
        self.push_advance(TokenKind::Comment, start, end);
        Ok(())
    }

    fn fetch_bom(&mut self) -> Result<(), YamlError> {
        let start = self.reader.pos();
        if !(self.bom_allowed && self.reader.column() == 0) {
            return Err(self.syntax(SyntaxKind::MisplacedByteOrderMark, start));
        }
        self.bom_allowed = false;
        self.push_advance(TokenKind::Bom, start, start.saturating_add(BOM.len_utf8()));
        Ok(())
    }

    /// Dispatches on the first character of a token that carries syntax.
    fn fetch_significant(&mut self, c: char) -> Result<(), YamlError> {
        let json_like = std::mem::take(&mut self.json_like);
        self.tab_token = self.tab_ws.take();
        self.after_block_scalar = false;
        self.bom_allowed = false;
        let start = self.reader.pos();
        if !is_printable(c) {
            return Err(self.syntax(SyntaxKind::ControlCharacter, start));
        }
        let column = self.column();
        self.unroll_indent(column);
        if column == 0 {
            let rest = self.reader.rest();
            if rest.starts_with("---") && self.reader.blank_or_end_at(3) {
                return self.fetch_document_marker(TokenKind::DocumentStart);
            }
            if rest.starts_with("...") && self.reader.blank_or_end_at(3) {
                return self.fetch_document_marker(TokenKind::DocumentEnd);
            }
            if c == '%' && self.flow_level == 0 {
                self.remove_simple_key()?;
                self.dropped = None;
                self.simple_key_allowed = false;
                return self.fetch_with(props::scan_directive, json_like);
            }
        }
        let follows = self.indicator_follows();
        match c {
            '[' => self.fetch_flow_start(TokenKind::FlowSequenceStart),
            '{' => self.fetch_flow_start(TokenKind::FlowMappingStart),
            ']' => self.fetch_flow_end(TokenKind::FlowSequenceEnd),
            '}' => self.fetch_flow_end(TokenKind::FlowMappingEnd),
            ',' => {
                self.remove_simple_key()?;
                self.dropped = None;
                self.simple_key_allowed = true;
                self.push_advance(TokenKind::FlowEntry, start, start.saturating_add(1));
                Ok(())
            }
            '-' if follows => self.fetch_block_entry(),
            '?' if follows => self.fetch_key(),
            ':' if follows || (self.flow_level > 0 && json_like) => self.fetch_value(),
            '*' => self.fetch_property(props::scan_alias, json_like),
            '&' => self.fetch_property(props::scan_anchor, json_like),
            '!' => self.fetch_property(props::scan_tag, json_like),
            '|' | '>' if self.flow_level == 0 => {
                self.remove_simple_key()?;
                self.fetch_with(block_scalar::scan_block_scalar, json_like)?;
                self.after_block_scalar = true;
                self.simple_key_allowed = true;
                Ok(())
            }
            '\'' => self.fetch_quoted(quoted::scan_single_quoted, json_like),
            '"' => self.fetch_quoted(quoted::scan_double_quoted, json_like),
            _ => self.fetch_property(plain::scan_plain, json_like),
        }
    }

    fn fetch_document_marker(&mut self, kind: TokenKind) -> Result<(), YamlError> {
        self.unroll_indent(-1);
        self.dropped = None;
        self.remove_simple_key()?;
        self.simple_key_allowed = false;
        let start = self.reader.pos();
        self.push_advance(kind, start, start.saturating_add(3));
        self.bom_allowed = kind == TokenKind::DocumentEnd;
        Ok(())
    }

    fn fetch_flow_start(&mut self, kind: TokenKind) -> Result<(), YamlError> {
        let start = self.reader.pos();
        self.save_simple_key()?;
        let levels = self.indents.len().saturating_add(self.flow_level);
        if levels >= self.max_depth {
            return Err(error_at(self.text, Reason::Limit(LimitKind::Depth), start));
        }
        self.flow_level = self.flow_level.saturating_add(1);
        self.simple_key_allowed = true;
        self.push_advance(kind, start, start.saturating_add(1));
        Ok(())
    }

    fn fetch_flow_end(&mut self, kind: TokenKind) -> Result<(), YamlError> {
        let start = self.reader.pos();
        self.remove_simple_key()?;
        self.flow_level = self.flow_level.saturating_sub(1);
        self.simple_key_allowed = false;
        self.json_like = true;
        self.push_advance(kind, start, start.saturating_add(1));
        Ok(())
    }

    fn fetch_block_entry(&mut self) -> Result<(), YamlError> {
        let start = self.reader.pos();
        if self.flow_level > 0 || !self.simple_key_allowed {
            return Err(self.syntax(SyntaxKind::UnexpectedToken, start));
        }
        let column = self.column();
        self.roll_indent(column, None, TokenKind::BlockSequenceStart)?;
        self.remove_simple_key()?;
        self.dropped = None;
        self.simple_key_allowed = true;
        self.push_advance(TokenKind::BlockEntry, start, start.saturating_add(1));
        Ok(())
    }

    fn fetch_key(&mut self) -> Result<(), YamlError> {
        let start = self.reader.pos();
        if self.flow_level == 0 {
            if !self.simple_key_allowed {
                return Err(self.syntax(SyntaxKind::UnexpectedToken, start));
            }
            let column = self.column();
            self.roll_indent(column, None, TokenKind::BlockMappingStart)?;
        }
        self.remove_simple_key()?;
        self.dropped = None;
        self.simple_key_allowed = self.flow_level == 0;
        self.push_advance(TokenKind::Key, start, start.saturating_add(1));
        Ok(())
    }

    fn fetch_value(&mut self) -> Result<(), YamlError> {
        let start = self.reader.pos();
        let dropped = self.dropped.take();
        if let Some(key) = self.take_simple_key() {
            self.insert_token(
                key.token_number,
                Token::new(TokenKind::ImplicitKey, key.pos, key.pos),
            )?;
            let column = i64::try_from(key.column).unwrap_or(i64::MAX);
            self.roll_indent(column, Some(key), TokenKind::BlockMappingStart)?;
            self.simple_key_allowed = false;
        } else {
            if self.flow_level == 0 {
                if !self.simple_key_allowed {
                    let (kind, at) = dropped.unwrap_or((SyntaxKind::UnexpectedToken, start));
                    return Err(self.syntax(kind, at));
                }
                let column = self.column();
                self.roll_indent(column, None, TokenKind::BlockMappingStart)?;
            }
            self.simple_key_allowed = self.flow_level == 0;
        }
        self.push_advance(TokenKind::Value, start, start.saturating_add(1));
        Ok(())
    }

    /// Anchors, aliases, tags and plain scalars: may start a simple key, none
    /// can start another one right after.
    fn fetch_property(&mut self, scan: ScanFn, json_like: bool) -> Result<(), YamlError> {
        self.save_simple_key()?;
        self.fetch_with(scan, json_like)?;
        self.simple_key_allowed = false;
        Ok(())
    }

    fn fetch_quoted(&mut self, scan: ScanFn, json_like: bool) -> Result<(), YamlError> {
        self.fetch_property(scan, json_like)?;
        self.json_like = true;
        Ok(())
    }

    /// Runs a concern function at the cursor, checks its token and queues it.
    fn fetch_with(&mut self, scan: ScanFn, json_like: bool) -> Result<(), YamlError> {
        let start = self.reader.pos();
        let hint = Hint {
            indent: self.indent,
            in_flow: self.flow_level > 0,
            json_like,
            max_scalar_bytes: self.max_scalar_bytes,
        };
        let token = scan(self.text, start, hint).map_err(|error| self.convert(error))?;
        let valid = token.span.start == start
            && token.span.end > start
            && token.span.end <= self.text.len()
            && self.text.is_char_boundary(token.span.end)
            && !token.kind.is_trivia()
            && !token.kind.is_synthetic();
        if !valid {
            return Err(self.syntax(SyntaxKind::Internal, start));
        }
        self.reader.advance_to(token.span.end);
        self.queue.push_back(token);
        Ok(())
    }

    /// Queues a token for `start..end` and moves the cursor past it.
    fn push_advance(&mut self, kind: TokenKind, start: usize, end: usize) {
        self.reader.advance_to(end);
        self.queue.push_back(Token::new(kind, start, end));
    }

    // ---- indentation -----------------------------------------------------

    fn column(&self) -> i64 {
        i64::try_from(self.reader.column()).unwrap_or(i64::MAX)
    }

    /// Opens a block collection when `column` is deeper than the current
    /// indentation. The token goes in front of `at`'s token when given, else
    /// at the cursor.
    fn roll_indent(
        &mut self,
        column: i64,
        at: Option<SimpleKey>,
        kind: TokenKind,
    ) -> Result<(), YamlError> {
        if self.flow_level > 0 {
            return Ok(());
        }
        // A tab in the leading whitespace counts as one column, so a line that
        // reaches the current indentation through a tab is checked as well.
        let tab = match at {
            Some(key) => key.tab,
            None => self.tab_token,
        };
        if let Some(tab) = tab {
            return Err(self.syntax(SyntaxKind::TabIndentation, tab));
        }
        if self.indent >= column {
            return Ok(());
        }
        let offset = at.map_or(self.reader.pos(), |key| key.pos);
        if self.indents.len() >= self.max_depth {
            return Err(error_at(self.text, Reason::Limit(LimitKind::Depth), offset));
        }
        self.indents.push(self.indent);
        self.indent = column;
        let token = Token::new(kind, offset, offset);
        match at {
            Some(key) => self.insert_token(key.token_number, token),
            None => {
                self.queue.push_back(token);
                Ok(())
            }
        }
    }

    /// Closes the block collections indented deeper than `column`.
    fn unroll_indent(&mut self, column: i64) {
        if self.flow_level > 0 {
            return;
        }
        while self.indent > column {
            let pos = self.reader.pos();
            self.queue
                .push_back(Token::new(TokenKind::BlockEnd, pos, pos));
            self.indent = self.indents.pop().unwrap_or(-1);
        }
    }

    /// Inserts `token` in front of the queued token number `number`.
    fn insert_token(&mut self, number: usize, token: Token) -> Result<(), YamlError> {
        let index = number.checked_sub(self.tokens_taken);
        match index {
            Some(index) if index <= self.queue.len() => {
                self.queue.insert(index, token);
                Ok(())
            }
            _ => Err(self.syntax(SyntaxKind::Internal, token.span.start)),
        }
    }

    // ---- simple keys -----------------------------------------------------

    /// Removes and returns the candidate of the current level.
    fn take_simple_key(&mut self) -> Option<SimpleKey> {
        // No deeper level has a candidate here, so the current one's is last.
        match self.simple_keys.newest() {
            Some(key) if key.level == self.flow_level => self.simple_keys.pop_newest(),
            _ => None,
        }
    }

    /// Records the cursor as a possible simple key start of the current level.
    fn save_simple_key(&mut self) -> Result<(), YamlError> {
        if !self.simple_key_allowed {
            return Ok(());
        }
        let required = self.flow_level == 0 && self.indent == self.column();
        self.remove_simple_key()?;
        let key = SimpleKey {
            level: self.flow_level,
            token_number: self.tokens_taken.saturating_add(self.queue.len()),
            pos: self.reader.pos(),
            line: self.reader.line(),
            column: self.reader.column(),
            required,
            tab: self.tab_token,
        };
        self.simple_keys.push_newest(key);
        self.dropped = None;
        Ok(())
    }

    /// Drops the candidate of the current level; a required one is an error.
    fn remove_simple_key(&mut self) -> Result<(), YamlError> {
        match self.take_simple_key() {
            Some(key) if key.required => Err(self.syntax(SyntaxKind::MissingValue, key.pos)),
            _ => Ok(()),
        }
    }

    /// Drops candidates that can no longer be keys: on an earlier line, or more
    /// than 1024 characters back.
    fn stale_simple_keys(&mut self) -> Result<(), YamlError> {
        let line = self.reader.line();
        let column = self.reader.column();
        let mut required = None;
        let mut dropped = None;
        // Oldest first: a key is on no later line and, on the same line, at
        // no later column than a younger one, so the first live key ends the
        // stale ones.
        while let Some(key) = self.simple_keys.oldest() {
            let multiline = key.line != line;
            let too_long = column > key.column.saturating_add(MAX_IMPLICIT_KEY);
            if !(multiline || too_long) {
                break;
            }
            self.simple_keys.pop_oldest();
            let kind = if multiline {
                SyntaxKind::ImplicitKeyMultiline
            } else {
                SyntaxKind::ImplicitKeyTooLong
            };
            dropped = Some((kind, key.pos));
            if key.required && required.is_none() {
                let kind = if multiline {
                    SyntaxKind::MissingValue
                } else {
                    SyntaxKind::ImplicitKeyTooLong
                };
                required = Some((kind, key.pos));
            }
        }
        if dropped.is_some() {
            self.dropped = dropped;
        }
        match required {
            Some((kind, pos)) => Err(self.syntax(kind, pos)),
            None => Ok(()),
        }
    }

    /// Returns `true` when the character at the cursor, one of `-`, `?` or
    /// `:`, is an indicator: followed by whitespace or the end of the text, or
    /// in flow context by a flow indicator.
    fn indicator_follows(&self) -> bool {
        self.reader.blank_or_end_at(1)
            || (self.flow_level > 0
                && matches!(
                    self.reader.byte_at(1),
                    Some(b',' | b'[' | b']' | b'{' | b'}')
                ))
    }
}

impl Iterator for Scanner<'_> {
    type Item = Result<Token, YamlError>;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_token().transpose()
    }
}

/// Builds the error for `reason` at byte `offset` of `text`.
fn error_at(text: &str, reason: Reason, offset: usize) -> YamlError {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset = offset.saturating_sub(1);
    }
    let width = text
        .get(offset..)
        .and_then(|rest| rest.chars().next())
        .map_or(0, char::len_utf8);
    let at = LineIndex::new(text).locate(text, Span::new(offset, offset.saturating_add(width)));
    match reason {
        Reason::Syntax(kind) => YamlError::Syntax { kind, at },
        Reason::Limit(limit) => YamlError::Limit { limit, at },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TokenKind::{
        BlockEnd as BEnd, BlockEntry as BEntry, BlockMappingStart as BMS,
        BlockSequenceStart as BSS, Bom, Comment, DocumentEnd, DocumentStart, DoubleQuoted,
        FlowEntry, FlowMappingEnd as FME, FlowMappingStart as FMS, FlowSequenceEnd as FSE,
        FlowSequenceStart as FSS, Folded, ImplicitKey as IK, Key, LineBreak as LB, Literal, Plain,
        SingleQuoted, StreamEnd, Value as Val, Whitespace as WS,
    };

    #[test]
    fn debug_never_shows_the_input() {
        let text = "sentinel-secret: sentinel-value\n";
        let mut scanner = Scanner::new(text, &Limits::new()).unwrap();
        // The result does not matter: the scanner has state after any call.
        let _ = scanner.next_token();
        let rendered = format!("{scanner:?} {:?}", Reader::new(text));
        assert!(!rendered.contains("sentinel"), "{rendered}");
    }

    /// Scans `text` to the end or the first error.
    fn scan_all(text: &str) -> (Vec<Token>, Option<YamlError>) {
        scan_with(text, &Limits::new())
    }

    fn scan_with(text: &str, limits: &Limits) -> (Vec<Token>, Option<YamlError>) {
        let mut scanner = match Scanner::new(text, limits) {
            Ok(scanner) => scanner,
            Err(error) => return (Vec::new(), Some(error)),
        };
        let mut tokens = Vec::new();
        loop {
            match scanner.next_token() {
                Ok(Some(token)) => tokens.push(token),
                Ok(None) => return (tokens, None),
                Err(error) => {
                    assert_eq!(scanner.next_token(), Ok(None), "no token after an error");
                    return (tokens, Some(error));
                }
            }
        }
    }

    /// The tokens as `(kind, text)`, ignoring any error.
    fn toks(text: &str) -> Vec<(TokenKind, &str)> {
        scan_all(text)
            .0
            .iter()
            .map(|t| (t.kind, t.text(text).unwrap_or("<bad span>")))
            .collect()
    }

    /// Tokens tile a prefix of `text` without gap or overlap, and the whole
    /// text when scanning succeeds.
    fn assert_tiles(text: &str) {
        let (tokens, error) = scan_all(text);
        let mut end = 0;
        let mut joined = String::new();
        for token in &tokens {
            assert_eq!(token.span.start, end, "gap or overlap");
            assert!(token.span.end >= token.span.start);
            assert!(token.kind.is_synthetic() || token.kind == StreamEnd || !token.span.is_empty());
            joined.push_str(token.text(text).expect("span inside text"));
            end = token.span.end;
        }
        assert_eq!(joined, text.get(..end).expect("prefix"));
        if error.is_none() {
            assert_eq!(end, text.len());
            assert_eq!(tokens.last().map(|t| t.kind), Some(StreamEnd));
        }
    }

    fn error_of(text: &str) -> Option<YamlError> {
        scan_all(text).1
    }

    fn syntax(text: &str) -> Option<(SyntaxKind, usize, usize)> {
        match error_of(text) {
            Some(YamlError::Syntax { kind, at }) => {
                Some((kind, at.position.line, at.position.column))
            }
            _ => None,
        }
    }

    #[test]
    fn empty_and_markers() {
        assert_eq!(toks(""), [(StreamEnd, "")]);
        assert_eq!(
            toks("---\n...\n"),
            [
                (DocumentStart, "---"),
                (LB, "\n"),
                (DocumentEnd, "..."),
                (LB, "\n"),
                (StreamEnd, "")
            ]
        );
        assert_eq!(toks("---"), [(DocumentStart, "---"), (StreamEnd, "")]);
        assert_eq!(
            toks("--- \t#c"),
            [
                (DocumentStart, "---"),
                (WS, " \t"),
                (Comment, "#c"),
                (StreamEnd, "")
            ]
        );
        // Not markers (spec 9.1.4: a marker is `---`/`...` at column 0 followed
        // by a blank or the end): plain scalar content.
        assert_eq!(toks("---x"), [(Plain, "---x"), (StreamEnd, "")]);
        assert_eq!(toks(" ---"), [(WS, " "), (Plain, "---"), (StreamEnd, "")]);
        assert_eq!(toks("...x"), [(Plain, "...x"), (StreamEnd, "")]);
    }

    #[test]
    fn block_sequence_nesting() {
        assert_eq!(
            toks("- - -\n"),
            [
                (BSS, ""),
                (BEntry, "-"),
                (WS, " "),
                (BSS, ""),
                (BEntry, "-"),
                (WS, " "),
                (BSS, ""),
                (BEntry, "-"),
                (LB, "\n"),
                (BEnd, ""),
                (BEnd, ""),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
        assert_eq!(
            toks("-\n- -\n-\n"),
            [
                (BSS, ""),
                (BEntry, "-"),
                (LB, "\n"),
                (BEntry, "-"),
                (WS, " "),
                (BSS, ""),
                (BEntry, "-"),
                (LB, "\n"),
                (BEnd, ""),
                (BEntry, "-"),
                (LB, "\n"),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
    }

    #[test]
    fn explicit_keys_and_values() {
        assert_eq!(
            toks("? -\n: -\n"),
            [
                (BMS, ""),
                (Key, "?"),
                (WS, " "),
                (BSS, ""),
                (BEntry, "-"),
                (LB, "\n"),
                (BEnd, ""),
                (Val, ":"),
                (WS, " "),
                (BSS, ""),
                (BEntry, "-"),
                (LB, "\n"),
                (BEnd, ""),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
        assert_eq!(
            toks(": -\n"),
            [
                (BMS, ""),
                (Val, ":"),
                (WS, " "),
                (BSS, ""),
                (BEntry, "-"),
                (LB, "\n"),
                (BEnd, ""),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
        // `-`, `?` and `:` need a following blank to be indicators.
        // Otherwise (spec 7.3.3, ns-plain-first) they start a plain scalar.
        assert_eq!(toks("-x"), [(Plain, "-x"), (StreamEnd, "")]);
        assert_eq!(toks("?x"), [(Plain, "?x"), (StreamEnd, "")]);
        assert_eq!(toks(":x"), [(Plain, ":x"), (StreamEnd, "")]);
        // A block entry or key where no node may start is an error.
        assert_eq!(syntax("--- -"), Some((SyntaxKind::UnexpectedToken, 1, 5)));
        assert_eq!(syntax("--- ?"), Some((SyntaxKind::UnexpectedToken, 1, 5)));
    }

    #[test]
    fn flow_indicators() {
        assert_eq!(
            toks("[ ]"),
            [(FSS, "["), (WS, " "), (FSE, "]"), (StreamEnd, "")]
        );
        assert_eq!(
            toks("{ , }"),
            [
                (FMS, "{"),
                (WS, " "),
                (FlowEntry, ","),
                (WS, " "),
                (FME, "}"),
                (StreamEnd, "")
            ]
        );
        assert_eq!(
            toks("[:]"),
            [(FSS, "["), (Val, ":"), (FSE, "]"), (StreamEnd, "")]
        );
        assert_eq!(
            toks("[ ? ]"),
            [
                (FSS, "["),
                (WS, " "),
                (Key, "?"),
                (WS, " "),
                (FSE, "]"),
                (StreamEnd, "")
            ]
        );
        // A block entry in flow context is an error, a plain `-x` is a scalar.
        assert_eq!(syntax("[ - ]"), Some((SyntaxKind::UnexpectedToken, 1, 3)));
        assert_eq!(
            toks("[-x]"),
            [(FSS, "["), (Plain, "-x"), (FSE, "]"), (StreamEnd, "")]
        );
        // Flow indicators in block context are tokens too.
        assert_eq!(toks("]")[0], (FSE, "]"));
    }

    #[test]
    fn simple_key_promotion_inserts_tokens_in_front() {
        assert_eq!(
            toks("[]:\n"),
            [
                (BMS, ""),
                (IK, ""),
                (FSS, "["),
                (FSE, "]"),
                (Val, ":"),
                (LB, "\n"),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
        assert_eq!(
            toks("- {} :\n"),
            [
                (BSS, ""),
                (BEntry, "-"),
                (WS, " "),
                (BMS, ""),
                (IK, ""),
                (FMS, "{"),
                (FME, "}"),
                (WS, " "),
                (Val, ":"),
                (LB, "\n"),
                (BEnd, ""),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
        // In flow context only the implicit key marker is inserted.
        assert_eq!(
            toks("[[]:x]")[..5],
            [(FSS, "["), (IK, ""), (FSS, "["), (FSE, "]"), (Val, ":")]
        );
        // `x` after the value indicator is a plain scalar ended by `]`.
        assert_eq!(
            toks("[[]:x]")[5..],
            [(Plain, "x"), (FSE, "]"), (StreamEnd, "")]
        );
        assert_eq!(syntax("[[]:x]"), None);
    }

    #[test]
    fn simple_key_rules() {
        // The key spans lines.
        assert_eq!(
            syntax("[\n]: -"),
            Some((SyntaxKind::ImplicitKeyMultiline, 1, 1))
        );
        // A key candidate at the block indent must be followed by `:`.
        assert_eq!(syntax("- []\n[]\n"), Some((SyntaxKind::MissingValue, 2, 1)));
        // Two keys in a row.
        assert_eq!(
            syntax("[]: []: -"),
            Some((SyntaxKind::UnexpectedToken, 1, 7))
        );
    }

    #[test]
    fn simple_key_length_limit() {
        let ok = format!("[{}]:\n", " ".repeat(1022));
        assert!(error_of(&ok).is_none());
        assert_eq!(toks(&ok).first(), Some(&(BMS, "")));
        let long = format!("[{}]:\n", " ".repeat(1023));
        assert_eq!(syntax(&long), Some((SyntaxKind::ImplicitKeyTooLong, 1, 1)));
    }

    #[test]
    fn comments() {
        assert_eq!(
            toks("# c\n"),
            [(Comment, "# c"), (LB, "\n"), (StreamEnd, "")]
        );
        assert_eq!(toks(" # c"), [(WS, " "), (Comment, "# c"), (StreamEnd, "")]);
        assert_eq!(
            toks("-\t# c\r\n"),
            [
                (BSS, ""),
                (BEntry, "-"),
                (WS, "\t"),
                (Comment, "# c"),
                (LB, "\r\n"),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
        assert_eq!(
            syntax("[#a]"),
            Some((SyntaxKind::UnexpectedCharacter, 1, 2))
        );
        assert_eq!(
            syntax("[]#a"),
            Some((SyntaxKind::UnexpectedCharacter, 1, 3))
        );
        assert_eq!(
            syntax("# a\u{1}"),
            Some((SyntaxKind::ControlCharacter, 1, 4))
        );
        // A comment does not close block collections.
        assert_eq!(
            toks("- \n# c\n-\n").iter().filter(|t| t.0 == BEnd).count(),
            1
        );
    }

    #[test]
    fn byte_order_mark() {
        assert_eq!(
            toks("\u{feff}---\n"),
            [
                (Bom, "\u{feff}"),
                (DocumentStart, "---"),
                (LB, "\n"),
                (StreamEnd, "")
            ]
        );
        assert_eq!(
            toks("\u{feff}# c"),
            [(Bom, "\u{feff}"), (Comment, "# c"), (StreamEnd, "")]
        );
        assert!(error_of("...\n\u{feff}---\n").is_none());
        assert_eq!(
            syntax("---\n\u{feff}"),
            Some((SyntaxKind::MisplacedByteOrderMark, 2, 1))
        );
        assert_eq!(
            syntax("[\u{feff}]"),
            Some((SyntaxKind::MisplacedByteOrderMark, 1, 2))
        );
        assert_eq!(
            syntax("\u{feff}\u{feff}"),
            Some((SyntaxKind::MisplacedByteOrderMark, 1, 1))
        );
        // The mark is zero-width for indentation: the marker is at column 0.
        assert_eq!(toks("\u{feff}---")[1], (DocumentStart, "---"));
    }

    #[test]
    fn tabs() {
        assert_eq!(syntax("\t- \n"), Some((SyntaxKind::TabIndentation, 1, 1)));
        assert_eq!(
            syntax("-\n \t-\n"),
            Some((SyntaxKind::TabIndentation, 2, 2))
        );
        // Tabs separate, and blank or comment-only lines may hold them.
        assert_eq!(syntax("- \t-\n"), Some((SyntaxKind::TabIndentation, 1, 3)));
        assert_eq!(syntax("-\t-\n"), Some((SyntaxKind::TabIndentation, 1, 2)));
        assert_eq!(
            syntax("?\tkey:\n"),
            Some((SyntaxKind::TabIndentation, 1, 2))
        );
        assert_eq!(
            syntax("? -\n:\t-\n"),
            Some((SyntaxKind::TabIndentation, 2, 2))
        );
        assert_eq!(
            syntax("foo: |\n\t\nbar: 1\n"),
            Some((SyntaxKind::TabIndentation, 2, 1))
        );
        // A tab that brings a line to the current indentation is rejected too.
        assert_eq!(
            syntax("a:\n  b: 1\n \tc: 2\n"),
            Some((SyntaxKind::TabIndentation, 3, 2))
        );
        assert_eq!(
            syntax("a:\n  - x\n \t- y\n"),
            Some((SyntaxKind::TabIndentation, 3, 2))
        );
        assert_eq!(
            syntax("a:\n   b: 1\n  \tc: 2\n"),
            Some((SyntaxKind::TabIndentation, 3, 3))
        );
        assert!(error_of("-\tfoo\n").is_none());
        assert!(error_of("foo:\n \tbar\n").is_none());
        assert!(error_of("\t[\n\t]\n").is_none());
        assert!(error_of("\t{}\n").is_none());
        assert!(error_of("\t\n \t \n\t# c\n").is_none());
        assert!(error_of("[\n\t]").is_none());
        assert_eq!(toks("-\tx\n")[2], (WS, "\t"));
    }

    #[test]
    fn line_breaks() {
        assert_eq!(
            toks("-\r\n-\r-\n"),
            [
                (BSS, ""),
                (BEntry, "-"),
                (LB, "\r\n"),
                (BEntry, "-"),
                (LB, "\r"),
                (BEntry, "-"),
                (LB, "\n"),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
        // NEL, LS and PS are content, not breaks (YAML 1.2): plain scalar text.
        assert_eq!(toks("\u{85}"), [(Plain, "\u{85}"), (StreamEnd, "")]);
        assert_eq!(toks("\u{2028}"), [(Plain, "\u{2028}"), (StreamEnd, "")]);
        // Positions count CRLF as one break.
        assert_eq!(
            syntax("-\r\n-\r\n \u{1}"),
            Some((SyntaxKind::ControlCharacter, 3, 2))
        );
    }

    #[test]
    fn control_characters() {
        assert_eq!(syntax("\u{1}"), Some((SyntaxKind::ControlCharacter, 1, 1)));
        assert_eq!(
            syntax("[ \u{0}"),
            Some((SyntaxKind::ControlCharacter, 1, 3))
        );
        assert_eq!(syntax("\u{7f}"), Some((SyntaxKind::ControlCharacter, 1, 1)));
    }

    #[test]
    fn concern_dispatch() {
        // Each concern scanner is reached from its first character.
        for (text, kind) in [
            ("a", Plain),
            ("'x'", SingleQuoted),
            ("\"x\"", DoubleQuoted),
            ("|\n x", Literal),
            (">\n x", Folded),
        ] {
            assert_eq!(toks(text), [(kind, text), (StreamEnd, "")], "{text:?}");
        }
        // Rejections: a block scalar header in flow context (spec 8.1: block
        // scalars are block context only) and the reserved indicators `@` and
        // backtick (spec 5.3).
        for (text, kind, line, column) in [
            ("[|]", SyntaxKind::UnexpectedCharacter, 1, 2),
            ("[@]", SyntaxKind::ReservedIndicator, 1, 2),
            ("`", SyntaxKind::ReservedIndicator, 1, 1),
        ] {
            assert_eq!(syntax(text), Some((kind, line, column)), "{text:?}");
        }
        // Tokens completed before the failure are delivered first.
        assert_eq!(
            toks("- [@]"),
            [(BSS, ""), (BEntry, "-"), (WS, " "), (FSS, "[")]
        );
        assert_eq!(
            toks("- a"),
            [
                (BSS, ""),
                (BEntry, "-"),
                (WS, " "),
                (Plain, "a"),
                (BEnd, ""),
                (StreamEnd, "")
            ]
        );
    }

    #[test]
    fn property_and_directive_dispatch() {
        use TokenKind::{Alias, Anchor, Directive, Tag};
        assert_eq!(
            toks("%YAML 1.2 # c\n--- !!t\n"),
            [
                (Directive, "%YAML 1.2"),
                (WS, " "),
                (Comment, "# c"),
                (LB, "\n"),
                (DocumentStart, "---"),
                (WS, " "),
                (Tag, "!!t"),
                (LB, "\n"),
                (StreamEnd, "")
            ]
        );
        assert_eq!(
            toks("[&a !b, *a]"),
            [
                (FSS, "["),
                (Anchor, "&a"),
                (WS, " "),
                (Tag, "!b"),
                (FlowEntry, ","),
                (WS, " "),
                (Alias, "*a"),
                (FSE, "]"),
                (StreamEnd, "")
            ]
        );
    }

    #[test]
    fn limits() {
        let limits = Limits::new().with_max_bytes(3);
        assert!(matches!(
            scan_with("----", &limits).1,
            Some(YamlError::Limit {
                limit: LimitKind::Bytes,
                ..
            })
        ));
        assert!(scan_with("---", &limits).1.is_none());

        let depth = |text: &str, max: usize| {
            matches!(
                scan_with(text, &Limits::new().with_max_depth(max)).1,
                Some(YamlError::Limit {
                    limit: LimitKind::Depth,
                    ..
                })
            )
        };
        assert!(!depth(&"[".repeat(64), 64));
        assert!(depth(&"[".repeat(65), 64));
        assert!(!depth(&"{[".repeat(32), 64));
        assert!(depth(&"{[".repeat(33), 64));
        assert!(!depth(&"- ".repeat(64), 64));
        assert!(depth(&"- ".repeat(65), 64));
        assert!(!depth(
            &format!("{}{}", "- ".repeat(32), "[".repeat(32)),
            64
        ));
        assert!(depth(&format!("{}{}", "- ".repeat(32), "[".repeat(33)), 64));
        assert!(depth("[", 0));
        assert!(depth("-", 0));
        assert!(!depth("---", 0));
    }

    #[test]
    fn flow_depth_resets_when_closed() {
        let text = format!("{}{}", "[]".repeat(100), "[".repeat(64));
        assert!(error_of(&text).is_none());
    }

    #[test]
    fn tokens_tile_the_input() {
        for text in [
            "",
            "\n",
            "---\n...\n",
            "- - -\n",
            "? -\n: -\n",
            "[]:\n",
            "- {} :\n",
            "[ , { } ]",
            "# only a comment",
            "\u{feff}# c\r\n---\r\n- \t-\r",
            "-\t#c\n\n \n- ",
            "[\n\t]\n",
            "a",
            "- a",
            "[[]:x]",
            "\u{1}",
            "[\n]: -",
        ] {
            assert_tiles(text);
        }
    }

    /// A fixed-seed generator over structure-only fragments.
    fn pseudo_random_inputs(count: usize) -> Vec<String> {
        const FRAGMENTS: [&str; 24] = [
            " ", "  ", "\t", "\n", "\r\n", "\r", "-", "- ", "? ", ": ", ":", "[", "]", "{", "}",
            ",", "# c", "---", "...", "\u{feff}", "a", "\u{1}", "- -", "[]:",
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        (0..count)
            .map(|_| {
                let len = usize::try_from(next() % 24).unwrap_or(0);
                (0..len)
                    .map(|_| {
                        let index = usize::try_from(next() % 24).unwrap_or(0);
                        FRAGMENTS.get(index).copied().unwrap_or("")
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn random_structure_inputs_tile_and_never_panic() {
        for text in pseudo_random_inputs(20_000) {
            assert_tiles(&text);
        }
    }

    #[test]
    fn work_is_linear_in_the_input() {
        let patterns: [(&str, usize); 9] = [
            ("[]", 20_000),
            ("[ ", 32),
            ("{ , }", 4_000),
            ("-\n", 20_000),
            ("? \n", 10_000),
            ("# c\n", 10_000),
            (" ", 100_000),
            ("- ", 64),
            ("[]: \n", 4_000),
        ];
        for (unit, count) in patterns {
            let text = unit.repeat(count);
            let mut scanner = Scanner::new(&text, &Limits::new()).expect("within limits");
            let mut tokens = 0usize;
            while let Ok(Some(_)) = scanner.next_token() {
                tokens += 1;
            }
            let bound = text.len().saturating_mul(4).saturating_add(16);
            assert!(
                scanner.steps() <= bound,
                "{unit:?}: {} steps",
                scanner.steps()
            );
            assert!(tokens <= bound);
        }
    }

    /// Scans `levels` repetitions of `unit`, each opening one flow level that
    /// stays open, and returns the candidate visits and the input length.
    fn visits_at_depth(unit: &str, levels: usize) -> (usize, usize) {
        let text = unit.repeat(levels);
        let limits = Limits::new().with_max_depth(levels);
        let mut scanner = Scanner::new(&text, &limits).expect("within limits");
        let mut last = None;
        while let Some(token) = scanner.next_token().expect("scans") {
            last = Some(token.kind);
        }
        assert_eq!(last, Some(StreamEnd), "{unit:?}");
        assert_eq!(scanner.flow_level, levels, "{unit:?}");
        let visits = scanner.simple_keys.visits();
        // Every repetition saves a candidate that is examined at least once;
        // fewer visits mean that the counter lost sight of the checks.
        assert!(visits >= levels, "{unit:?}: only {visits} visits");
        (visits, text.len())
    }

    #[test]
    fn simple_key_bookkeeping_is_linear_in_open_flow_levels() {
        // Candidates that go stale by length or by line, levels that never
        // hold one (`{a: `) and candidates removed by `,`.
        for unit in ["[", "[\n", "{a: ", "[a, ", "[&a\n", "{\"k\": "] {
            let (half, _) = visits_at_depth(unit, 4_000);
            let (full, len) = visits_at_depth(unit, 8_000);
            let bound = len.saturating_mul(8).saturating_add(16);
            assert!(full <= bound, "{unit:?}: {full} visits, bound {bound}");
            // The constant: the candidates still live at the end, at most
            // 1025, have not cost their stale checks and removals yet.
            let doubled = half.saturating_mul(2).saturating_add(4_096);
            assert!(full <= doubled, "{unit:?}: {half} then {full} visits");
        }
    }

    #[test]
    fn an_outer_key_too_long_leaves_the_inner_key() {
        let text = format!("[{}[{}]: x]", " ".repeat(1000), " ".repeat(30));
        let tokens = toks(&text);
        assert_eq!(tokens.first(), Some(&(FSS, "[")));
        assert_eq!(tokens.get(2..4), Some(&[(IK, ""), (FSS, "[")][..]));
        assert_eq!(error_of(&text), None);
    }

    #[test]
    fn keys_are_dropped_without_rescanning() {
        // Many keys that never become keys: bounded by the 1024-character rule.
        let text = "[ ".repeat(30) + &"] ".repeat(30);
        let mut scanner = Scanner::new(&text, &Limits::new()).expect("within limits");
        while let Ok(Some(_)) = scanner.next_token() {}
        assert!(scanner.steps() <= text.len() * 4 + 16);
    }

    /// Every vendored `in.yaml` tokenises contiguously up to the first
    /// construct the stubs cannot scan. Skipped when the data is not vendored.
    #[test]
    fn vendored_inputs_tile_up_to_the_first_unsupported_scalar() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("data")
            .join("yaml")
            .join("yaml-test-suite");
        let mut pending = vec![root];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.file_name().is_some_and(|name| name == "in.yaml")
                    && let Ok(bytes) = std::fs::read(&path)
                    && let Ok(text) = String::from_utf8(bytes)
                {
                    assert_tiles(&text);
                }
            }
        }
    }

    #[test]
    fn errors_are_value_free() {
        let secret = "SeCrEtVaLuE";
        for text in [
            format!("[@{secret}]"),
            format!("[|{secret}]"),
            format!("[ - {secret} ]"),
            format!("a:\n\t{secret}"),
            format!("# {secret}\u{1}"),
        ] {
            let (_, error) = scan_all(&text);
            let error = error.expect("an error");
            assert!(!format!("{error}").contains(secret));
            assert!(!format!("{error:?}").contains(secret));
        }
    }

    #[test]
    fn iterator_ends_after_stream_end_and_after_errors() {
        let limits = Limits::new();
        let items: Vec<_> = Scanner::new("-", &limits).expect("ok").collect();
        assert_eq!(items.len(), 4);
        assert!(items.iter().all(Result::is_ok));
        let items: Vec<_> = Scanner::new("[@]", &limits).expect("ok").collect();
        assert_eq!(items.last().map(Result::is_err), Some(true));
        assert_eq!(items.iter().filter(|item| item.is_err()).count(), 1);
    }
}
