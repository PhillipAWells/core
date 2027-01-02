//! Block scalars (`|` and `>`): scanning and decoding.
//!
//! Contract with the scanner: `scan_block_scalar` is called at the `|` or `>`
//! indicator in block context and returns one `Literal` or `Folded` token that
//! covers the header and the body; `Hint::indent` is the indentation of the
//! enclosing block collection. `decode_block_scalar` turns the token text into
//! the scalar value. Both are pure over their arguments.
//!
//! The token ends after the line break of the last body line, so the scanner
//! resumes at the start of a line. The body holds every line that belongs to
//! the scalar, trailing blank lines included (they matter for the `+`
//! chomping indicator); comment lines and everything less indented after it
//! are left to the scanner. The rules are in `docs/spec-block-scalar.md`.

use super::token::{Hint, ScanError, Token, TokenKind};
use super::trivia::{break_len, is_printable, scan_comment};
use crate::yaml::error::{LimitKind, SyntaxKind};

/// What happens to the line breaks at the end of the scalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chomp {
    /// No indicator: one final line break, trailing blank lines dropped.
    Clip,
    /// `-`: no final line break.
    Strip,
    /// `+`: the final line break and every trailing blank line.
    Keep,
}

/// The parsed header line of a block scalar.
#[derive(Debug, Clone, Copy)]
struct Header {
    folded: bool,
    chomp: Chomp,
    /// The indentation indicator, 1 to 9.
    explicit: Option<usize>,
    /// Offset of the first body line (after the header's line break).
    body_start: usize,
}

/// One line of the text: where it starts, where its content ends (the break
/// excluded) and where the next line starts.
#[derive(Debug, Clone, Copy)]
struct Line {
    start: usize,
    text_end: usize,
    next: usize,
}

impl Line {
    /// The line at byte `pos`, or `None` at the end of the text.
    fn at(text: &str, pos: usize) -> Option<Self> {
        if pos >= text.len() {
            return None;
        }
        let bytes = text.as_bytes();
        let mut end = pos;
        while let Some(byte) = bytes.get(end) {
            if matches!(byte, b'\n' | b'\r') {
                break;
            }
            end = end.saturating_add(1);
        }
        Some(Self {
            start: pos,
            text_end: end,
            next: end.saturating_add(break_len(text, end)),
        })
    }

    /// Returns `true` when a line break ends the line.
    const fn has_break(&self) -> bool {
        self.next > self.text_end
    }

    /// The line text, break excluded.
    fn text<'a>(&self, text: &'a str) -> &'a str {
        text.get(self.start..self.text_end).unwrap_or("")
    }

    /// Number of leading spaces.
    fn spaces(&self, text: &str) -> usize {
        self.text(text).bytes().take_while(|b| *b == b' ').count()
    }

    /// Returns `true` for `---` or `...` at the start of the line followed by
    /// a blank or the end of the line.
    fn is_document_marker(&self, text: &str) -> bool {
        let line = self.text(text);
        (line.starts_with("---") || line.starts_with("..."))
            && matches!(line.as_bytes().get(3), None | Some(b' ' | b'\t'))
    }
}

/// Where the body is and how it is indented.
#[derive(Debug, Clone, Copy)]
struct Layout {
    header: Header,
    /// Number of leading spaces every content line has stripped.
    indent: usize,
    /// Offset after the last body line.
    end: usize,
    /// Bytes of content text, a lower bound of the decoded size.
    payload: usize,
}

/// Parses the header at `start` (the `|` or `>`).
fn parse_header(text: &str, start: usize) -> Result<Header, ScanError> {
    let folded = match text.as_bytes().get(start) {
        Some(b'|') => false,
        Some(b'>') => true,
        _ => return Err(ScanError::syntax(SyntaxKind::UnexpectedCharacter, start)),
    };
    let bad = |at: usize| ScanError::syntax(SyntaxKind::InvalidBlockScalarHeader, at);
    let mut chomp = None;
    let mut explicit = None;
    let mut pos = start.saturating_add(1);
    loop {
        match text.as_bytes().get(pos) {
            Some(sign @ (b'+' | b'-')) if chomp.is_none() => {
                chomp = Some(if *sign == b'+' {
                    Chomp::Keep
                } else {
                    Chomp::Strip
                });
            }
            Some(digit @ b'1'..=b'9') if explicit.is_none() => {
                explicit = Some(usize::from(digit.saturating_sub(b'0')));
            }
            Some(b'+' | b'-' | b'0'..=b'9') => return Err(bad(pos)),
            _ => break,
        }
        pos = pos.saturating_add(1);
    }
    let indicators_end = pos;
    while matches!(text.as_bytes().get(pos), Some(b' ' | b'\t')) {
        pos = pos.saturating_add(1);
    }
    if text.as_bytes().get(pos) == Some(&b'#') {
        if pos == indicators_end {
            return Err(bad(pos));
        }
        pos = scan_comment(text, pos)?;
    }
    let brk = break_len(text, pos);
    if brk == 0 && pos < text.len() {
        return Err(bad(pos));
    }
    Ok(Header {
        folded,
        chomp: chomp.unwrap_or(Chomp::Clip),
        explicit,
        body_start: pos.saturating_add(brk),
    })
}

/// Finds the body of the block scalar whose header starts at `start`.
fn layout(text: &str, start: usize, hint: Hint) -> Result<Layout, ScanError> {
    let header = parse_header(text, start)?;
    // The content is indented more than the parent collection, which is at
    // `hint.indent` (-1 outside any collection).
    let min_indent = usize::try_from(hint.indent.saturating_add(1)).unwrap_or(0);
    let mut indent = header.explicit.map(|digit| {
        let digit = i64::try_from(digit).unwrap_or(0);
        usize::try_from(hint.indent.saturating_add(digit)).unwrap_or(0)
    });
    // The most indented blank line before the first content line.
    let mut widest: Option<(usize, usize)> = None;
    let mut end = header.body_start;
    let mut payload = 0usize;
    let mut pos = header.body_start;
    while let Some(line) = Line::at(text, pos) {
        if line.is_document_marker(text) {
            break;
        }
        let spaces = line.spaces(text);
        let blank = spaces == line.text_end.saturating_sub(line.start);
        let content_indent = match indent {
            Some(indent) => {
                if spaces < indent && !blank {
                    break;
                }
                indent
            }
            None if blank => {
                if widest.is_none_or(|(most, _)| spaces > most) {
                    widest = Some((spaces, line.start));
                }
                end = line.next;
                pos = line.next;
                continue;
            }
            None => {
                if spaces < min_indent {
                    break;
                }
                if let Some((most, at)) = widest
                    && most > spaces
                {
                    return Err(ScanError::syntax(SyntaxKind::InvalidBlockScalarIndent, at));
                }
                indent = Some(spaces);
                spaces
            }
        };
        if !(blank && spaces <= content_indent) {
            let from = line.start.saturating_add(content_indent);
            let content = text.get(from..line.text_end).unwrap_or("");
            if let Some((offset, _)) = content.char_indices().find(|(_, c)| !is_printable(*c)) {
                return Err(ScanError::syntax(
                    SyntaxKind::ControlCharacter,
                    from.saturating_add(offset),
                ));
            }
            payload = payload.saturating_add(content.len());
        }
        end = line.next;
        pos = line.next;
    }
    Ok(Layout {
        header,
        // Without a content line every line of the body is blank.
        indent: indent.unwrap_or(usize::MAX),
        end,
        payload,
    })
}

/// Scans the block scalar whose indicator is at byte `start` of `text`.
///
/// # Errors
///
/// `InvalidBlockScalarHeader` for a malformed header,
/// `InvalidBlockScalarIndent` when a blank line before the first content line
/// is more indented than it, `ControlCharacter` for a character YAML does not
/// allow and `Limit(ScalarBytes)` when the content exceeds
/// `hint.max_scalar_bytes`.
pub(crate) fn scan_block_scalar(text: &str, start: usize, hint: Hint) -> Result<Token, ScanError> {
    let found = layout(text, start, hint)?;
    if found.payload > hint.max_scalar_bytes {
        return Err(ScanError::limit(LimitKind::ScalarBytes, start));
    }
    let kind = if found.header.folded {
        TokenKind::Folded
    } else {
        TokenKind::Literal
    };
    Ok(Token::new(kind, start, found.end))
}

/// Decoded output with the size limit applied as it grows.
struct Out {
    text: String,
    max: usize,
}

impl Out {
    fn push_str(&mut self, part: &str) -> Result<(), ScanError> {
        self.text.push_str(part);
        if self.text.len() > self.max {
            return Err(ScanError::limit(LimitKind::ScalarBytes, 0));
        }
        Ok(())
    }

    fn push_breaks(&mut self, count: usize) -> Result<(), ScanError> {
        if self.text.len().saturating_add(count) > self.max {
            return Err(ScanError::limit(LimitKind::ScalarBytes, 0));
        }
        self.text.extend(std::iter::repeat_n('\n', count));
        Ok(())
    }
}

/// Decodes the text of a block scalar token (header and body).
///
/// # Errors
///
/// The errors of [`scan_block_scalar`], at offsets inside `raw`, and
/// `Internal` when `raw` is not what the scanner produced for `hint`.
pub(crate) fn decode_block_scalar(raw: &str, hint: Hint) -> Result<String, ScanError> {
    let found = layout(raw, 0, hint)?;
    if found.end != raw.len() {
        return Err(ScanError::syntax(SyntaxKind::Internal, found.end));
    }
    let folded = found.header.folded;
    let mut out = Out {
        text: String::new(),
        max: hint.max_scalar_bytes,
    };
    // Whether the previous content line is more indented (starts with white).
    let mut previous: Option<bool> = None;
    let mut empties = 0usize;
    let mut last_has_break = true;
    let mut pos = found.header.body_start;
    while let Some(line) = Line::at(raw, pos) {
        pos = line.next;
        let spaces = line.spaces(raw);
        let blank = spaces == line.text_end.saturating_sub(line.start);
        if blank && spaces <= found.indent {
            // A blank line at the end of the text has no break but still
            // counts: the end of the input ends the line.
            empties = empties.saturating_add(1);
            continue;
        }
        if spaces < found.indent {
            return Err(ScanError::syntax(SyntaxKind::BadIndentation, line.start));
        }
        let content = raw
            .get(line.start.saturating_add(found.indent)..line.text_end)
            .unwrap_or("");
        let spaced = content.starts_with([' ', '\t']);
        match previous {
            None => out.push_breaks(empties)?,
            Some(before) if folded && !before && !spaced => {
                if empties == 0 {
                    out.push_str(" ")?;
                } else {
                    out.push_breaks(empties)?;
                }
            }
            Some(_) => out.push_breaks(empties.saturating_add(1))?,
        }
        out.push_str(content)?;
        previous = Some(spaced);
        empties = 0;
        // A whitespace-only line is an empty line that the end of the input
        // terminates like a break.
        last_has_break = line.has_break() || content.bytes().all(|b| b == b' ');
    }
    let trailing = match (previous, found.header.chomp) {
        (None, Chomp::Keep) => empties,
        (Some(_), _) if !last_has_break => 0,
        (Some(_), Chomp::Clip) => 1,
        (Some(_), Chomp::Keep) => empties.saturating_add(1),
        _ => 0,
    };
    out.push_breaks(trailing)?;
    Ok(out.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hint(indent: i64) -> Hint {
        Hint {
            indent,
            in_flow: false,
            json_like: false,
            max_scalar_bytes: 1 << 20,
        }
    }

    /// Scans at offset 0, decodes the token and returns the value and the
    /// text the token left over.
    fn run(src: &str, indent: i64) -> Result<(String, &str), ScanError> {
        run_with(src, hint(indent))
    }

    fn run_with(src: &str, hint: Hint) -> Result<(String, &str), ScanError> {
        let token = scan_block_scalar(src, 0, hint)?;
        assert_eq!(token.span.start, 0);
        assert!(token.span.end > 0 && token.span.end <= src.len());
        assert!(src.is_char_boundary(token.span.end));
        let raw = token.text(src).expect("span inside text");
        let value = decode_block_scalar(raw, hint)?;
        Ok((value, src.get(token.span.end..).expect("rest")))
    }

    /// Value and left-over text of a scalar scanned at the parent indent.
    macro_rules! ok {
        ($name:ident, $indent:expr, $src:expr, $value:expr, $rest:expr) => {
            #[test]
            fn $name() {
                let (value, rest) = run($src, $indent).expect("a scalar");
                assert_eq!(value, $value);
                assert_eq!(rest, $rest);
            }
        };
    }

    macro_rules! fails {
        ($name:ident, $indent:expr, $src:expr, $kind:ident, $offset:expr) => {
            #[test]
            fn $name() {
                assert_eq!(
                    run($src, $indent).err(),
                    Some(ScanError::syntax(SyntaxKind::$kind, $offset))
                );
            }
        };
    }

    // ---- literal and folded basics ----------------------------------------

    ok!(literal_keeps_line_breaks, 0, "|\n a\n b\n", "a\nb\n", "");
    ok!(folded_joins_lines, 0, ">\n a\n b\n", "a b\n", "");
    ok!(literal_single_line, 0, "|\n a\n", "a\n", "");
    ok!(folded_single_line, 0, ">\n a\n", "a\n", "");
    ok!(
        literal_top_level_at_column_zero,
        -1,
        "|\na\nb\n",
        "a\nb\n",
        ""
    );
    ok!(
        folded_top_level_at_column_zero,
        -1,
        ">\na\nb\n",
        "a b\n",
        ""
    );
    ok!(
        literal_preserves_trailing_spaces,
        0,
        "|\n a  \n",
        "a  \n",
        ""
    );
    ok!(literal_multibyte, 0, "|\n é€\n", "é€\n", "");
    ok!(
        literal_nel_is_content,
        0,
        "|\n a\u{85}b\n",
        "a\u{85}b\n",
        ""
    );
    ok!(
        literal_ls_is_content,
        0,
        "|\n a\u{2028}b\n",
        "a\u{2028}b\n",
        ""
    );

    // ---- chomping ---------------------------------------------------------

    ok!(clip_drops_trailing_blank_lines, 0, "|\n a\n\n\n", "a\n", "");
    ok!(strip_drops_final_break, 0, "|-\n a\n", "a", "");
    ok!(strip_drops_trailing_blank_lines, 0, "|-\n a\n\n", "a", "");
    ok!(
        keep_keeps_trailing_blank_lines,
        0,
        "|+\n a\n\n",
        "a\n\n",
        ""
    );
    ok!(
        keep_keeps_many_blank_lines,
        0,
        "|+\n a\n\n\n\n",
        "a\n\n\n\n",
        ""
    );
    ok!(folded_keep, 0, ">+\n a\n b\n\n", "a b\n\n", "");
    ok!(folded_strip, 0, ">-\n a\n b\n", "a b", "");
    ok!(folded_clip_blank_tail, 0, ">\n a\n\n", "a\n", "");
    ok!(keep_of_blank_lines_only, 0, "|+\n\n\n", "\n\n", "");
    ok!(clip_of_blank_lines_only, 0, "|\n\n\n", "", "");
    ok!(strip_of_blank_lines_only, 0, "|-\n\n", "", "");
    ok!(empty_body_clip, 0, "|\n", "", "");
    ok!(empty_body_strip, 0, "|-\n", "", "");
    ok!(empty_body_keep, 0, "|+\n", "", "");
    ok!(header_at_end_of_text, 0, "|", "", "");
    ok!(header_at_end_of_text_keep, 0, ">+", "", "");
    ok!(keep_between_keys, 0, "|+\n\nnext: 1\n", "\n", "next: 1\n");

    // ---- explicit indentation indicator ------------------------------------

    ok!(
        explicit_indent_keeps_extra_spaces,
        0,
        "|2\n   a\n",
        " a\n",
        ""
    );
    ok!(explicit_then_strip, 0, "|2-\n  a\n", "a", "");
    ok!(strip_then_explicit, 0, "|-2\n  a\n", "a", "");
    ok!(explicit_then_keep, 0, "|1+\n a\n\n", "a\n\n", "");
    ok!(keep_then_explicit_folded, 0, ">+1\n a\n b\n", "a b\n", "");
    ok!(explicit_is_relative_to_parent, 2, "|1\n   a\n", "a\n", "");
    ok!(explicit_top_level_is_zero_based, -1, "|1\n a\n", " a\n", "");
    ok!(explicit_nine, 0, "|9\n         a\n", "a\n", "");
    ok!(
        explicit_nine_ends_at_eight,
        0,
        "|9\n        a\n",
        "",
        "        a\n"
    );
    ok!(
        explicit_blank_line_wider_than_content_is_content,
        0,
        "|1\n   \n a\n",
        "  \na\n",
        ""
    );
    ok!(
        explicit_first_line_more_indented,
        0,
        "|1\n   a\n b\n",
        "  a\nb\n",
        ""
    );
    ok!(
        explicit_ends_on_less_indented_line,
        0,
        "|2\n  a\n b\n",
        "a\n",
        " b\n"
    );

    // ---- header comments and whitespace -------------------------------------

    ok!(header_comment, 0, "| # c\n a\n", "a\n", "");
    ok!(header_comment_folded, 0, ">- # c\n a\n", "a", "");
    ok!(header_tab_before_comment, 0, "|\t# c\n a\n", "a\n", "");
    ok!(header_trailing_spaces, 0, "| \n a\n", "a\n", "");
    ok!(header_comment_at_end_of_text, 0, "| # c", "", "");
    ok!(
        header_comment_with_indicators,
        0,
        "|+1 # c\n a\n",
        "a\n",
        ""
    );

    // ---- termination --------------------------------------------------------

    ok!(ends_at_dedent, 0, "|\n a\nb: 1\n", "a\n", "b: 1\n");
    ok!(
        ends_at_less_indented_comment,
        0,
        "|\n a\n# c\n",
        "a\n",
        "# c\n"
    );
    ok!(
        ends_at_document_start,
        0,
        "|\n a\n---\nb\n",
        "a\n",
        "---\nb\n"
    );
    ok!(ends_at_document_end, 0, "|\n a\n...\n", "a\n", "...\n");
    ok!(
        top_level_ends_at_document_start,
        -1,
        "|\na\n---\n",
        "a\n",
        "---\n"
    );
    ok!(
        top_level_ends_at_document_end_marker,
        -1,
        "|\na\n... # x\n",
        "a\n",
        "... # x\n"
    );
    ok!(
        marker_like_text_is_content,
        -1,
        "|\n---x\n...y\n",
        "---x\n...y\n",
        ""
    );
    ok!(indented_marker_is_content, 0, "|\n --- d\n", "--- d\n", "");
    ok!(
        blank_lines_before_next_key,
        0,
        "|\n a\n\n\nb: 1\n",
        "a\n",
        "b: 1\n"
    );
    ok!(only_blank_lines_then_comment, 0, "|\n \n# c\n", "", "# c\n");
    ok!(
        keep_blank_lines_then_comment,
        0,
        "|+\n \n# c\n",
        "\n",
        "# c\n"
    );
    ok!(sequence_parent, 0, "|\n  a\n  b\n- c\n", "a\nb\n", "- c\n");
    ok!(
        nested_parent_indent,
        4,
        "|\n     a\n    b\n",
        "a\n",
        "    b\n"
    );
    ok!(
        scalar_ends_before_less_indented_text_line,
        2,
        ">\n   a\n  b\n",
        "a\n",
        "  b\n"
    );

    // ---- content ------------------------------------------------------------

    ok!(
        content_with_indicators,
        0,
        "|\n # a\n b: c\n - d\n --- d\n",
        "# a\nb: c\n- d\n--- d\n",
        ""
    );
    ok!(
        literal_more_indented_lines,
        0,
        "|\n a\n   b\n c\n",
        "a\n  b\nc\n",
        ""
    );
    ok!(
        literal_tab_in_content,
        0,
        "|\n a\tb\n \tc\n",
        "a\tb\n\tc\n",
        ""
    );
    ok!(top_level_tab_is_content, -1, "|\n\ta\n", "\ta\n", "");
    ok!(tab_at_column_zero_ends_scalar, 0, "|\n\ta\n", "", "\ta\n");
    ok!(
        literal_blank_line_between,
        0,
        "|\n a\n\n b\n",
        "a\n\nb\n",
        ""
    );
    ok!(
        literal_short_blank_line,
        0,
        "|\n  a\n \n  b\n",
        "a\n\nb\n",
        ""
    );
    ok!(
        literal_whitespace_only_line_is_content,
        0,
        "|\n a\n   \n b\n",
        "a\n  \nb\n",
        ""
    );
    ok!(leading_blank_lines, 0, "|\n\n a\n", "\na\n", "");
    ok!(
        leading_blank_lines_with_spaces,
        0,
        "|\n \n  \n  a\n",
        "\n\na\n",
        ""
    );
    ok!(
        leading_blank_equal_to_content,
        0,
        "|\n  \n  a\n",
        "\na\n",
        ""
    );
    ok!(folded_leading_blank_lines, 0, ">\n\n a\n", "\na\n", "");
    ok!(literal_blank_only_with_more_spaces, 0, "|\n   \n", "", "");
    ok!(
        literal_blank_only_keep_counts_lines,
        0,
        "|+\n   \n  \n",
        "\n\n",
        ""
    );

    // ---- folding ------------------------------------------------------------

    ok!(
        folded_blank_line_is_newline,
        0,
        ">\n a\n\n b\n",
        "a\nb\n",
        ""
    );
    ok!(folded_two_blank_lines, 0, ">\n a\n\n\n b\n", "a\n\nb\n", "");
    ok!(
        folded_more_indented_keeps_breaks,
        0,
        ">\n a\n   b\n c\n",
        "a\n  b\nc\n",
        ""
    );
    ok!(
        folded_more_indented_with_blank,
        0,
        ">\n a\n  b\n\n c\n",
        "a\n b\n\nc\n",
        ""
    );
    ok!(
        folded_spaced_run,
        0,
        ">\n  a\n   b\n   c\n",
        "a\n b\n c\n",
        ""
    );
    ok!(
        folded_tab_line_is_spaced,
        0,
        ">\n a\n \tb\n c\n",
        "a\n\tb\nc\n",
        ""
    );
    ok!(
        folded_whitespace_only_line,
        0,
        ">\n a\n   \n b\n",
        "a\n  \nb\n",
        ""
    );
    ok!(folded_three_lines, 0, ">\n a\n b\n c\n", "a b c\n", "");
    ok!(
        folded_paragraphs,
        0,
        ">\n folded\n line\n\n next\n line\n",
        "folded line\nnext line\n",
        ""
    );
    ok!(
        folded_text_trailing_space_kept,
        0,
        ">\n foo \n bar\n",
        "foo  bar\n",
        ""
    );
    ok!(
        folded_tab_after_blank,
        0,
        ">\n  foo \n \n  \t bar\n\n  baz\n",
        "foo \n\n\t bar\n\nbaz\n",
        ""
    );
    ok!(first_line_sets_the_indent, 0, ">\n  a\n b\n", "a\n", " b\n");

    // ---- line breaks --------------------------------------------------------

    ok!(crlf_literal, 0, "|\r\n a\r\n b\r\n", "a\nb\n", "");
    ok!(crlf_folded, 0, ">\r\n a\r\n b\r\n", "a b\n", "");
    ok!(crlf_keep_blank_lines, 0, "|+\r\n a\r\n\r\n", "a\n\n", "");
    ok!(cr_only_literal, 0, "|\r a\r b\r", "a\nb\n", "");
    ok!(
        crlf_rest_is_untouched,
        0,
        "|\r\n a\r\nb: 1\r\n",
        "a\n",
        "b: 1\r\n"
    );
    ok!(crlf_header_comment, 0, "| # c\r\n a\r\n", "a\n", "");
    ok!(no_final_break_literal, 0, "|\n a", "a", "");
    ok!(no_final_break_folded, 0, ">\n a\n b", "a b", "");
    ok!(no_final_break_keep, 0, "|+\n a", "a", "");
    ok!(final_spaces_without_break, 0, "|\n a\n  ", "a\n \n", "");
    // JEF9/02: a keep scalar of one blank line at the end of the text.
    ok!(keep_blank_line_without_break, 0, "|+\n   ", "\n", "");
    // L24T/01: an over-indented blank last line is content with a break.
    ok!(
        over_indented_blank_last_line,
        0,
        "|\n  x\n   ",
        "x\n \n",
        ""
    );

    // ---- header errors ------------------------------------------------------

    fails!(
        header_text_after_indicator,
        0,
        "| x\n a\n",
        InvalidBlockScalarHeader,
        2
    );
    fails!(
        header_letter_directly,
        0,
        "|a\n",
        InvalidBlockScalarHeader,
        1
    );
    fails!(
        header_zero_indent,
        0,
        "|0\n a\n",
        InvalidBlockScalarHeader,
        1
    );
    fails!(
        header_ten_indent,
        0,
        "|10\n a\n",
        InvalidBlockScalarHeader,
        2
    );
    fails!(
        header_two_digits,
        0,
        "|12\n a\n",
        InvalidBlockScalarHeader,
        2
    );
    fails!(
        header_two_signs,
        0,
        "|--\n a\n",
        InvalidBlockScalarHeader,
        2
    );
    fails!(
        header_both_signs,
        0,
        "|+-\n a\n",
        InvalidBlockScalarHeader,
        2
    );
    fails!(
        header_digit_sign_digit,
        0,
        "|1-2\n a\n",
        InvalidBlockScalarHeader,
        3
    );
    fails!(
        header_comment_needs_space,
        0,
        "|#c\n a\n",
        InvalidBlockScalarHeader,
        1
    );
    fails!(
        header_comment_needs_space_after_sign,
        0,
        ">-#c\n a\n",
        InvalidBlockScalarHeader,
        2
    );
    fails!(
        header_control_in_comment,
        0,
        "| #\u{1}\n a\n",
        ControlCharacter,
        3
    );

    // ---- indentation and content errors -----------------------------------------

    fails!(
        leading_blank_more_indented,
        0,
        "|\n   \n a\n",
        InvalidBlockScalarIndent,
        2
    );
    fails!(
        leading_blank_more_indented_folded,
        0,
        ">\n     \n  more\n  lines\n",
        InvalidBlockScalarIndent,
        2
    );
    fails!(
        widest_blank_line_is_reported,
        0,
        "|\n \n    \n  a\n",
        InvalidBlockScalarIndent,
        4
    );
    fails!(
        blank_lines_then_comment_line_as_content,
        0,
        ">\n \n  \n   \n # comment\n",
        InvalidBlockScalarIndent,
        7
    );
    fails!(
        control_character_in_body,
        0,
        "|\n a\u{1}\n",
        ControlCharacter,
        4
    );
    fails!(
        control_character_in_later_line,
        0,
        "|\n a\n b\u{7f}\n",
        ControlCharacter,
        7
    );
    fails!(not_a_block_scalar, 0, "x", UnexpectedCharacter, 0);

    // ---- limits, offsets and tokens ----------------------------------------------

    #[test]
    fn token_kinds_and_spans() {
        let literal = scan_block_scalar("|\n a\nb", 0, hint(0)).expect("scalar");
        assert_eq!(literal, Token::new(TokenKind::Literal, 0, 5));
        let folded = scan_block_scalar(">-\n a\nb", 0, hint(0)).expect("scalar");
        assert_eq!(folded, Token::new(TokenKind::Folded, 0, 6));
    }

    #[test]
    fn scans_at_an_offset() {
        let text = "key: |\n  a\n  b\nnext: 1\n";
        let token = scan_block_scalar(text, 5, hint(0)).expect("scalar");
        assert_eq!(token.span.start, 5);
        assert_eq!(token.text(text), Some("|\n  a\n  b\n"));
        assert_eq!(
            decode_block_scalar("|\n  a\n  b\n", hint(0)).as_deref(),
            Ok("a\nb\n")
        );
    }

    #[test]
    fn error_offsets_are_absolute() {
        let text = "key: |x\n";
        assert_eq!(
            scan_block_scalar(text, 5, hint(0)).err(),
            Some(ScanError::syntax(SyntaxKind::InvalidBlockScalarHeader, 6))
        );
    }

    #[test]
    fn content_size_limit_at_both_sides() {
        let limited = Hint {
            max_scalar_bytes: 5,
            ..hint(0)
        };
        assert_eq!(
            run_with("|\n abcd\n", limited),
            Ok(("abcd\n".to_owned(), ""))
        );
        assert_eq!(
            run_with("|\n abcde\n", limited).err(),
            Some(ScanError::limit(LimitKind::ScalarBytes, 0))
        );
        let tight = Hint {
            max_scalar_bytes: 4,
            ..hint(0)
        };
        // The content fits, the decoded value with its final break does not.
        assert_eq!(
            run_with("|\n abcd\n", tight).err(),
            Some(ScanError::limit(LimitKind::ScalarBytes, 0))
        );
        assert_eq!(run_with("|-\n abcd\n", tight), Ok(("abcd".to_owned(), "")));
    }

    #[test]
    fn many_blank_lines_respect_the_limit() {
        let limited = Hint {
            max_scalar_bytes: 10,
            ..hint(0)
        };
        let text = format!("|+\n{}", "\n".repeat(11));
        assert_eq!(
            run_with(&text, limited).err(),
            Some(ScanError::limit(LimitKind::ScalarBytes, 0))
        );
        let text = format!("|+\n{}", "\n".repeat(10));
        assert_eq!(run_with(&text, limited).map(|(v, _)| v.len()), Ok(10));
    }

    #[test]
    fn decode_rejects_text_the_scanner_did_not_produce() {
        assert_eq!(
            decode_block_scalar("|\n a\nb\n", hint(0)).err(),
            Some(ScanError::syntax(SyntaxKind::Internal, 5))
        );
        assert_eq!(
            decode_block_scalar("x", hint(0)).err(),
            Some(ScanError::syntax(SyntaxKind::UnexpectedCharacter, 0))
        );
    }

    #[test]
    fn decode_depends_on_the_parent_indent() {
        let raw = "|\n   a\n";
        assert_eq!(decode_block_scalar(raw, hint(0)).as_deref(), Ok("a\n"));
        assert_eq!(decode_block_scalar(raw, hint(2)).as_deref(), Ok("a\n"));
        // At parent indent 3 the line is not content: the body ends before it.
        assert_eq!(
            decode_block_scalar(raw, hint(3)).err(),
            Some(ScanError::syntax(SyntaxKind::Internal, 2))
        );
    }

    #[test]
    fn errors_and_tokens_are_value_free() {
        let secret = "SeCrEtVaLuE";
        let text = format!("|\n {secret}\u{1}\n");
        let error = scan_block_scalar(&text, 0, hint(0)).expect_err("control character");
        assert!(!format!("{error:?}").contains(secret));
        let text = format!("| {secret}\n");
        let error = scan_block_scalar(&text, 0, hint(0)).expect_err("bad header");
        assert!(!format!("{error:?}").contains(secret));
        let token = scan_block_scalar(&format!("|\n {secret}\n"), 0, hint(0)).expect("scalar");
        assert!(!format!("{token:?}").contains(secret));
    }

    #[test]
    fn token_and_rest_tile_the_text() {
        for (text, indent) in [
            ("|\n a\n\n# c\nrest", 0),
            (">+\r\n a\r\n\r\n\r\n", 0),
            ("|1\n  a\n b\n", 0),
            ("|\n", 0),
            ("|", -1),
            ("|\n\n\n", -1),
        ] {
            let token = scan_block_scalar(text, 0, hint(indent)).expect("scalar");
            assert_eq!(token.span.start, 0);
            assert!(token.span.end <= text.len());
            assert!(text.is_char_boundary(token.span.end));
            // The scanner resumes at a line start (or the end).
            assert!(
                token.span.end == text.len()
                    || text
                        .get(..token.span.end)
                        .is_some_and(|head| head.ends_with(['\n', '\r']))
            );
        }
    }

    #[test]
    fn work_is_linear_in_the_input() {
        let body = " line of text\n\n   more indented\n".repeat(20_000);
        let text = format!(">+\n{body}");
        let (value, rest) = run(&text, 0).expect("scalar");
        assert_eq!(rest, "");
        assert!(value.len() <= text.len());
        // A long blank tail is one pass too.
        let text = format!("|+\n{}", " \n".repeat(100_000));
        let (value, _) = run(&text, 0).expect("scalar");
        assert_eq!(value.len(), 100_000);
    }

    #[test]
    fn pseudo_random_bodies_never_panic_and_stay_inside_the_text() {
        const PIECES: [&str; 14] = [
            "|", ">", "-", "+", "1", " ", "  ", "\t", "\n", "\r\n", "a", "# c", "---\n", "é",
        ];
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = move || {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        };
        for _ in 0..20_000 {
            let mut text = String::from("|");
            for _ in 0..usize::try_from(next() % 16).unwrap_or(0) {
                let index = usize::try_from(next() % 14).unwrap_or(0);
                text.push_str(PIECES.get(index).copied().unwrap_or(""));
            }
            for indent in [-1, 0, 2] {
                if let Ok(token) = scan_block_scalar(&text, 0, hint(indent)) {
                    assert!(token.span.end <= text.len());
                    let raw = token.text(&text).expect("inside");
                    assert!(decode_block_scalar(raw, hint(indent)).is_ok(), "{text:?}");
                }
            }
        }
    }
}
