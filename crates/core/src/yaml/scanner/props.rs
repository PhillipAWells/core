//! Node properties, aliases and directives: scanning.
//!
//! Contract with the scanner: each function is called at the first character
//! of its construct (`&`, `*`, `!`, `%` at column 0) and returns one token of
//! the matching kind, non-empty and ending inside `text`. The directive token
//! excludes trailing whitespace and a trailing comment, which the scanner scans
//! as trivia. All are pure over their arguments and iterative; errors carry a
//! fixed reason and a byte offset, never input text.

use super::reader::BOM;
use super::token::{Hint, ScanError, Token, TokenKind};
use crate::yaml::error::{LimitKind, SyntaxKind};

/// Space, tab or a line break byte.
const fn is_blank_byte(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// A flow indicator character: `,`, `[`, `]`, `{` or `}`.
const fn is_flow_indicator(c: char) -> bool {
    matches!(c, ',' | '[' | ']' | '{' | '}')
}

/// A word character of a tag handle: ASCII letter, digit or `-`.
const fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-'
}

/// An ASCII URI character other than the `%` escape (YAML 1.2.2 `ns-uri-char`).
const fn is_uri_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'-' | b'#'
                | b';'
                | b'/'
                | b'?'
                | b':'
                | b'@'
                | b'&'
                | b'='
                | b'+'
                | b'$'
                | b','
                | b'_'
                | b'.'
                | b'!'
                | b'~'
                | b'*'
                | b'\''
                | b'('
                | b')'
                | b'['
                | b']'
        )
}

/// A tag character: a URI character except `!` and the flow indicators.
const fn is_tag_byte(b: u8) -> bool {
    is_uri_byte(b) && !matches!(b, b'!' | b',' | b'[' | b']')
}

/// Whether `c` is in the YAML printable set (tab, breaks and `U+0020..`).
const fn is_printable(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\r' | '\u{20}'..='\u{7e}' | '\u{85}' | '\u{a0}'..='\u{d7ff}'
            | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'
    )
}

/// Checks that a token of `len` bytes fits the configured bound.
fn check_len(len: usize, hint: Hint, offset: usize) -> Result<(), ScanError> {
    if len > hint.max_scalar_bytes {
        Err(ScanError::limit(LimitKind::ScalarBytes, offset))
    } else {
        Ok(())
    }
}

fn rest_from(text: &str, start: usize) -> Result<&str, ScanError> {
    text.get(start..)
        .ok_or_else(|| ScanError::syntax(SyntaxKind::Internal, start))
}

/// Scans `&name` or `*name`: the name is every character up to whitespace, a
/// line break or a flow indicator, and is not empty.
fn scan_named(text: &str, start: usize, hint: Hint, kind: TokenKind) -> Result<Token, ScanError> {
    let rest = rest_from(text, start)?;
    let name_from = start.saturating_add(1);
    let mut end = name_from;
    for (i, c) in rest.char_indices().skip(1) {
        let at = start.saturating_add(i);
        if matches!(c, ' ' | '\t' | '\n' | '\r') || is_flow_indicator(c) {
            break;
        }
        if c == BOM {
            return Err(ScanError::syntax(SyntaxKind::MisplacedByteOrderMark, at));
        }
        if !is_printable(c) {
            return Err(ScanError::syntax(SyntaxKind::ControlCharacter, at));
        }
        end = at.saturating_add(c.len_utf8());
    }
    if end == name_from {
        return Err(ScanError::syntax(SyntaxKind::InvalidAnchorName, start));
    }
    check_len(end.saturating_sub(start), hint, start)?;
    Ok(Token::new(kind, start, end))
}

/// Scans the anchor (`&name`) that starts at byte `start` of `text`.
///
/// The name is any run of non-space characters without flow indicators (so
/// `&a:` and `&a.b` have the names `a:` and `a.b`). An empty name is
/// `InvalidAnchorName`; a token longer than `hint.max_scalar_bytes` is
/// `Limit(ScalarBytes)`.
pub(crate) fn scan_anchor(text: &str, start: usize, hint: Hint) -> Result<Token, ScanError> {
    scan_named(text, start, hint, TokenKind::Anchor)
}

/// Scans the alias (`*name`) that starts at byte `start` of `text`.
///
/// Names follow the same rules as anchors.
pub(crate) fn scan_alias(text: &str, start: usize, hint: Hint) -> Result<Token, ScanError> {
    scan_named(text, start, hint, TokenKind::Alias)
}

/// Advances over bytes accepted by `accept` and `%XX` escapes from byte
/// `from`, returning the end. A `%` without two hex digits is `kind` at it.
fn uri_run(
    bytes: &[u8],
    from: usize,
    accept: fn(u8) -> bool,
    kind: SyntaxKind,
) -> Result<usize, ScanError> {
    let mut i = from;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hex = |d: usize| {
                bytes
                    .get(i.saturating_add(d))
                    .is_some_and(u8::is_ascii_hexdigit)
            };
            if !(hex(1) && hex(2)) {
                return Err(ScanError::syntax(kind, i));
            }
            i = i.saturating_add(3);
        } else if accept(b) {
            i = i.saturating_add(1);
        } else {
            break;
        }
    }
    Ok(i)
}

/// Scans the tag that starts at byte `start` of `text`.
///
/// Forms: verbatim `!<uri>`, the non-specific `!`, `!suffix`, `!!suffix` and
/// `!handle!suffix`. Percent escapes must have two hex digits. The tag must
/// end at whitespace, a line break, the end of the text or, in flow context, a
/// flow indicator; anything else is `InvalidTag`.
pub(crate) fn scan_tag(text: &str, start: usize, hint: Hint) -> Result<Token, ScanError> {
    rest_from(text, start)?;
    let bytes = text.as_bytes();
    let after_bang = start.saturating_add(1);
    let end = if bytes.get(after_bang) == Some(&b'<') {
        let body = after_bang.saturating_add(1);
        let end = uri_run(bytes, body, is_uri_byte, SyntaxKind::InvalidTag)?;
        if end == body || bytes.get(end) != Some(&b'>') {
            return Err(ScanError::syntax(SyntaxKind::InvalidTag, end));
        }
        end.saturating_add(1)
    } else {
        let mut word_end = after_bang;
        while bytes.get(word_end).copied().is_some_and(is_word_byte) {
            word_end = word_end.saturating_add(1);
        }
        if bytes.get(word_end) == Some(&b'!') {
            let suffix = word_end.saturating_add(1);
            let end = uri_run(bytes, suffix, is_tag_byte, SyntaxKind::InvalidTag)?;
            if end == suffix {
                return Err(ScanError::syntax(SyntaxKind::InvalidTag, suffix));
            }
            end
        } else {
            uri_run(bytes, after_bang, is_tag_byte, SyntaxKind::InvalidTag)?
        }
    };
    let follow_ok = match bytes.get(end) {
        None => true,
        Some(&b) => is_blank_byte(b) || (hint.in_flow && is_flow_indicator(char::from(b))),
    };
    if !follow_ok {
        return Err(ScanError::syntax(SyntaxKind::InvalidTag, end));
    }
    check_len(end.saturating_sub(start), hint, start)?;
    Ok(Token::new(TokenKind::Tag, start, end))
}

/// Splits `s` (which starts at byte `base`) into `(offset, word)` pairs
/// separated by spaces and tabs.
fn words(s: &str, base: usize) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut from: Option<usize> = None;
    for (i, c) in s.char_indices() {
        if matches!(c, ' ' | '\t') {
            if let Some(f) = from.take()
                && let Some(w) = s.get(f..i)
            {
                out.push((base.saturating_add(f), w));
            }
        } else if from.is_none() {
            from = Some(i);
        }
    }
    if let Some(f) = from
        && let Some(w) = s.get(f..)
    {
        out.push((base.saturating_add(f), w));
    }
    out
}

fn invalid_directive(offset: usize) -> ScanError {
    ScanError::syntax(SyntaxKind::InvalidDirective, offset)
}

/// `%YAML` parameter: `digits.digits`.
fn check_version(param: &str, offset: usize) -> Result<(), ScanError> {
    let ok = param.split_once('.').is_some_and(|(major, minor)| {
        !major.is_empty()
            && !minor.is_empty()
            && major.bytes().all(|b| b.is_ascii_digit())
            && minor.bytes().all(|b| b.is_ascii_digit())
    });
    if ok {
        Ok(())
    } else {
        Err(invalid_directive(offset))
    }
}

/// `%TAG` handle: `!`, `!!` or `!word+!`.
fn check_handle(handle: &str, offset: usize) -> Result<(), ScanError> {
    let ok = match handle.strip_prefix('!') {
        Some("" | "!") => true,
        Some(rest) => rest
            .strip_suffix('!')
            .is_some_and(|w| !w.is_empty() && w.bytes().all(is_word_byte)),
        None => false,
    };
    if ok {
        Ok(())
    } else {
        Err(invalid_directive(offset))
    }
}

/// `%TAG` prefix: a local prefix (`!` then URI characters) or a global one (a
/// tag character then URI characters), percent escapes validated.
fn check_prefix(prefix: &str, offset: usize) -> Result<(), ScanError> {
    let bytes = prefix.as_bytes();
    let Some(&first) = bytes.first() else {
        return Err(invalid_directive(offset));
    };
    let from = if first == b'!' {
        1
    } else if is_tag_byte(first) || first == b'%' {
        0
    } else {
        return Err(invalid_directive(offset));
    };
    let end = uri_run(bytes, from, is_uri_byte, SyntaxKind::InvalidDirective)
        .map_err(|e| invalid_directive(offset.saturating_add(e.offset)))?;
    if end == bytes.len() {
        Ok(())
    } else {
        Err(invalid_directive(offset.saturating_add(end)))
    }
}

/// Scans the directive line that starts at byte `start` of `text`.
///
/// The token covers `%` to the last parameter: trailing spaces and tabs and a
/// comment (`#` after whitespace) are left to the scanner as trivia. `%YAML`
/// takes one `major.minor` version (the major-version policy and duplicates are
/// the parser's), `%TAG` takes a handle and a prefix, any other name is a
/// reserved directive whose parameters are not interpreted. A missing name or a
/// malformed parameter list is `InvalidDirective`.
pub(crate) fn scan_directive(text: &str, start: usize, hint: Hint) -> Result<Token, ScanError> {
    let rest = rest_from(text, start)?;
    let internal = || ScanError::syntax(SyntaxKind::Internal, start);
    let line_len = rest.find(['\n', '\r']).unwrap_or(rest.len());
    let line = rest.get(..line_len).ok_or_else(internal)?;
    let lb = line.as_bytes();
    let content_len = lb
        .iter()
        .enumerate()
        .find(|&(i, &b)| {
            b == b'#'
                && i.checked_sub(1)
                    .and_then(|p| lb.get(p))
                    .is_some_and(|&p| matches!(p, b' ' | b'\t'))
        })
        .map_or(line_len, |(i, _)| i);
    let content = line
        .get(..content_len)
        .ok_or_else(internal)?
        .trim_end_matches([' ', '\t']);
    check_len(content.len(), hint, start)?;
    for (i, c) in content.char_indices() {
        let at = start.saturating_add(i);
        if c == BOM {
            return Err(ScanError::syntax(SyntaxKind::MisplacedByteOrderMark, at));
        }
        if !is_printable(c) {
            return Err(ScanError::syntax(SyntaxKind::ControlCharacter, at));
        }
    }
    let body = content.get(1..).ok_or_else(internal)?;
    if body.is_empty() || body.starts_with([' ', '\t']) {
        return Err(invalid_directive(start));
    }
    let parts = words(body, start.saturating_add(1));
    let Some((&(_, name), params)) = parts.split_first() else {
        return Err(invalid_directive(start));
    };
    match name {
        "YAML" => match params {
            [(at, version)] => check_version(version, *at)?,
            [_, (at, _), ..] => return Err(invalid_directive(*at)),
            _ => return Err(invalid_directive(start)),
        },
        "TAG" => match params {
            [(h_at, handle), (p_at, prefix)] => {
                check_handle(handle, *h_at)?;
                check_prefix(prefix, *p_at)?;
            }
            [_, _, (at, _), ..] => return Err(invalid_directive(*at)),
            _ => return Err(invalid_directive(start)),
        },
        _ => {}
    }
    Ok(Token::new(
        TokenKind::Directive,
        start,
        start.saturating_add(content.len()),
    ))
}

#[cfg(test)]
mod tests {
    use super::super::token::Reason;
    use super::*;

    type ScanFn = fn(&str, usize, Hint) -> Result<Token, ScanError>;

    fn hint(in_flow: bool, max: usize) -> Hint {
        Hint {
            indent: -1,
            in_flow,
            json_like: false,
            max_scalar_bytes: max,
        }
    }

    fn h() -> Hint {
        hint(false, 1024)
    }

    /// Scans `input` at 0 and returns the token text or the error.
    fn run(f: ScanFn, input: &str, hint: Hint) -> Result<String, (Reason, usize)> {
        match f(input, 0, hint) {
            Ok(t) => {
                assert_eq!(t.span.start, 0);
                assert!(t.span.end > 0);
                Ok(t.text(input).unwrap_or("<bad>").to_string())
            }
            Err(e) => Err((e.reason, e.offset)),
        }
    }

    fn ok(f: ScanFn, input: &str, want: &str) {
        assert_eq!(run(f, input, h()).as_deref(), Ok(want), "case {input:?}");
    }

    fn bad(f: ScanFn, input: &str, kind: SyntaxKind, at: usize) {
        assert_eq!(
            run(f, input, h()),
            Err((Reason::Syntax(kind), at)),
            "case {input:?}"
        );
    }

    #[test]
    fn anchors_and_aliases() {
        let cases = [
            ("&a", "&a"),
            ("&a b", "&a"),
            ("&a\tb", "&a"),
            ("&a\nb", "&a"),
            ("&a\r\nb", "&a"),
            ("&anchor-1_x", "&anchor-1_x"),
            ("&a:", "&a:"),
            ("&a.b: c", "&a.b:"),
            ("&é€", "&é€"),
            ("&a,b", "&a"),
            ("&a]", "&a"),
            ("&a}", "&a"),
            ("&a[", "&a"),
            ("&a{", "&a"),
            ("&a#b c", "&a#b"),
            ("&&a", "&&a"),
            ("&!a", "&!a"),
            ("&*a", "&*a"),
        ];
        for (input, want) in cases {
            ok(scan_anchor, input, want);
            let alias_input = input.replacen('&', "*", 1);
            let alias_want = want.replacen('&', "*", 1);
            ok(scan_alias, &alias_input, &alias_want);
        }
    }

    #[test]
    fn anchor_token_kinds() {
        let t = scan_anchor("&a b", 0, h());
        assert_eq!(t.map(|t| t.kind), Ok(TokenKind::Anchor));
        let t = scan_alias("*a b", 0, h());
        assert_eq!(t.map(|t| t.kind), Ok(TokenKind::Alias));
    }

    #[test]
    fn anchor_at_nonzero_start() {
        let t = scan_anchor("x: &a b", 3, h()).map(|t| (t.span.start, t.span.end));
        assert_eq!(t, Ok((3, 5)));
    }

    #[test]
    fn empty_names_are_errors() {
        for input in ["&", "& a", "&\n", "&,", "&]", "&{", "&\t", "&\r"] {
            bad(scan_anchor, input, SyntaxKind::InvalidAnchorName, 0);
            let alias = input.replacen('&', "*", 1);
            bad(scan_alias, &alias, SyntaxKind::InvalidAnchorName, 0);
        }
    }

    #[test]
    fn name_character_errors() {
        bad(scan_anchor, "&a\u{1}b", SyntaxKind::ControlCharacter, 2);
        bad(scan_alias, "*a\u{7f}", SyntaxKind::ControlCharacter, 2);
        bad(
            scan_anchor,
            "&a\u{feff}",
            SyntaxKind::MisplacedByteOrderMark,
            2,
        );
    }

    #[test]
    fn name_length_is_bounded() {
        let long = format!("&{}", "a".repeat(10));
        assert!(run(scan_anchor, &long, hint(false, 11)).is_ok());
        assert_eq!(
            run(scan_anchor, &long, hint(false, 10)),
            Err((Reason::Limit(LimitKind::ScalarBytes), 0))
        );
        let alias = format!("*{}", "a".repeat(10));
        assert_eq!(
            run(scan_alias, &alias, hint(false, 5)),
            Err((Reason::Limit(LimitKind::ScalarBytes), 0))
        );
    }

    #[test]
    fn valid_tags() {
        let cases = [
            ("!", "!"),
            ("! a", "!"),
            ("!\n", "!"),
            ("!foo", "!foo"),
            ("!foo bar", "!foo"),
            ("!reference [a, b]", "!reference"),
            ("!!str", "!!str"),
            ("!!str x", "!!str"),
            ("!!map\n", "!!map"),
            ("!e!tag%21", "!e!tag%21"),
            ("!e!tag%21 x", "!e!tag%21"),
            ("!a-b!c", "!a-b!c"),
            ("!a1!c:d/e", "!a1!c:d/e"),
            ("!<tag:yaml.org,2002:str>", "!<tag:yaml.org,2002:str>"),
            ("!<!bar>", "!<!bar>"),
            ("!<x%20y> z", "!<x%20y>"),
            ("!<a[b]>", "!<a[b]>"),
            ("!local-tag", "!local-tag"),
            ("!a.b", "!a.b"),
            ("!a#b", "!a#b"),
            ("!a;/?:@&=+$_.~*'()-", "!a;/?:@&=+$_.~*'()-"),
            ("!%41", "!%41"),
            ("!%4a", "!%4a"),
        ];
        for (input, want) in cases {
            ok(scan_tag, input, want);
        }
    }

    #[test]
    fn tag_kind_is_tag() {
        assert_eq!(scan_tag("!x", 0, h()).map(|t| t.kind), Ok(TokenKind::Tag));
    }

    #[test]
    fn tag_errors() {
        bad(scan_tag, "!!", SyntaxKind::InvalidTag, 2);
        bad(scan_tag, "!e!", SyntaxKind::InvalidTag, 3);
        bad(scan_tag, "!e! x", SyntaxKind::InvalidTag, 3);
        bad(scan_tag, "!<>", SyntaxKind::InvalidTag, 2);
        bad(scan_tag, "!<abc", SyntaxKind::InvalidTag, 5);
        bad(scan_tag, "!<a b>", SyntaxKind::InvalidTag, 3);
        bad(scan_tag, "!<a{>", SyntaxKind::InvalidTag, 3);
        bad(scan_tag, "!%", SyntaxKind::InvalidTag, 1);
        bad(scan_tag, "!%4", SyntaxKind::InvalidTag, 1);
        bad(scan_tag, "!%zz", SyntaxKind::InvalidTag, 1);
        bad(scan_tag, "!a%g0", SyntaxKind::InvalidTag, 2);
        bad(scan_tag, "!<a%1>", SyntaxKind::InvalidTag, 3);
        bad(scan_tag, "!a\"b", SyntaxKind::InvalidTag, 2);
        bad(scan_tag, "!a^", SyntaxKind::InvalidTag, 2);
        bad(scan_tag, "!aé", SyntaxKind::InvalidTag, 2);
        bad(scan_tag, "!a.b!c", SyntaxKind::InvalidTag, 4);
        bad(scan_tag, "!<a>b", SyntaxKind::InvalidTag, 4);
        bad(scan_tag, "!a,b", SyntaxKind::InvalidTag, 2);
        bad(scan_tag, "!a{", SyntaxKind::InvalidTag, 2);
    }

    #[test]
    fn flow_indicators_end_a_tag_in_flow() {
        let f = hint(true, 1024);
        for (input, want) in [
            ("!a]", "!a"),
            ("!a,", "!a"),
            ("!a}", "!a"),
            ("!,", "!"),
            ("![", "!"),
        ] {
            assert_eq!(
                run(scan_tag, input, f).as_deref(),
                Ok(want),
                "case {input:?}"
            );
        }
        assert_eq!(
            run(scan_tag, "!a\"", f),
            Err((Reason::Syntax(SyntaxKind::InvalidTag), 2))
        );
    }

    #[test]
    fn tag_length_is_bounded() {
        let long = format!("!{}", "t".repeat(9));
        assert!(run(scan_tag, &long, hint(false, 10)).is_ok());
        assert_eq!(
            run(scan_tag, &long, hint(false, 9)),
            Err((Reason::Limit(LimitKind::ScalarBytes), 0))
        );
    }

    #[test]
    fn gitlab_reference_forms() {
        ok(scan_tag, "!reference [.setup, script]", "!reference");
        let in_flow = hint(true, 1024);
        assert_eq!(
            run(scan_tag, "!reference]", in_flow).as_deref(),
            Ok("!reference")
        );
        ok(scan_tag, "!reference\n  - a", "!reference");
        ok(scan_anchor, "&defaults\n  a: 1", "&defaults");
        ok(scan_alias, "*defaults", "*defaults");
    }

    #[test]
    fn yaml_directive() {
        for (input, want) in [
            ("%YAML 1.2", "%YAML 1.2"),
            ("%YAML 1.1\n", "%YAML 1.1"),
            ("%YAML 1.2\r\n", "%YAML 1.2"),
            ("%YAML\t1.2", "%YAML\t1.2"),
            ("%YAML   1.2   ", "%YAML   1.2"),
            ("%YAML 1.2 # comment", "%YAML 1.2"),
            ("%YAML 1.2\t#c\n--- a", "%YAML 1.2"),
            ("%YAML 12.34", "%YAML 12.34"),
            ("%YAML 2.0", "%YAML 2.0"),
        ] {
            ok(scan_directive, input, want);
        }
    }

    #[test]
    fn yaml_directive_errors() {
        bad(scan_directive, "%YAML", SyntaxKind::InvalidDirective, 0);
        bad(scan_directive, "%YAML ", SyntaxKind::InvalidDirective, 0);
        bad(scan_directive, "%YAML 1", SyntaxKind::InvalidDirective, 6);
        bad(scan_directive, "%YAML 1.", SyntaxKind::InvalidDirective, 6);
        bad(scan_directive, "%YAML .2", SyntaxKind::InvalidDirective, 6);
        bad(
            scan_directive,
            "%YAML 1.2.3",
            SyntaxKind::InvalidDirective,
            6,
        );
        bad(scan_directive, "%YAML a.b", SyntaxKind::InvalidDirective, 6);
        bad(
            scan_directive,
            "%YAML 1.2 3",
            SyntaxKind::InvalidDirective,
            10,
        );
        bad(
            scan_directive,
            "%YAML 1.2#c",
            SyntaxKind::InvalidDirective,
            6,
        );
    }

    #[test]
    fn tag_directive() {
        for (input, want) in [
            (
                "%TAG ! tag:example.com,2000:",
                "%TAG ! tag:example.com,2000:",
            ),
            ("%TAG !! tag:yaml.org,2002:", "%TAG !! tag:yaml.org,2002:"),
            ("%TAG !e! tag:e.com:\n", "%TAG !e! tag:e.com:"),
            ("%TAG !e! !local", "%TAG !e! !local"),
            ("%TAG ! !", "%TAG ! !"),
            ("%TAG !a-1! x%20y", "%TAG !a-1! x%20y"),
            ("%TAG !e! tag:x # c", "%TAG !e! tag:x"),
            ("%TAG\t!e!\ttag:x  ", "%TAG\t!e!\ttag:x"),
            ("%TAG !e! tag:a!b[c]", "%TAG !e! tag:a!b[c]"),
        ] {
            ok(scan_directive, input, want);
        }
    }

    #[test]
    fn tag_directive_errors() {
        bad(scan_directive, "%TAG", SyntaxKind::InvalidDirective, 0);
        bad(scan_directive, "%TAG !", SyntaxKind::InvalidDirective, 0);
        bad(
            scan_directive,
            "%TAG ! a b",
            SyntaxKind::InvalidDirective,
            9,
        );
        bad(
            scan_directive,
            "%TAG e tag:x",
            SyntaxKind::InvalidDirective,
            5,
        );
        bad(
            scan_directive,
            "%TAG !e tag:x",
            SyntaxKind::InvalidDirective,
            5,
        );
        bad(
            scan_directive,
            "%TAG !! ! tag",
            SyntaxKind::InvalidDirective,
            10,
        );
        bad(
            scan_directive,
            "%TAG !e!f! x",
            SyntaxKind::InvalidDirective,
            5,
        );
        bad(
            scan_directive,
            "%TAG !!! x",
            SyntaxKind::InvalidDirective,
            5,
        );
        bad(scan_directive, "%TAG ! ,x", SyntaxKind::InvalidDirective, 7);
        bad(
            scan_directive,
            "%TAG ! x%2",
            SyntaxKind::InvalidDirective,
            8,
        );
        bad(
            scan_directive,
            "%TAG ! x{y",
            SyntaxKind::InvalidDirective,
            8,
        );
        bad(
            scan_directive,
            "%TAG ! !a%zz",
            SyntaxKind::InvalidDirective,
            9,
        );
    }

    #[test]
    fn reserved_directives() {
        for (input, want) in [
            ("%FOO", "%FOO"),
            ("%FOO bar baz", "%FOO bar baz"),
            ("%FOO bar # c\n", "%FOO bar"),
            ("%yaml 1.2 extra", "%yaml 1.2 extra"),
            ("%TAGS a b c", "%TAGS a b c"),
            ("%FOO\tx\ty", "%FOO\tx\ty"),
            ("%FOO a#b", "%FOO a#b"),
        ] {
            ok(scan_directive, input, want);
        }
    }

    #[test]
    fn directive_name_is_required() {
        for input in ["%", "% ", "%\t", "%\n", "% # c", "%\r\n"] {
            bad(scan_directive, input, SyntaxKind::InvalidDirective, 0);
        }
    }

    #[test]
    fn directive_character_errors() {
        bad(
            scan_directive,
            "%FOO a\u{1}",
            SyntaxKind::ControlCharacter,
            6,
        );
        bad(
            scan_directive,
            "%FOO \u{feff}",
            SyntaxKind::MisplacedByteOrderMark,
            5,
        );
    }

    #[test]
    fn directive_length_is_bounded() {
        let line = "%FOO abcdef";
        assert!(run(scan_directive, line, hint(false, 11)).is_ok());
        assert_eq!(
            run(scan_directive, line, hint(false, 10)),
            Err((Reason::Limit(LimitKind::ScalarBytes), 0))
        );
        // A long comment is not counted.
        let with_comment = format!("%FOO a #{}", "c".repeat(100));
        assert!(run(scan_directive, &with_comment, hint(false, 10)).is_ok());
    }

    #[test]
    fn directive_stops_at_line_break_only() {
        let t = scan_directive("%FOO a\nb c", 0, h()).map(|t| t.span.end);
        assert_eq!(t, Ok(6));
        let t = scan_directive("x\n%FOO a\n", 2, h()).map(|t| (t.span.start, t.span.end));
        assert_eq!(t, Ok((2, 8)));
    }

    #[test]
    fn out_of_range_start_is_internal() {
        let fns: [ScanFn; 4] = [scan_anchor, scan_alias, scan_tag, scan_directive];
        for f in fns {
            let e = f("a", 5, h()).err();
            assert_eq!(
                e.map(|e| e.reason),
                Some(Reason::Syntax(SyntaxKind::Internal))
            );
        }
    }

    #[test]
    fn errors_hold_no_input_text() {
        use crate::yaml::limits::Limits;
        use crate::yaml::scanner::Scanner;

        let secret = "SeCrEtVaLuE";
        let tight = Limits::new().with_max_scalar_bytes(4);
        let cases = [
            (format!("!<{secret}"), Limits::new()),
            (format!("!{secret}%zz"), Limits::new()),
            (format!("!!{secret}\u{1}"), Limits::new()),
            (format!("&,{secret}"), Limits::new()),
            (format!("&{secret}\u{1}"), Limits::new()),
            (format!("&{secret}\u{feff}"), Limits::new()),
            (format!("*{secret}\u{1}"), Limits::new()),
            (format!("%TAG {secret} tag:x"), Limits::new()),
            (format!("%TAG !e! {secret}%zz"), Limits::new()),
            (format!("%FOO {secret}\u{1}"), Limits::new()),
            (format!("%FOO {secret}\u{feff}"), Limits::new()),
            (format!("%{secret}\u{1}"), Limits::new()),
            (format!("&{secret}"), tight),
            (format!("*{secret}"), tight),
            (format!("!{secret}"), tight),
            (format!("%FOO {secret}"), tight),
        ];
        for (text, limits) in &cases {
            let mut scanner = match Scanner::new(text, limits) {
                Ok(scanner) => scanner,
                Err(e) => panic!("scanner construction failed: {e}"),
            };
            let mut error = None;
            loop {
                match scanner.next_token() {
                    Ok(Some(_)) => {}
                    Ok(None) => break,
                    Err(e) => {
                        error = Some(e);
                        break;
                    }
                }
            }
            let Some(error) = error else {
                panic!("expected an error for case {text:?}");
            };
            assert!(!format!("{error}").contains(secret));
            assert!(!format!("{error:?}").contains(secret));
        }
    }
}
