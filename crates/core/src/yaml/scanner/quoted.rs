//! Single- and double-quoted scalars: scanning and decoding.
//!
//! Contract with the scanner: `scan_single_quoted` and `scan_double_quoted`
//! are called at the opening quote and return one token of the matching kind
//! that covers both quotes; `decode_*` turn the token text into the scalar
//! value. Both are pure over their arguments. The rules are in
//! `docs/spec-quoted.md`.
//!
//! Scanning and decoding share one walker, so a token that scans always
//! decodes to the same bytes the scan validated. The scan validates escapes,
//! document markers, indentation of continuation lines and the decoded size;
//! the decode additionally collects the value.

use super::token::{Hint, ScanError, Token, TokenKind};
use super::trivia::{break_len, is_printable, scan_whitespace};
use crate::yaml::error::{LimitKind, SyntaxKind};

/// Scans the single-quoted scalar that starts at byte `start` of `text`.
///
/// # Errors
///
/// `UnterminatedQuoted` (at `start`) when the closing quote is missing,
/// `DocumentMarkerInScalar`, `BadIndentation` and `ControlCharacter` at the
/// offending offset, `Limit(ScalarBytes)` when the decoded value is too large.
pub(crate) fn scan_single_quoted(text: &str, start: usize, hint: Hint) -> Result<Token, ScanError> {
    scan(text, start, hint, false)
}

/// Scans the double-quoted scalar that starts at byte `start` of `text`.
///
/// # Errors
///
/// As [`scan_single_quoted`], plus `InvalidEscape` at the backslash of an
/// escape that is unknown, malformed or not a Unicode scalar value.
pub(crate) fn scan_double_quoted(text: &str, start: usize, hint: Hint) -> Result<Token, ScanError> {
    scan(text, start, hint, true)
}

/// Decodes the text of a single-quoted scalar token, quotes included.
///
/// Offsets of errors are relative to the start of `raw`.
///
/// # Errors
///
/// The errors of [`scan_single_quoted`], and `TrailingContent` when `raw` goes
/// on after the closing quote.
pub(crate) fn decode_single_quoted(raw: &str, hint: Hint) -> Result<String, ScanError> {
    decode(raw, hint, false)
}

/// Decodes the text of a double-quoted scalar token, quotes included.
///
/// Offsets of errors are relative to the start of `raw`.
///
/// # Errors
///
/// The errors of [`scan_double_quoted`], and `TrailingContent` when `raw` goes
/// on after the closing quote.
pub(crate) fn decode_double_quoted(raw: &str, hint: Hint) -> Result<String, ScanError> {
    decode(raw, hint, true)
}

fn scan(text: &str, start: usize, hint: Hint, double: bool) -> Result<Token, ScanError> {
    let mut walker = Walker::new(text, start, double, hint, false)?;
    let end = walker.run()?;
    let kind = if double {
        TokenKind::DoubleQuoted
    } else {
        TokenKind::SingleQuoted
    };
    Ok(Token::new(kind, start, end))
}

fn decode(raw: &str, hint: Hint, double: bool) -> Result<String, ScanError> {
    let mut walker = Walker::new(raw, 0, double, hint, true)?;
    let end = walker.run()?;
    if end != raw.len() {
        return Err(ScanError::syntax(SyntaxKind::TrailingContent, end));
    }
    Ok(walker.sink.out)
}

fn char_at(text: &str, pos: usize) -> Option<char> {
    text.get(pos..)?.chars().next()
}

/// `true` at the end of the text or before a space, tab or line break.
fn blank_or_end_at(text: &str, pos: usize) -> bool {
    matches!(char_at(text, pos), None | Some(' ' | '\t' | '\n' | '\r'))
}

/// The character a one-character escape stands for.
const fn simple_escape(c: char) -> Option<char> {
    Some(match c {
        '0' => '\0',
        'a' => '\u{7}',
        'b' => '\u{8}',
        't' | '\t' => '\t',
        'n' => '\n',
        'v' => '\u{b}',
        'f' => '\u{c}',
        'r' => '\r',
        'e' => '\u{1b}',
        ' ' => ' ',
        '"' => '"',
        '/' => '/',
        '\\' => '\\',
        'N' => '\u{85}',
        '_' => '\u{a0}',
        'L' => '\u{2028}',
        'P' => '\u{2029}',
        _ => return None,
    })
}

/// Collects the decoded value and enforces its size limit.
struct Sink {
    out: String,
    len: usize,
    collect: bool,
    max: usize,
}

impl Sink {
    fn push(&mut self, c: char, at: usize) -> Result<(), ScanError> {
        self.len = self.len.saturating_add(c.len_utf8());
        if self.len > self.max {
            return Err(ScanError::limit(LimitKind::ScalarBytes, at));
        }
        if self.collect {
            self.out.push(c);
        }
        Ok(())
    }

    fn push_repeated(&mut self, c: char, count: usize, at: usize) -> Result<(), ScanError> {
        for _ in 0..count {
            self.push(c, at)?;
        }
        Ok(())
    }

    fn truncate(&mut self, len: usize) {
        self.len = len;
        if self.collect {
            self.out.truncate(len);
        }
    }
}

struct Walker<'a> {
    text: &'a str,
    open: usize,
    double: bool,
    indent: i64,
    sink: Sink,
}

impl<'a> Walker<'a> {
    fn new(
        text: &'a str,
        open: usize,
        double: bool,
        hint: Hint,
        collect: bool,
    ) -> Result<Self, ScanError> {
        let quote = if double { '"' } else { '\'' };
        if char_at(text, open) != Some(quote) {
            return Err(ScanError::syntax(SyntaxKind::Internal, open));
        }
        Ok(Self {
            text,
            open,
            double,
            indent: hint.indent,
            sink: Sink {
                // Decoding never grows past the raw text or the limit; a scan
                // that only measures (`collect` off) keeps nothing.
                out: if collect {
                    String::with_capacity(
                        text.len().saturating_sub(open).min(hint.max_scalar_bytes),
                    )
                } else {
                    String::new()
                },
                len: 0,
                collect,
                max: hint.max_scalar_bytes,
            },
        })
    }

    fn unterminated(&self) -> ScanError {
        ScanError::syntax(SyntaxKind::UnterminatedQuoted, self.open)
    }

    /// Walks the body and returns the offset just past the closing quote.
    fn run(&mut self) -> Result<usize, ScanError> {
        let quote = if self.double { '"' } else { '\'' };
        let mut pos = self.open.saturating_add(1);
        // Decoded length before the trailing run of unescaped white space.
        let mut white: Option<usize> = None;
        loop {
            let Some(c) = char_at(self.text, pos) else {
                return Err(self.unterminated());
            };
            if c == quote {
                if !self.double && char_at(self.text, pos.saturating_add(1)) == Some('\'') {
                    self.sink.push('\'', pos)?;
                    white = None;
                    pos = pos.saturating_add(2);
                    continue;
                }
                return Ok(pos.saturating_add(1));
            }
            match c {
                '\n' | '\r' => {
                    if let Some(len) = white.take() {
                        self.sink.truncate(len);
                    }
                    pos = pos.saturating_add(break_len(self.text, pos));
                    pos = self.fold(pos, false)?;
                }
                '\\' if self.double => {
                    white = None;
                    pos = self.escape(pos)?;
                }
                ' ' | '\t' => {
                    if white.is_none() {
                        white = Some(self.sink.len);
                    }
                    self.sink.push(c, pos)?;
                    pos = pos.saturating_add(1);
                }
                _ => {
                    if !is_printable(c) {
                        return Err(ScanError::syntax(SyntaxKind::ControlCharacter, pos));
                    }
                    white = None;
                    self.sink.push(c, pos)?;
                    pos = pos.saturating_add(c.len_utf8());
                }
            }
        }
    }

    /// Folds the line break that ended just before `pos` (the start of the
    /// next line) and returns the offset of the first content character of the
    /// continuation. Blank lines each contribute a line feed; a single break
    /// contributes a space unless it was escaped.
    fn fold(&mut self, mut pos: usize, escaped: bool) -> Result<usize, ScanError> {
        let mut empty = 0usize;
        loop {
            let rest = self.text.get(pos..).unwrap_or("");
            if (rest.starts_with("---") || rest.starts_with("..."))
                && blank_or_end_at(self.text, pos.saturating_add(3))
            {
                return Err(ScanError::syntax(SyntaxKind::DocumentMarkerInScalar, pos));
            }
            let content = scan_whitespace(self.text, pos);
            match char_at(self.text, content) {
                // The caller reports the missing closing quote.
                None => return Ok(content),
                Some('\n' | '\r') => {
                    empty = empty.saturating_add(1);
                    pos = content.saturating_add(break_len(self.text, content));
                }
                Some(_) => {
                    let spaces = self.text.get(pos..content).map_or(0, |run| {
                        run.bytes().take_while(|byte| *byte == b' ').count()
                    });
                    let required = usize::try_from(self.indent.saturating_add(1)).unwrap_or(0);
                    if spaces < required {
                        return Err(ScanError::syntax(SyntaxKind::BadIndentation, content));
                    }
                    if escaped || empty > 0 {
                        self.sink.push_repeated('\n', empty, content)?;
                    } else {
                        self.sink.push(' ', content)?;
                    }
                    return Ok(content);
                }
            }
        }
    }

    /// Handles the escape that starts at the backslash at `pos`; returns the
    /// offset after it.
    fn escape(&mut self, pos: usize) -> Result<usize, ScanError> {
        let after = pos.saturating_add(1);
        let Some(e) = char_at(self.text, after) else {
            return Err(self.unterminated());
        };
        match e {
            '\n' | '\r' => {
                let next = after.saturating_add(break_len(self.text, after));
                self.fold(next, true)
            }
            'x' => self.hex_escape(pos, 2),
            'u' => self.hex_escape(pos, 4),
            'U' => self.hex_escape(pos, 8),
            _ => match simple_escape(e) {
                Some(c) => {
                    self.sink.push(c, pos)?;
                    Ok(after.saturating_add(e.len_utf8()))
                }
                None => Err(ScanError::syntax(SyntaxKind::InvalidEscape, pos)),
            },
        }
    }

    fn hex_escape(&mut self, pos: usize, digits: usize) -> Result<usize, ScanError> {
        let invalid = ScanError::syntax(SyntaxKind::InvalidEscape, pos);
        let first = pos.saturating_add(2);
        let mut chars = self.text.get(first..).unwrap_or("").chars();
        let mut value = 0u32;
        for _ in 0..digits {
            let Some(digit) = chars.next().and_then(|c| c.to_digit(16)) else {
                return Err(invalid);
            };
            value = (value << 4) | digit;
        }
        let Some(c) = char::from_u32(value) else {
            return Err(invalid);
        };
        self.sink.push(c, pos)?;
        Ok(first.saturating_add(digits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX: usize = 1 << 20;

    fn hint(indent: i64) -> Hint {
        Hint {
            indent,
            in_flow: false,
            json_like: false,
            max_scalar_bytes: MAX,
        }
    }

    fn syntax(kind: SyntaxKind, offset: usize) -> Result<String, ScanError> {
        Err(ScanError::syntax(kind, offset))
    }

    fn value(text: &str) -> Result<String, ScanError> {
        Ok(text.to_string())
    }

    /// One test per case: the decoded value of a single-quoted token.
    macro_rules! single_ok {
        ($($name:ident: $raw:expr => $want:expr;)*) => {$(
            #[test]
            fn $name() {
                assert_eq!(decode_single_quoted($raw, hint(-1)), value($want));
                // Whatever decodes also scans, over the whole text.
                let token = scan_single_quoted($raw, 0, hint(-1)).expect("scans");
                assert_eq!((token.kind, token.span.end), (TokenKind::SingleQuoted, $raw.len()));
            }
        )*};
    }

    macro_rules! double_ok {
        ($($name:ident: $raw:expr => $want:expr;)*) => {$(
            #[test]
            fn $name() {
                assert_eq!(decode_double_quoted($raw, hint(-1)), value($want));
                let token = scan_double_quoted($raw, 0, hint(-1)).expect("scans");
                assert_eq!((token.kind, token.span.end), (TokenKind::DoubleQuoted, $raw.len()));
            }
        )*};
    }

    macro_rules! single_err {
        ($($name:ident: $raw:expr => $kind:ident @ $offset:expr;)*) => {$(
            #[test]
            fn $name() {
                assert_eq!(
                    decode_single_quoted($raw, hint(-1)),
                    syntax(SyntaxKind::$kind, $offset)
                );
            }
        )*};
    }

    macro_rules! double_err {
        ($($name:ident: $raw:expr => $kind:ident @ $offset:expr;)*) => {$(
            #[test]
            fn $name() {
                assert_eq!(
                    decode_double_quoted($raw, hint(-1)),
                    syntax(SyntaxKind::$kind, $offset)
                );
                // The scan reports the same error at the same offset, except
                // for text after the closing quote, which it never reads.
                if SyntaxKind::$kind != SyntaxKind::TrailingContent {
                    assert_eq!(
                        scan_double_quoted($raw, 0, hint(-1)),
                        Err(ScanError::syntax(SyntaxKind::$kind, $offset))
                    );
                }
            }
        )*};
    }

    // ---- single-quoted values -------------------------------------------

    single_ok! {
        single_empty: "''" => "";
        single_plain: "'abc'" => "abc";
        single_escaped_quote: "'it''s'" => "it's";
        single_only_quote: "''''" => "'";
        single_two_quotes: "''''''" => "''";
        single_backslash_is_literal: r"'a\nb'" => r"a\nb";
        single_indicators_are_literal: "'a: b # c, [d] {e} - ? | > & * ! %'" => "a: b # c, [d] {e} - ? | > & * ! %";
        single_unicode: "'h\u{e9}llo \u{2713}'" => "h\u{e9}llo \u{2713}";
        single_inner_spaces_kept: "'  a  '" => "  a  ";
        single_tab_inside: "'a\tb'" => "a\tb";
        single_nel_is_content: "'a\u{85}b'" => "a\u{85}b";
        single_line_separator_is_content: "'a\u{2028}b\u{2029}c'" => "a\u{2028}b\u{2029}c";
        single_marker_text_midline: "'a --- b ... c'" => "a --- b ... c";
        single_bom_is_content: "'a\u{feff}b'" => "a\u{feff}b";
    }

    single_ok! {
        single_fold_break: "'a\nb'" => "a b";
        single_fold_trims_both_sides: "'a  \n  b'" => "a b";
        single_fold_trims_tabs: "'a\t\n\tb'" => "a b";
        single_fold_blank_line: "'a\n\nb'" => "a\nb";
        single_fold_two_blank_lines: "'a\n\n\nb'" => "a\n\nb";
        single_fold_blank_with_white: "'a\n  \n  b'" => "a\nb";
        single_fold_crlf: "'a\r\nb'" => "a b";
        single_fold_cr: "'a\rb'" => "a b";
        single_fold_crlf_blank: "'a\r\n\r\nb'" => "a\nb";
        single_fold_after_open_quote: "'\na'" => " a";
        single_fold_before_close_quote: "'a\n'" => "a ";
        single_fold_only_break: "'\n'" => " ";
        single_fold_white_then_break: "'  \n  a'" => " a";
        single_fold_then_escaped_quote: "'a\n''b'" => "a 'b";
        single_marker_indented_is_text: "'a\n ---\n b'" => "a --- b";
        single_marker_without_blank_is_text: "'a\n---x'" => "a ---x";
        single_marker_dots_without_blank_is_text: "'a\n...b'" => "a ...b";
    }

    #[test]
    fn single_continuation_indentation() {
        // Needs at least indent + 1 spaces.
        assert_eq!(decode_single_quoted("'a\n  b'", hint(1)), value("a b"));
        assert_eq!(decode_single_quoted("'a\n b'", hint(0)), value("a b"));
        assert_eq!(decode_single_quoted("'a\nb'", hint(-1)), value("a b"));
        // Blank lines need no indentation.
        assert_eq!(decode_single_quoted("'a\n\n  b'", hint(1)), value("a\nb"));
    }

    // ---- single-quoted errors --------------------------------------------

    single_err! {
        single_unterminated: "'abc" => UnterminatedQuoted @ 0;
        single_unterminated_lone_quote: "'" => UnterminatedQuoted @ 0;
        single_unterminated_after_escaped_quote: "'a''" => UnterminatedQuoted @ 0;
        single_unterminated_at_break: "'a\n" => UnterminatedQuoted @ 0;
        single_marker_start: "'a\n---\nb'" => DocumentMarkerInScalar @ 3;
        single_marker_end: "'a\n..." => DocumentMarkerInScalar @ 3;
        single_marker_before_white: "'a\n... \nb'" => DocumentMarkerInScalar @ 3;
        single_marker_after_blank_line: "'a\n\n---\n'" => DocumentMarkerInScalar @ 4;
        single_marker_crlf: "'a\r\n---\r\n'" => DocumentMarkerInScalar @ 4;
        single_control_character: "'a\u{1}b'" => ControlCharacter @ 2;
        single_nul: "'\u{0}'" => ControlCharacter @ 1;
        single_del: "'\u{7f}'" => ControlCharacter @ 1;
        single_trailing_content: "'a'x" => TrailingContent @ 3;
        single_not_a_quote: "abc" => Internal @ 0;
        single_double_quote_is_not_single: "\"a\"" => Internal @ 0;
    }

    #[test]
    fn single_bad_indentation() {
        assert_eq!(
            decode_single_quoted("'a\nb'", hint(1)),
            syntax(SyntaxKind::BadIndentation, 3)
        );
        assert_eq!(
            decode_single_quoted("'a\n b'", hint(1)),
            syntax(SyntaxKind::BadIndentation, 4)
        );
        // A tab is not indentation.
        assert_eq!(
            decode_single_quoted("'a\n\tb'", hint(0)),
            syntax(SyntaxKind::BadIndentation, 4)
        );
        // The closing quote on a line is content of that line.
        assert_eq!(
            decode_single_quoted("'a\n'", hint(0)),
            syntax(SyntaxKind::BadIndentation, 3)
        );
    }

    // ---- double-quoted values --------------------------------------------

    double_ok! {
        double_empty: "\"\"" => "";
        double_plain: "\"abc\"" => "abc";
        double_single_quote_inside: "\"it's\"" => "it's";
        double_indicators_are_literal: "\"a: b # c, [d] {e} - ? | > & * ! %\"" => "a: b # c, [d] {e} - ? | > & * ! %";
        double_unicode: "\"h\u{e9}llo \u{2713} \u{1f600}\"" => "h\u{e9}llo \u{2713} \u{1f600}";
        double_inner_spaces_kept: "\"  a  \"" => "  a  ";
        double_slash_is_literal: "\"a/b\"" => "a/b";
        double_windows_path: r#""C:\\dir\\file.txt""# => r"C:\dir\file.txt";
        double_regex: r#""\\d+\\.\\d+""# => r"\d+\.\d+";
        double_marker_text_midline: "\"a --- b\"" => "a --- b";
    }

    double_ok! {
        escape_null: r#""\0""# => "\0";
        escape_bell: r#""\a""# => "\u{7}";
        escape_backspace: r#""\b""# => "\u{8}";
        escape_tab_letter: r#""\t""# => "\t";
        escape_tab_character: "\"\\\t\"" => "\t";
        escape_line_feed: r#""\n""# => "\n";
        escape_vertical_tab: r#""\v""# => "\u{b}";
        escape_form_feed: r#""\f""# => "\u{c}";
        escape_carriage_return: r#""\r""# => "\r";
        escape_escape: r#""\e""# => "\u{1b}";
        escape_space: "\"\\ \"" => " ";
        escape_double_quote: r#""\"""# => "\"";
        escape_slash: r#""\/""# => "/";
        escape_backslash: r#""\\""# => "\\";
        escape_next_line: r#""\N""# => "\u{85}";
        escape_no_break_space: r#""\_""# => "\u{a0}";
        escape_line_separator: r#""\L""# => "\u{2028}";
        escape_paragraph_separator: r#""\P""# => "\u{2029}";
        escape_hex_two: r#""\x41""# => "A";
        escape_hex_two_lower: r#""\xe9""# => "\u{e9}";
        escape_hex_two_upper: r#""\xE9""# => "\u{e9}";
        escape_hex_four: r#""\u263A""# => "\u{263a}";
        escape_hex_four_lower: r#""\u00e9""# => "\u{e9}";
        escape_hex_four_null: r#""\u0000""# => "\0";
        escape_hex_eight: r#""\U0001F600""# => "\u{1f600}";
        escape_hex_eight_max: r#""\U0010FFFF""# => "\u{10ffff}";
        escape_hex_noncharacter: r#""\uFFFF""# => "\u{ffff}";
        escape_sequence_mix: r#""\x41\u0042\U00000043""# => "ABC";
        escape_between_text: r#""a\tb\nc""# => "a\tb\nc";
    }

    double_ok! {
        double_fold_break: "\"a\nb\"" => "a b";
        double_fold_trims_both_sides: "\"a  \n  b\"" => "a b";
        double_fold_blank_line: "\"a\n\nb\"" => "a\nb";
        double_fold_two_blank_lines: "\"a\n\n\nb\"" => "a\n\nb";
        double_fold_crlf: "\"a\r\nb\"" => "a b";
        double_fold_escaped_newline_then_break: "\"a\\n\nb\"" => "a\n b";
        double_fold_keeps_escaped_space: "\"a\\ \nb\"" => "a  b";
        double_fold_keeps_escaped_tab: "\"a\\t\nb\"" => "a\t b";
        double_escaped_break: "\"a\\\nb\"" => "ab";
        double_escaped_break_trims_next_line: "\"a\\\n   b\"" => "ab";
        double_escaped_break_keeps_white_before: "\"a  \\\nb\"" => "a  b";
        double_escaped_break_with_blank_line: "\"a\\\n\nb\"" => "a\nb";
        double_escaped_break_crlf: "\"a\\\r\nb\"" => "ab";
        double_escaped_break_cr: "\"a\\\rb\"" => "ab";
        double_escaped_break_at_end: "\"a\\\n\"" => "a";
    }

    #[test]
    fn double_continuation_indentation() {
        assert_eq!(decode_double_quoted("\"a\n  b\"", hint(1)), value("a b"));
        assert_eq!(decode_double_quoted("\"a\\\n  b\"", hint(1)), value("ab"));
    }

    // ---- double-quoted errors --------------------------------------------

    double_err! {
        double_unterminated: "\"abc" => UnterminatedQuoted @ 0;
        double_unterminated_lone_quote: "\"" => UnterminatedQuoted @ 0;
        double_unterminated_after_backslash: "\"a\\" => UnterminatedQuoted @ 0;
        double_unterminated_after_escaped_quote: "\"a\\\"" => UnterminatedQuoted @ 0;
        double_unterminated_after_escaped_break: "\"a\\\n  " => UnterminatedQuoted @ 0;
        invalid_escape_letter: r#""\q""# => InvalidEscape @ 1;
        invalid_escape_after_text: r#""a\qb""# => InvalidEscape @ 2;
        invalid_escape_single_quote: r#""\'""# => InvalidEscape @ 1;
        invalid_escape_digit: r#""\1""# => InvalidEscape @ 1;
        invalid_escape_uppercase_a: r#""\A""# => InvalidEscape @ 1;
        invalid_escape_non_ascii: "\"\\\u{e9}\"" => InvalidEscape @ 1;
        invalid_escape_second_of_two: r#""\n\z""# => InvalidEscape @ 3;
        short_hex_two: r#""\x4""# => InvalidEscape @ 1;
        short_hex_two_at_end: r#""\x4"# => InvalidEscape @ 1;
        short_hex_four: r#""\u12""# => InvalidEscape @ 1;
        short_hex_eight: r#""\U1234""# => InvalidEscape @ 1;
        non_hex_two: r#""\xZZ""# => InvalidEscape @ 1;
        non_hex_four: r#""\u12G4""# => InvalidEscape @ 1;
        non_ascii_digit: "\"\\u\u{663}\u{663}\u{663}\u{663}\"" => InvalidEscape @ 1;
        lone_high_surrogate: r#""\uD800""# => InvalidEscape @ 1;
        lone_low_surrogate: r#""\uDFFF""# => InvalidEscape @ 1;
        surrogate_pair_is_not_combined: r#""\uD83D\uDE00""# => InvalidEscape @ 1;
        surrogate_in_long_form: r#""\U0000D800""# => InvalidEscape @ 1;
        code_point_out_of_range: r#""\U00110000""# => InvalidEscape @ 1;
        code_point_far_out_of_range: r#""\UFFFFFFFF""# => InvalidEscape @ 1;
        double_marker_start: "\"a\n---\nb\"" => DocumentMarkerInScalar @ 3;
        double_marker_after_escaped_break: "\"a\\\n--- x\"" => DocumentMarkerInScalar @ 4;
        double_marker_end: "\"a\n..." => DocumentMarkerInScalar @ 3;
        double_control_character: "\"\u{7}\"" => ControlCharacter @ 1;
        double_trailing_content: "\"a\"\"" => TrailingContent @ 3;
        double_not_a_quote: "abc" => Internal @ 0;
        double_single_quote_is_not_double: "'a'" => Internal @ 0;
    }

    #[test]
    fn double_bad_indentation() {
        assert_eq!(
            decode_double_quoted("\"a\nb\"", hint(0)),
            syntax(SyntaxKind::BadIndentation, 3)
        );
        assert_eq!(
            decode_double_quoted("\"a\\\nb\"", hint(0)),
            syntax(SyntaxKind::BadIndentation, 4)
        );
    }

    // ---- limits -----------------------------------------------------------

    fn limited(max: usize) -> Hint {
        Hint {
            max_scalar_bytes: max,
            ..hint(-1)
        }
    }

    #[test]
    fn limit_counts_decoded_bytes_at_the_boundary() {
        assert_eq!(decode_single_quoted("'abc'", limited(3)), value("abc"));
        assert_eq!(
            decode_single_quoted("'abcd'", limited(3)),
            Err(ScanError::limit(LimitKind::ScalarBytes, 4))
        );
        assert_eq!(decode_single_quoted("''", limited(0)), value(""));
    }

    #[test]
    fn limit_counts_decoded_not_raw_bytes() {
        // Eight raw bytes of escape decode to four bytes.
        assert_eq!(
            decode_double_quoted(r#""\U0001F600""#, limited(4)),
            value("\u{1f600}")
        );
        // `\L` is two bytes of text and three of value.
        assert_eq!(
            decode_double_quoted(r#""\L""#, limited(2)),
            Err(ScanError::limit(LimitKind::ScalarBytes, 1))
        );
        // Folded white space does not count, but the peak before the trim
        // does: `a` and four spaces are five bytes.
        assert_eq!(
            decode_single_quoted("'a    \n    b'", limited(5)),
            value("a b")
        );
        assert!(decode_single_quoted("'a    \n    b'", limited(4)).is_err());
    }

    #[test]
    fn limit_applies_to_the_scan() {
        assert_eq!(
            scan_double_quoted("\"abcd\"", 0, limited(3)),
            Err(ScanError::limit(LimitKind::ScalarBytes, 4))
        );
        assert!(scan_double_quoted("\"abc\"", 0, limited(3)).is_ok());
    }

    #[test]
    fn limit_counts_folded_line_feeds() {
        assert_eq!(
            decode_single_quoted("'a\n\n\nb'", limited(4)),
            value("a\n\nb")
        );
        assert_eq!(
            decode_single_quoted("'a\n\n\nb'", limited(3)),
            Err(ScanError::limit(LimitKind::ScalarBytes, 5))
        );
    }

    // ---- scanning in context -------------------------------------------------

    fn scanned(text: &str, start: usize, double: bool, h: Hint) -> Result<Token, ScanError> {
        if double {
            scan_double_quoted(text, start, h)
        } else {
            scan_single_quoted(text, start, h)
        }
    }

    #[test]
    fn scan_token_covers_the_quotes_only() {
        assert_eq!(
            scan_single_quoted("k: 'a' # c\n", 3, hint(0)),
            Ok(Token::new(TokenKind::SingleQuoted, 3, 6))
        );
        assert_eq!(
            scan_double_quoted("k: \"a\" # c\n", 3, hint(0)),
            Ok(Token::new(TokenKind::DoubleQuoted, 3, 6))
        );
    }

    #[test]
    fn scan_stops_at_the_closing_quote() {
        assert_eq!(
            scan_single_quoted("'a' b", 0, hint(-1)),
            Ok(Token::new(TokenKind::SingleQuoted, 0, 3))
        );
        assert_eq!(
            scan_single_quoted("'a''b' c", 0, hint(-1)),
            Ok(Token::new(TokenKind::SingleQuoted, 0, 6))
        );
        assert_eq!(
            scan_double_quoted("\"a\\\"b\":c", 0, hint(-1)),
            Ok(Token::new(TokenKind::DoubleQuoted, 0, 6))
        );
    }

    #[test]
    fn scan_multi_line_token() {
        let text = "- \"a\n  b\" # c";
        assert_eq!(
            scan_double_quoted(text, 2, hint(0)),
            Ok(Token::new(TokenKind::DoubleQuoted, 2, 9))
        );
    }

    #[test]
    fn scan_unterminated_points_at_the_opening_quote() {
        assert_eq!(
            scan_single_quoted("k: 'abc\n", 3, hint(0)),
            Err(ScanError::syntax(SyntaxKind::UnterminatedQuoted, 3))
        );
        assert_eq!(
            scan_double_quoted("k: \"abc\\", 3, hint(0)),
            Err(ScanError::syntax(SyntaxKind::UnterminatedQuoted, 3))
        );
    }

    #[test]
    fn scan_errors_use_text_offsets() {
        assert_eq!(
            scan_double_quoted("k: \"a\\qb\"", 3, hint(0)),
            Err(ScanError::syntax(SyntaxKind::InvalidEscape, 5))
        );
        assert_eq!(
            scan_single_quoted("k: 'a\n---\n'", 3, hint(0)),
            Err(ScanError::syntax(SyntaxKind::DocumentMarkerInScalar, 6))
        );
        assert_eq!(
            scan_single_quoted("k: 'a\nb'", 3, hint(0)),
            Err(ScanError::syntax(SyntaxKind::BadIndentation, 6))
        );
    }

    #[test]
    fn scan_requires_the_matching_quote() {
        assert_eq!(
            scan_single_quoted("\"a\"", 0, hint(-1)),
            Err(ScanError::syntax(SyntaxKind::Internal, 0))
        );
        assert_eq!(
            scan_double_quoted("a", 0, hint(-1)),
            Err(ScanError::syntax(SyntaxKind::Internal, 0))
        );
        assert_eq!(
            scan_double_quoted("a", 5, hint(-1)),
            Err(ScanError::syntax(SyntaxKind::Internal, 5))
        );
    }

    #[test]
    fn scan_in_flow_without_block_indent_needs_no_indentation() {
        let flow = Hint {
            in_flow: true,
            ..hint(-1)
        };
        assert!(scan_double_quoted("\"a\nb\"", 0, flow).is_ok());
    }

    #[test]
    fn json_like_is_left_to_the_scanner() {
        // The token ends at the closing quote, so a following `:` is the
        // scanner's to classify (it sets `json_like` after a quoted scalar).
        let token = scan_double_quoted("\"a\":b", 0, hint(-1)).expect("scans");
        assert_eq!(token.span.end, 3);
        let json = Hint {
            json_like: true,
            in_flow: true,
            ..hint(-1)
        };
        assert_eq!(scan_double_quoted("\"a\":b", 0, json), Ok(token));
    }

    #[test]
    fn long_inputs_are_handled_without_recursion() {
        let body = "''".repeat(100_000);
        let raw = format!("'{body}'");
        assert_eq!(
            decode_single_quoted(&raw, hint(-1)).map(|s| s.len()),
            Ok(100_000)
        );
        let lines = "a\n".repeat(100_000);
        let raw = format!("\"{lines}\"");
        assert_eq!(
            decode_double_quoted(&raw, hint(-1)).map(|s| s.len()),
            Ok(200_000)
        );
    }

    #[test]
    fn errors_are_value_free() {
        let secret = "SeCrEtVaLuE";
        for raw in [
            format!("\"{secret}\\q\""),
            format!("'{secret}"),
            format!("'{secret}\n---\n'"),
            format!("\"{secret}\u{1}\""),
        ] {
            for result in [
                decode_single_quoted(&raw, hint(-1)),
                decode_double_quoted(&raw, hint(-1)),
            ] {
                if let Err(error) = result {
                    assert!(!format!("{error:?}").contains(secret));
                }
            }
        }
    }

    /// Fixed-seed fragment soup: the scan never panics, a scanned token
    /// decodes, and decoding is deterministic.
    #[test]
    fn random_fragments_scan_and_decode_consistently() {
        const FRAGMENTS: [&str; 24] = [
            "'",
            "\"",
            "\\",
            "\n",
            "\r\n",
            "\r",
            " ",
            "\t",
            "a",
            "b",
            "''",
            "\\n",
            "\\x4",
            "\\u00",
            "\\U0001F600",
            "---",
            "...",
            "\\\n",
            "\u{85}",
            "\u{1}",
            "\\q",
            "  ",
            "é",
            "\\ ",
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        let mut accepted = 0usize;
        for _ in 0..20_000 {
            let len = usize::try_from(next() % 12).unwrap_or(0);
            let text: String = (0..len)
                .map(|_| {
                    let index = usize::try_from(next() % 24).unwrap_or(0);
                    FRAGMENTS.get(index).copied().unwrap_or("")
                })
                .collect();
            for (double, indent) in [(false, -1), (true, -1), (false, 1), (true, 1)] {
                let h = hint(indent);
                let result = scanned(&text, 0, double, h);
                if let Ok(token) = result {
                    accepted += 1;
                    let raw = token.text(&text).expect("span inside text");
                    let decode = if double {
                        decode_double_quoted
                    } else {
                        decode_single_quoted
                    };
                    let first = decode(raw, h).expect("a scanned token decodes");
                    assert_eq!(decode(raw, h), Ok(first));
                }
            }
        }
        assert!(accepted > 100, "{accepted}");
    }
}
