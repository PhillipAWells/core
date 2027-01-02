//! Trivia and character classes shared by the scanner modules.
//!
//! Trivia are the tokens without syntax: runs of spaces and tabs, line breaks
//! and comments. The helpers here are pure over `&str` and byte offsets.

use super::token::ScanError;
use crate::yaml::error::SyntaxKind;

/// Returns `true` for LF and CR, the YAML 1.2 line break characters.
pub(crate) const fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\r')
}

/// Returns `true` for a space or a tab.
pub(crate) const fn is_white(c: char) -> bool {
    matches!(c, ' ' | '\t')
}

/// Returns `true` for a space, a tab or a line break.
pub(crate) const fn is_blank(c: char) -> bool {
    is_white(c) || is_break(c)
}

/// Returns `true` for the flow indicators `,`, `[`, `]`, `{` and `}`.
pub(crate) const fn is_flow_indicator(c: char) -> bool {
    matches!(c, ',' | '[' | ']' | '{' | '}')
}

/// Returns `true` for a character YAML allows in a stream (`c-printable`):
/// tab, LF, CR, U+0020 to U+007E, NEL, and everything from U+00A0 except the
/// surrogates (which `char` excludes), U+FFFE and U+FFFF.
pub(crate) const fn is_printable(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\r' | '\u{20}'..='\u{7e}' | '\u{85}' | '\u{a0}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}'
    )
}

/// Returns the length in bytes of the line break at `start` (2 for CRLF, 1 for
/// LF or CR) or 0 when `start` is not at a line break.
pub(crate) fn break_len(text: &str, start: usize) -> usize {
    match text.as_bytes().get(start) {
        Some(b'\r') => {
            if text.as_bytes().get(start.saturating_add(1)) == Some(&b'\n') {
                2
            } else {
                1
            }
        }
        Some(b'\n') => 1,
        _ => 0,
    }
}

/// Returns the end of the run of spaces and tabs that starts at `start`.
pub(crate) fn scan_whitespace(text: &str, start: usize) -> usize {
    let mut end = start;
    while matches!(text.as_bytes().get(end), Some(b' ' | b'\t')) {
        end = end.saturating_add(1);
    }
    end
}

/// Returns the end of the comment that starts at `start` (at the `#`): the
/// offset of the line break or of the end of the text. A character that is not
/// printable is a `ControlCharacter` failure.
pub(crate) fn scan_comment(text: &str, start: usize) -> Result<usize, ScanError> {
    let rest = text.get(start..).unwrap_or("");
    for (offset, c) in rest.char_indices() {
        if is_break(c) {
            return Ok(start.saturating_add(offset));
        }
        if !is_printable(c) {
            return Err(ScanError::syntax(
                SyntaxKind::ControlCharacter,
                start.saturating_add(offset),
            ));
        }
    }
    Ok(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printable_classes() {
        for c in [
            '\t',
            '\n',
            '\r',
            ' ',
            '~',
            '\u{85}',
            '\u{a0}',
            'é',
            '\u{feff}',
            '\u{10000}',
        ] {
            assert!(is_printable(c), "{:x}", u32::from(c));
        }
        for c in [
            '\0', '\u{1}', '\u{8}', '\u{b}', '\u{c}', '\u{1f}', '\u{7f}', '\u{80}', '\u{9f}',
            '\u{fffe}', '\u{ffff}',
        ] {
            assert!(!is_printable(c), "{:x}", u32::from(c));
        }
    }

    #[test]
    fn breaks_and_whitespace() {
        assert_eq!(break_len("\r\nx", 0), 2);
        assert_eq!(break_len("\rx", 0), 1);
        assert_eq!(break_len("\nx", 0), 1);
        assert_eq!(break_len("x", 0), 0);
        assert_eq!(break_len("x", 5), 0);
        assert_eq!(scan_whitespace(" \t x", 0), 3);
        assert_eq!(scan_whitespace(" \t ", 0), 3);
        assert_eq!(scan_whitespace("x", 0), 0);
        assert!(!is_break('\u{2028}') && !is_break('\u{85}'));
    }

    #[test]
    fn comment_end() {
        assert_eq!(scan_comment("# a\nb", 0), Ok(3));
        assert_eq!(scan_comment("# a\r\nb", 0), Ok(3));
        assert_eq!(scan_comment("x # é", 2), Ok(6));
        let err = scan_comment("# a\u{1}b", 0).err();
        assert_eq!(
            err,
            Some(ScanError::syntax(SyntaxKind::ControlCharacter, 3))
        );
    }
}
