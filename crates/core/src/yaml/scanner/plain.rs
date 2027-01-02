//! Plain scalars: scanning and decoding.
//!
//! Contract with the scanner: `scan_plain` is called at the first character of
//! a plain scalar and returns one `Plain` token starting at `start`, non-empty
//! and ending inside `text`; `decode_plain` turns the token text into the
//! scalar value. Both are pure over their arguments. The rules are in
//! `docs/spec-plain.md`.

use super::reader::BOM;
use super::token::{Hint, ScanError, Token, TokenKind};
use super::trivia::{break_len, is_blank, is_break, is_flow_indicator, is_printable, is_white};
use crate::yaml::error::{LimitKind, SyntaxKind};

/// Where the scan of one line stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineEnd {
    /// At a line break (the offset of its first byte).
    Break(usize),
    /// At a character that ends the scalar: `: `, ` #`, a flow indicator.
    Stop,
    /// At the end of the text.
    Eof,
}

/// The result of scanning the content of one line.
#[derive(Debug, Clone, Copy)]
struct Line {
    /// End offset of the last content character (the start when none).
    last: usize,
    /// Decoded bytes of the content, inner whitespace included.
    bytes: usize,
    end: LineEnd,
}

/// The character at byte offset `pos`.
fn char_at(text: &str, pos: usize) -> Option<char> {
    text.get(pos..).and_then(|rest| rest.chars().next())
}

/// `ns-plain-safe`: a non-blank character that is not a flow indicator in flow
/// context.
const fn is_safe(c: char, in_flow: bool) -> bool {
    !is_blank(c) && !(in_flow && is_flow_indicator(c))
}

/// Checks the first character of a plain scalar (`ns-plain-first`).
fn check_first(text: &str, start: usize, hint: Hint) -> Result<(), ScanError> {
    let Some(c) = char_at(text, start) else {
        return Err(ScanError::syntax(SyntaxKind::UnexpectedCharacter, start));
    };
    match c {
        '@' | '`' => Err(ScanError::syntax(SyntaxKind::ReservedIndicator, start)),
        '-' | '?' | ':' => {
            let next = char_at(text, start.saturating_add(1));
            if next.is_some_and(|n| is_safe(n, hint.in_flow)) {
                Ok(())
            } else {
                Err(ScanError::syntax(SyntaxKind::UnexpectedCharacter, start))
            }
        }
        ',' | '[' | ']' | '{' | '}' | '#' | '&' | '*' | '!' | '|' | '>' | '\'' | '"' | '%' => {
            Err(ScanError::syntax(SyntaxKind::UnexpectedCharacter, start))
        }
        _ if is_blank(c) => Err(ScanError::syntax(SyntaxKind::UnexpectedCharacter, start)),
        _ => Ok(()),
    }
}

/// Scans the content of one line from `pos` up to a break, the end of the
/// text or a character that ends the scalar. Trailing whitespace is not
/// content.
fn scan_line(text: &str, pos: usize, hint: Hint) -> Result<Line, ScanError> {
    let mut i = pos;
    let mut last = pos;
    let mut bytes = 0usize;
    let mut pending_white = 0usize;
    let end = loop {
        let Some(c) = char_at(text, i) else {
            break LineEnd::Eof;
        };
        if is_break(c) {
            break LineEnd::Break(i);
        }
        if is_white(c) {
            pending_white = pending_white.saturating_add(1);
            i = i.saturating_add(1);
            continue;
        }
        if c == '#' && (pending_white > 0 || i == pos) {
            break LineEnd::Stop;
        }
        if c == ':' {
            let next = char_at(text, i.saturating_add(1));
            if next.is_none_or(|n| is_blank(n) || (hint.in_flow && is_flow_indicator(n))) {
                break LineEnd::Stop;
            }
        }
        if hint.in_flow && is_flow_indicator(c) {
            break LineEnd::Stop;
        }
        if c == BOM {
            return Err(ScanError::syntax(SyntaxKind::MisplacedByteOrderMark, i));
        }
        if !is_printable(c) {
            return Err(ScanError::syntax(SyntaxKind::ControlCharacter, i));
        }
        bytes = bytes
            .saturating_add(pending_white)
            .saturating_add(c.len_utf8());
        pending_white = 0;
        i = i.saturating_add(c.len_utf8());
        last = i;
    };
    Ok(Line { last, bytes, end })
}

/// Returns `true` when a document marker (`---` or `...`) starts at `pos`.
fn is_document_marker(text: &str, pos: usize) -> bool {
    let rest = text.get(pos..).unwrap_or("");
    (rest.starts_with("---") || rest.starts_with("..."))
        && matches!(
            text.as_bytes().get(pos.saturating_add(3)),
            None | Some(b' ' | b'\t' | b'\n' | b'\r')
        )
}

/// Looks past the break at `brk` and the empty lines after it for a line that
/// continues the scalar. Returns the number of breaks passed and the offset
/// of the first content character, or `None` when the scalar ends.
fn find_continuation(text: &str, brk: usize, hint: Hint) -> Option<(usize, usize)> {
    let mut p = brk;
    let mut breaks = 0usize;
    loop {
        p = p.saturating_add(break_len(text, p));
        breaks = breaks.saturating_add(1);
        let mut spaces = 0usize;
        while text.as_bytes().get(p.saturating_add(spaces)) == Some(&b' ') {
            spaces = spaces.saturating_add(1);
        }
        let mut q = p.saturating_add(spaces);
        while text
            .as_bytes()
            .get(q)
            .is_some_and(|b| matches!(b, b' ' | b'\t'))
        {
            q = q.saturating_add(1);
        }
        match char_at(text, q) {
            None => return None,
            Some(c) if is_break(c) => p = q,
            Some(_) => {
                // The continuation must be indented more than the enclosing block.
                let indent = i64::try_from(spaces).unwrap_or(i64::MAX);
                if indent <= hint.indent || (q == p && is_document_marker(text, p)) {
                    return None;
                }
                return Some((breaks, q));
            }
        }
    }
}

/// Bytes the folding of `breaks` line breaks between two lines produces.
const fn fold_bytes(breaks: usize) -> usize {
    if breaks <= 1 { breaks } else { breaks - 1 }
}

/// Scans the plain scalar that starts at byte `start` of `text`.
///
/// The token covers the scalar's source text: continuation lines and the
/// breaks and indentation between them included, trailing whitespace and
/// breaks excluded. In block context `: ` and ` #` end the scalar; in flow
/// context the flow indicators and `:` before one do too. A continuation line
/// must be indented more than `hint.indent`, must not be a document marker
/// at column 0 and must not start with a character that ends a scalar.
///
/// # Errors
///
/// `ReservedIndicator` for `@` or a backtick as first character,
/// `UnexpectedCharacter` for any other indicator that cannot start a plain
/// scalar, `ControlCharacter` and `MisplacedByteOrderMark` inside the text,
/// `Limit(ScalarBytes)` when the decoded value exceeds `hint.max_scalar_bytes`.
pub(crate) fn scan_plain(text: &str, start: usize, hint: Hint) -> Result<Token, ScanError> {
    check_first(text, start, hint)?;
    let mut line = scan_line(text, start, hint)?;
    let mut end = line.last;
    let mut decoded = line.bytes;
    let limit = |decoded: usize| {
        if decoded > hint.max_scalar_bytes {
            Err(ScanError::limit(LimitKind::ScalarBytes, start))
        } else {
            Ok(())
        }
    };
    limit(decoded)?;
    while let LineEnd::Break(brk) = line.end {
        let Some((breaks, q)) = find_continuation(text, brk, hint) else {
            break;
        };
        let next = scan_line(text, q, hint)?;
        if next.last == q {
            break;
        }
        decoded = decoded
            .saturating_add(fold_bytes(breaks))
            .saturating_add(next.bytes);
        limit(decoded)?;
        end = next.last;
        line = next;
    }
    if end <= start {
        return Err(ScanError::syntax(SyntaxKind::UnexpectedCharacter, start));
    }
    Ok(Token::new(TokenKind::Plain, start, end))
}

/// Decodes the text of a plain scalar token (line folding applied).
///
/// Each line break between two content lines becomes one space; `n` breaks
/// (a break and `n - 1` empty lines) become `n - 1` line feeds. Leading and
/// trailing whitespace of continuation lines is dropped, CR and CRLF count as
/// one break. The first line is kept as written.
///
/// # Errors
///
/// `Limit(ScalarBytes)` at offset 0 when the result exceeds
/// `hint.max_scalar_bytes`.
pub(crate) fn decode_plain(raw: &str, hint: Hint) -> Result<String, ScanError> {
    let too_long = || ScanError::limit(LimitKind::ScalarBytes, 0);
    // Folding only shortens the text, so the raw length (within the limit)
    // is enough.
    let mut out = String::with_capacity(raw.len().min(hint.max_scalar_bytes));
    let mut rest = raw;
    let mut first = true;
    let mut pending = 0usize;
    let mut have = false;
    loop {
        let (line, tail) = match rest.find(is_break) {
            Some(i) => {
                let line = rest.get(..i).unwrap_or("");
                let tail = rest.get(i..).unwrap_or("");
                let tail = tail
                    .strip_prefix("\r\n")
                    .or_else(|| tail.get(1..))
                    .unwrap_or("");
                (line, Some(tail))
            }
            None => (rest, None),
        };
        let trimmed = if first {
            line.trim_end_matches(is_white)
        } else {
            pending = pending.saturating_add(1);
            line.trim_matches(is_white)
        };
        if !trimmed.is_empty() {
            if have {
                let folds = fold_bytes(pending);
                if out.len().saturating_add(folds) > hint.max_scalar_bytes {
                    return Err(too_long());
                }
                out.push_str(if pending <= 1 { " " } else { "" });
                for _ in 1..pending {
                    out.push('\n');
                }
            }
            if out.len().saturating_add(trimmed.len()) > hint.max_scalar_bytes {
                return Err(too_long());
            }
            out.push_str(trimmed);
            pending = 0;
            have = true;
        }
        first = false;
        match tail {
            Some(tail) => rest = tail,
            None => break,
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn hint(indent: i64, in_flow: bool) -> Hint {
        Hint {
            indent,
            in_flow,
            json_like: false,
            max_scalar_bytes: 1 << 20,
        }
    }

    /// Scans at 0 and returns the token text.
    fn scan(text: &str, indent: i64, in_flow: bool) -> Result<&str, ScanError> {
        let token = scan_plain(text, 0, hint(indent, in_flow))?;
        assert_eq!(token.kind, TokenKind::Plain);
        assert_eq!(token.span.start, 0);
        Ok(token.text(text).expect("span inside text"))
    }

    fn err(text: &str, indent: i64, in_flow: bool) -> (SyntaxKind, usize) {
        match scan(text, indent, in_flow) {
            Err(ScanError {
                reason: super::super::token::Reason::Syntax(kind),
                offset,
            }) => (kind, offset),
            other => panic!("expected a syntax error for {text:?}, got {other:?}"),
        }
    }

    /// `(input, indent, in_flow, token text, decoded value)`.
    type Row = (&'static str, i64, bool, &'static str, &'static str);

    fn check_rows(rows: &[Row]) {
        for &(input, indent, in_flow, raw, value) in rows {
            let got = scan(input, indent, in_flow).unwrap_or_else(|e| {
                panic!("{input:?} (indent {indent}, flow {in_flow}) failed: {e:?}")
            });
            assert_eq!(
                got, raw,
                "token of {input:?} (indent {indent}, flow {in_flow})"
            );
            assert_eq!(
                decode_plain(got, hint(indent, in_flow)).as_deref(),
                Ok(value),
                "value of {input:?}"
            );
        }
    }

    #[test]
    fn single_line_block() {
        check_rows(&[
            ("abc", -1, false, "abc", "abc"),
            ("abc def", -1, false, "abc def", "abc def"),
            ("abc  \n", -1, false, "abc", "abc"),
            ("abc \t \r\n", -1, false, "abc", "abc"),
            ("a: b", -1, false, "a", "a"),
            ("a:\n", -1, false, "a", "a"),
            ("a:", -1, false, "a", "a"),
            ("a:\tb", -1, false, "a", "a"),
            ("a:b", -1, false, "a:b", "a:b"),
            ("a::b", -1, false, "a::b", "a::b"),
            ("a:b: c", -1, false, "a:b", "a:b"),
            (
                "http://x.y/z?q=1#f",
                -1,
                false,
                "http://x.y/z?q=1#f",
                "http://x.y/z?q=1#f",
            ),
            ("-foo", -1, false, "-foo", "-foo"),
            ("--foo", -1, false, "--foo", "--foo"),
            ("-1", -1, false, "-1", "-1"),
            ("?foo", -1, false, "?foo", "?foo"),
            (":foo", -1, false, ":foo", ":foo"),
            ("::", -1, false, ":", ":"),
            ("::a", -1, false, "::a", "::a"),
            (":::", -1, false, "::", "::"),
            ("a #c", -1, false, "a", "a"),
            ("a\t#c", -1, false, "a", "a"),
            ("a#c", -1, false, "a#c", "a#c"),
            ("a # b # c", -1, false, "a", "a"),
            ("a,b", -1, false, "a,b", "a,b"),
            ("a[b]{c},d", -1, false, "a[b]{c},d", "a[b]{c},d"),
            ("a]", -1, false, "a]", "a]"),
            ("a:]", -1, false, "a:]", "a:]"),
            ("a:,", -1, false, "a:,", "a:,"),
            ("-,", -1, false, "-,", "-,"),
            ("a'b\"c", -1, false, "a'b\"c", "a'b\"c"),
            (
                "a&b*c!d|e>f%g@h`i",
                -1,
                false,
                "a&b*c!d|e>f%g@h`i",
                "a&b*c!d|e>f%g@h`i",
            ),
            ("a - b ? c", -1, false, "a - b ? c", "a - b ? c"),
            ("a \t b", -1, false, "a \t b", "a \t b"),
            ("a\t\tb", -1, false, "a\t\tb", "a\t\tb"),
            ("true", -1, false, "true", "true"),
            ("1.10", -1, false, "1.10", "1.10"),
            ("~", -1, false, "~", "~"),
            ("...x", -1, false, "...x", "...x"),
            ("---x", -1, false, "---x", "---x"),
            ("a---", -1, false, "a---", "a---"),
        ]);
    }

    #[test]
    fn single_line_flow() {
        check_rows(&[
            ("a,b", -1, true, "a", "a"),
            ("a]", -1, true, "a", "a"),
            ("a}", -1, true, "a", "a"),
            ("a[b", -1, true, "a", "a"),
            ("a{b", -1, true, "a", "a"),
            ("a ,b", -1, true, "a", "a"),
            ("a b ]", -1, true, "a b", "a b"),
            ("a:b", -1, true, "a:b", "a:b"),
            ("a:b]", -1, true, "a:b", "a:b"),
            ("a: b", -1, true, "a", "a"),
            ("a:,", -1, true, "a", "a"),
            ("a:]", -1, true, "a", "a"),
            ("a:}", -1, true, "a", "a"),
            ("a:{", -1, true, "a", "a"),
            ("a:", -1, true, "a", "a"),
            ("a #c", -1, true, "a", "a"),
            ("a#c", -1, true, "a#c", "a#c"),
            ("-foo,", -1, true, "-foo", "-foo"),
            ("?foo]", -1, true, "?foo", "?foo"),
            (":foo}", -1, true, ":foo", ":foo"),
            ("a'b\"c|d", -1, true, "a'b\"c|d", "a'b\"c|d"),
            ("http://x]", -1, true, "http://x", "http://x"),
        ]);
    }

    #[test]
    fn multi_line_folding() {
        check_rows(&[
            ("a\nb", -1, false, "a\nb", "a b"),
            ("a\r\nb", -1, false, "a\r\nb", "a b"),
            ("a\rb", -1, false, "a\rb", "a b"),
            ("a\n\nb", -1, false, "a\n\nb", "a\nb"),
            ("a\r\n\r\nb", -1, false, "a\r\n\r\nb", "a\nb"),
            ("a\n\n\nb", -1, false, "a\n\n\nb", "a\n\nb"),
            ("a\n\n\n\nb", -1, false, "a\n\n\n\nb", "a\n\n\nb"),
            ("a  \n  b", -1, false, "a  \n  b", "a b"),
            ("a\n  b\n  c", -1, false, "a\n  b\n  c", "a b c"),
            ("a\n \n b", -1, false, "a\n \n b", "a\nb"),
            ("a\n\t\nb", -1, false, "a\n\t\nb", "a\nb"),
            ("a\n  \n  \n b", -1, false, "a\n  \n  \n b", "a\n\nb"),
            ("a \n b # c", -1, false, "a \n b", "a b"),
            (
                "a b\n c d\n\n e",
                -1,
                false,
                "a b\n c d\n\n e",
                "a b c d\ne",
            ),
            ("a\n- b", -1, false, "a\n- b", "a - b"),
            ("a\n? b", -1, false, "a\n? b", "a ? b"),
            ("a\n:b", -1, false, "a\n:b", "a :b"),
            ("a\n---x", -1, false, "a\n---x", "a ---x"),
            ("a\n 'b", -1, false, "a\n 'b", "a 'b"),
            ("a\n[b", -1, false, "a\n[b", "a [b"),
            ("a\n,b", -1, false, "a\n,b", "a ,b"),
            ("a\n\tb", -1, false, "a\n\tb", "a b"),
            ("a\n \tb", -1, false, "a\n \tb", "a b"),
            ("a\nb: c", -1, false, "a\nb", "a b"),
            ("a\n  b", 0, false, "a\n  b", "a b"),
            ("a\n\n  b", 0, false, "a\n\n  b", "a\nb"),
            ("a\n b", 0, false, "a\n b", "a b"),
            ("a\n   b", 2, false, "a\n   b", "a b"),
            ("a\né\nü", -1, false, "a\né\nü", "a é ü"),
        ]);
    }

    #[test]
    fn multi_line_flow() {
        check_rows(&[
            ("a\nb]", -1, true, "a\nb", "a b"),
            ("a\n b\n\n c,", -1, true, "a\n b\n\n c", "a b\nc"),
            ("a\n b # c\n d", -1, true, "a\n b", "a b"),
            ("a\n b: c", -1, true, "a\n b", "a b"),
            ("a\n  b", 1, true, "a\n  b", "a b"),
            ("a\n b", 1, true, "a", "a"),
            ("a\n:b]", -1, true, "a\n:b", "a :b"),
        ]);
    }

    #[test]
    fn scalar_ends_where_it_cannot_continue() {
        check_rows(&[
            ("a\nb", 0, false, "a", "a"),
            ("a\n\nb", 0, false, "a", "a"),
            ("a\n b", 1, false, "a", "a"),
            ("a\n  b", 2, false, "a", "a"),
            ("a\n\tb", 0, false, "a", "a"),
            ("a\n# c\nb", -1, false, "a", "a"),
            ("a\n  # c\n  b", -1, false, "a", "a"),
            ("a\n---\nb", -1, false, "a", "a"),
            ("a\n--- x", -1, false, "a", "a"),
            ("a\n...\n", -1, false, "a", "a"),
            ("a\n...", -1, false, "a", "a"),
            ("a\n---\t", -1, false, "a", "a"),
            ("a\n: b", -1, false, "a", "a"),
            ("a\n:", -1, false, "a", "a"),
            ("a\n]", -1, true, "a", "a"),
            ("a\n,b", -1, true, "a", "a"),
            ("a\n}", -1, true, "a", "a"),
            ("a\n\n\n", -1, false, "a", "a"),
            ("a\n  ", -1, false, "a", "a"),
            ("a\n \t \n", -1, false, "a", "a"),
            ("a\n\n\n\n#c", -1, false, "a", "a"),
            ("a # c\nb", -1, false, "a", "a"),
            ("a: b\nc: d", 0, false, "a", "a"),
        ]);
    }

    #[test]
    fn document_marker_needs_column_zero() {
        // Indented, it is content.
        check_rows(&[("a\n ---", -1, false, "a\n ---", "a ---")]);
        check_rows(&[("a\n ...\n", -1, false, "a\n ...", "a ...")]);
        // Behind blank lines too.
        check_rows(&[("a\n\n---", -1, false, "a", "a")]);
    }

    #[test]
    fn start_offset_and_multibyte() {
        let text = "k: héllo wörld # c\n";
        let token = scan_plain(text, 3, hint(0, false)).expect("scalar");
        assert_eq!(token.text(text), Some("héllo wörld"));
        assert_eq!(token.span.start, 3);
        let text = "x: \u{85}a\u{2028}b\u{2029}c";
        let token = scan_plain(text, 3, hint(0, false)).expect("scalar");
        assert_eq!(token.text(text), Some("\u{85}a\u{2028}b\u{2029}c"));
        let text = "日本語 テキスト\n日本";
        let token = scan_plain(text, 0, hint(-1, false)).expect("scalar");
        assert_eq!(token.text(text), Some(text));
        assert!(text.is_char_boundary(token.span.end));
    }

    #[test]
    fn first_character_rules() {
        for (text, kind) in [
            ("@a", SyntaxKind::ReservedIndicator),
            ("`a", SyntaxKind::ReservedIndicator),
            ("@", SyntaxKind::ReservedIndicator),
            ("%a", SyntaxKind::UnexpectedCharacter),
            ("&a", SyntaxKind::UnexpectedCharacter),
            ("*a", SyntaxKind::UnexpectedCharacter),
            ("!a", SyntaxKind::UnexpectedCharacter),
            ("|a", SyntaxKind::UnexpectedCharacter),
            (">a", SyntaxKind::UnexpectedCharacter),
            ("'a", SyntaxKind::UnexpectedCharacter),
            ("\"a", SyntaxKind::UnexpectedCharacter),
            ("#a", SyntaxKind::UnexpectedCharacter),
            ("[a", SyntaxKind::UnexpectedCharacter),
            ("]a", SyntaxKind::UnexpectedCharacter),
            ("{a", SyntaxKind::UnexpectedCharacter),
            ("}a", SyntaxKind::UnexpectedCharacter),
            (",a", SyntaxKind::UnexpectedCharacter),
            ("- a", SyntaxKind::UnexpectedCharacter),
            ("-", SyntaxKind::UnexpectedCharacter),
            ("-\n", SyntaxKind::UnexpectedCharacter),
            ("? a", SyntaxKind::UnexpectedCharacter),
            ("?", SyntaxKind::UnexpectedCharacter),
            (": a", SyntaxKind::UnexpectedCharacter),
            (":", SyntaxKind::UnexpectedCharacter),
            (" a", SyntaxKind::UnexpectedCharacter),
            ("\ta", SyntaxKind::UnexpectedCharacter),
            ("\na", SyntaxKind::UnexpectedCharacter),
            ("", SyntaxKind::UnexpectedCharacter),
        ] {
            assert_eq!(err(text, -1, false), (kind, 0), "{text:?}");
        }
        // In flow context `-`, `?` and `:` before a flow indicator cannot start a scalar.
        for text in ["-,", "-]", "?}", ":[", ":{"] {
            assert_eq!(
                err(text, -1, true),
                (SyntaxKind::UnexpectedCharacter, 0),
                "{text:?}"
            );
        }
        // The error points at the scalar start, not at the line start.
        let error = scan_plain("k: @a", 3, hint(0, false)).expect_err("reserved");
        assert_eq!(error, ScanError::syntax(SyntaxKind::ReservedIndicator, 3));
    }

    #[test]
    fn content_character_errors() {
        assert_eq!(err("a\u{1}b", -1, false), (SyntaxKind::ControlCharacter, 1));
        assert_eq!(err("a\0", -1, false), (SyntaxKind::ControlCharacter, 1));
        assert_eq!(err("a\u{7f}", -1, false), (SyntaxKind::ControlCharacter, 1));
        assert_eq!(
            err("a\u{feff}b", -1, false),
            (SyntaxKind::MisplacedByteOrderMark, 1)
        );
        // On a continuation line the error points at that character.
        assert_eq!(
            err("a\nb\u{1}", -1, false),
            (SyntaxKind::ControlCharacter, 3)
        );
        assert_eq!(
            err("a\n\u{feff}b", -1, false),
            (SyntaxKind::MisplacedByteOrderMark, 2)
        );
        // After a comment, nothing is read.
        assert_eq!(scan("a # \u{1}", -1, false), Ok("a"));
        // Past the end of the scalar, nothing is read either.
        assert_eq!(scan("a: \u{1}", -1, false), Ok("a"));
        assert_eq!(scan("a\n  \u{1}", 2, false), Ok("a"));
    }

    #[test]
    fn scalar_size_limit() {
        let limit = |max: usize| Hint {
            max_scalar_bytes: max,
            ..hint(-1, false)
        };
        assert!(scan_plain("abc", 0, limit(3)).is_ok());
        assert_eq!(
            scan_plain("abcd", 0, limit(3)).err(),
            Some(ScanError::limit(LimitKind::ScalarBytes, 0))
        );
        // Trailing whitespace is not part of the value.
        assert!(scan_plain("abc   \n  ", 0, limit(3)).is_ok());
        // The decoded size counts the fold, not the source indentation.
        assert!(scan_plain("a\n      b", 0, limit(3)).is_ok());
        assert!(scan_plain("a\n      b", 0, limit(2)).is_err());
        assert!(scan_plain("a\n\n\n      b", 0, limit(4)).is_ok());
        assert!(scan_plain("a\n\n\n      b", 0, limit(3)).is_err());
        // The offset is the scalar start.
        let error = scan_plain("k: abcd", 3, limit(3)).expect_err("limit");
        assert_eq!(error, ScanError::limit(LimitKind::ScalarBytes, 3));
        // Multibyte characters count in bytes.
        assert!(scan_plain("éé", 0, limit(4)).is_ok());
        assert!(scan_plain("éé", 0, limit(3)).is_err());
        // Zero allows nothing.
        assert!(scan_plain("a", 0, limit(0)).is_err());
    }

    #[test]
    fn decode_follows_the_folding_rules() {
        let h = hint(-1, false);
        for (raw, value) in [
            ("", ""),
            ("a", "a"),
            ("a \t b", "a \t b"),
            ("a\nb", "a b"),
            ("a\n\nb", "a\nb"),
            ("a\n\n\nb", "a\n\nb"),
            ("a\r\n\r\n\r\nb", "a\n\nb"),
            ("a\r\rb", "a\nb"),
            ("a \t\n \t b \t\n\t\n c", "a b\nc"),
            ("a\n   b   c\n d", "a b   c d"),
            ("é\nü", "é ü"),
            ("a\u{85}b\nc", "a\u{85}b c"),
            ("a\u{2028}\nb", "a\u{2028} b"),
        ] {
            assert_eq!(decode_plain(raw, h).as_deref(), Ok(value), "{raw:?}");
        }
    }

    #[test]
    fn decode_size_limit() {
        let limit = |max: usize| Hint {
            max_scalar_bytes: max,
            ..hint(-1, false)
        };
        assert_eq!(decode_plain("abc", limit(3)).as_deref(), Ok("abc"));
        assert_eq!(
            decode_plain("abcd", limit(3)),
            Err(ScanError::limit(LimitKind::ScalarBytes, 0))
        );
        assert_eq!(decode_plain("a\nb", limit(3)).as_deref(), Ok("a b"));
        assert!(decode_plain("a\nb", limit(2)).is_err());
        assert!(decode_plain("a\n\n\nb", limit(3)).is_err());
        assert_eq!(decode_plain("a\n\n\nb", limit(4)).as_deref(), Ok("a\n\nb"));
    }

    #[test]
    fn decode_matches_the_scanner_size() {
        // The scanner and the decoder agree on the decoded size.
        for text in [
            "a",
            "a b",
            "a\nb",
            "a\n\nb",
            "a\n\n\n  b  c  \n d",
            "é \n ü\n\n\n x",
        ] {
            let token = scan_plain(text, 0, hint(-1, false)).expect("scalar");
            let raw = token.text(text).expect("span");
            let value = decode_plain(raw, hint(-1, false)).expect("value");
            let size = value.len();
            let exact = Hint {
                max_scalar_bytes: size,
                ..hint(-1, false)
            };
            assert!(scan_plain(text, 0, exact).is_ok(), "{text:?}");
            if size > 0 {
                let short = Hint {
                    max_scalar_bytes: size - 1,
                    ..hint(-1, false)
                };
                assert!(scan_plain(text, 0, short).is_err(), "{text:?}");
            }
        }
    }

    #[test]
    fn token_never_ends_in_whitespace_or_a_break() {
        for text in [
            "a ", "a\t", "a\n", "a\r\n", "a \n \n", "a\n b \n", "a \t\n\t", "a #c\n", "a: \n",
        ] {
            let raw = scan(text, -1, false).expect("scalar");
            assert!(!raw.ends_with([' ', '\t', '\n', '\r']), "{text:?}");
        }
    }

    #[test]
    fn long_inputs_are_scanned_in_linear_time() {
        // Many continuation lines.
        let text = "a\n".repeat(50_000) + "b";
        let raw = scan(&text, -1, false).expect("scalar").len();
        assert_eq!(raw, text.len());
        // Many empty lines after the scalar that does not continue.
        let text = format!("a{}b", "\n".repeat(50_000));
        assert_eq!(scan(&text, 0, false), Ok("a"));
        // One very long line.
        let text = "x".repeat(200_000);
        assert_eq!(scan(&text, -1, false).map(str::len), Ok(200_000));
        // Many `:` that are not followed by a blank.
        let text = ":a".repeat(50_000);
        assert_eq!(scan(&text, -1, false).map(str::len), Ok(100_000));
        // Long whitespace runs.
        let text = format!("a{}b", " ".repeat(100_000));
        assert_eq!(scan(&text, -1, false).map(str::len), Ok(100_002));
    }

    #[test]
    fn deterministic_inputs_never_panic_and_stay_in_bounds() {
        const FRAGMENTS: [&str; 20] = [
            "a", "b c", " ", "\t", "\n", "\r\n", "\r", ":", ": ", "#", " #", "-", "? ", ",", "]",
            "[", "---", "...", "\u{1}", "é",
        ];
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let len = usize::try_from(next() % 14).unwrap_or(0);
            let text: String = (0..len)
                .map(|_| {
                    let i = usize::try_from(next() % 20).unwrap_or(0);
                    FRAGMENTS.get(i).copied().unwrap_or("")
                })
                .collect();
            for (indent, in_flow) in [(-1, false), (0, false), (1, true), (-1, true)] {
                let h = hint(indent, in_flow);
                if let Ok(token) = scan_plain(&text, 0, h) {
                    assert!(token.span.end > 0 && token.span.end <= text.len());
                    let raw = token.text(&text).expect("on boundaries");
                    assert!(decode_plain(raw, h).is_ok());
                }
            }
        }
    }

    #[test]
    fn errors_are_value_free() {
        let secret = "SeCrEtVaLuE";
        for text in [
            format!("@{secret}"),
            format!("{secret}\u{1}"),
            format!("{secret}\n{secret}\u{feff}"),
        ] {
            let error = scan_plain(&text, 0, hint(-1, false)).expect_err("error");
            assert!(!format!("{error:?}").contains(secret));
        }
        let tight = Hint {
            max_scalar_bytes: 2,
            ..hint(-1, false)
        };
        let error = scan_plain(secret, 0, tight).expect_err("limit");
        assert!(!format!("{error:?}").contains(secret));
    }
}
