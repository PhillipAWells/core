//! PEM-formatted private-key block detection.
//!
//! One pattern covers RSA, EC, OPENSSH, DSA, unprefixed (PKCS#8) and `ENCRYPTED` private keys
//! through an optional prefix group on both the `BEGIN` and `END` markers, plus OpenPGP
//! (`-----BEGIN PGP PRIVATE KEY BLOCK-----`) and SSH2 (`---- BEGIN SSH2 ENCRYPTED PRIVATE KEY ----`)
//! blocks. `PUBLIC KEY` blocks and SSH public keys are intentionally not detected.
//!
//! A block is a `BEGIN` marker, a body of at least one byte, then the first `END` marker after
//! it. Any `END` that starts 1 to 16384 bytes ([`BODY_MAX`]) after the marker closes the block,
//! whatever the body holds. Past that bound an `END` closes the block only when the body up to it
//! is one armor run: lines of base64 characters, `=` and whitespace, and armor header lines such
//! as `Version: ...`, `Comment: ...` or `Proc-Type: ...`. A body of any length is therefore
//! redacted in full, `END` marker included.
//!
//! The body is not restricted otherwise: a nested `BEGIN` marker (of any type) inside it is
//! consumed with the rest of the body, so the span runs from the first `BEGIN` marker through its
//! closing `END` and never leaves an outer key body in clear. A `BEGIN` with no closing `END`
//! fails closed: the span runs through the end of the body's armor run, and at least through the
//! next 16384 bytes of body, or to the end of the input if that comes first, so a truncated,
//! unterminated or oversized key is still redacted.
//!
//! A single regex cannot express the bounded body without making every `BEGIN` a live thread of a
//! 16384-wide counted repetition, so the scanner below collects every `BEGIN` and `END` marker once
//! and pairs them with a forward-moving pointer into the sorted `END` list. The armor run of a
//! `BEGIN` is scanned only when no `END` lies within the bound, and the block then covers the whole
//! run, so no byte is scanned twice. Total work is linear in the input plus the number of markers,
//! and the `END` markers are only collected once a `BEGIN` has been found.

use std::ops::Range;

use regex::bytes::Regex;

use super::bytes_regex;
use crate::secrets::types::{Confidence, Matcher, SecretPattern, SecretPatternClass};

/// Longest body (in bytes) that any `END` marker closes, whatever the body holds (an 8192-bit RSA
/// key is about 6.5 KB); also the shortest fail-closed span of a `BEGIN` with no closing `END`.
/// Longer bodies are closed through their armor run (see [`armor_run_end`]).
const BODY_MAX: usize = 16384;

const BEGIN_SOURCE: &str = r"-----BEGIN (?:(?:RSA |EC |OPENSSH |DSA |ENCRYPTED )?PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----|---- BEGIN SSH2 ENCRYPTED PRIVATE KEY ----";
const END_SOURCE: &str = r"-----END (?:(?:RSA |EC |OPENSSH |DSA |ENCRYPTED )?PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----|---- END SSH2 ENCRYPTED PRIVATE KEY ----";

/// Whether `byte` may appear in an armor body line: base64 (standard alphabet), `=` padding or
/// checksum, and ASCII whitespace.
const fn is_armor_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(byte, b'+' | b'/' | b'=' | b' ' | b'\t' | b'\r' | b'\n')
}

/// Whether `line` starts like an armor header (`Version: `, `Comment: `, `Proc-Type: `,
/// `DEK-Info: `, `Hash: `): an ASCII letter, letters, digits or `-`, then `": "`.
fn is_header_line(line: &[u8]) -> bool {
    if !line.first().is_some_and(u8::is_ascii_alphabetic) {
        return false;
    }
    let name_len = line
        .iter()
        .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'-')
        .count();
    line.get(name_len..)
        .is_some_and(|rest| rest.starts_with(b": "))
}

/// The end of the armor run that starts at `start`: the first byte that is neither part of an
/// armor body line ([`is_armor_byte`]) nor of an armor header line ([`is_header_line`]; a header
/// line ending in a backslash continues on the next line), or the end of `bytes`. Linear in the run length.
fn armor_run_end(bytes: &[u8], start: usize) -> usize {
    let mut pos = start;
    // `start` is the end of a `BEGIN` marker, which is not the start of a line.
    let mut line_start = false;
    let mut continued_header = false;
    loop {
        let rest = bytes.get(pos..).unwrap_or_default();
        if line_start && (continued_header || is_header_line(rest)) {
            let Some(newline) = rest.iter().position(|byte| *byte == b'\n') else {
                return bytes.len();
            };
            let line = rest.get(..newline).unwrap_or_default();
            continued_header = line.trim_ascii_end().ends_with(b"\\");
            pos = pos.saturating_add(newline).saturating_add(1);
            continue;
        }
        line_start = false;
        continued_header = false;
        match rest.first() {
            None => return pos,
            Some(b'\n') => line_start = true,
            Some(byte) if is_armor_byte(*byte) => {}
            Some(_) => return pos,
        }
        pos = pos.saturating_add(1);
    }
}

/// Pairs each `BEGIN` marker with the first `END` marker that starts at least one byte after it,
/// either at most [`BODY_MAX`] bytes after it or anywhere within the armor run of the body
/// ([`armor_run_end`]). Without such an `END`, the block runs to the end of the armor run, but at
/// least [`BODY_MAX`] bytes past the marker (or to the end of `text`). `BEGIN` markers inside a
/// returned block are consumed by it.
fn find_blocks(begin: &Regex, end: &Regex, text: &str) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let mut begins = begin.find_iter(bytes).peekable();
    if begins.peek().is_none() {
        return Vec::new();
    }
    let ends: Vec<Range<usize>> = end.find_iter(bytes).map(|found| found.range()).collect();
    let mut blocks = Vec::new();
    let mut consumed_until = 0;
    let mut next_end = 0;

    for marker in begins {
        if marker.start() < consumed_until {
            continue;
        }
        let body_start = marker.end();

        // Both lists are sorted and `body_start` never decreases, so the pointer only moves forward.
        // The body must be at least one byte long: skip an END that starts at the body start.
        while ends
            .get(next_end)
            .is_some_and(|closing| closing.start <= body_start)
        {
            next_end += 1;
        }

        let bound = body_start.saturating_add(BODY_MAX);
        let closing = ends.get(next_end);
        let block_end = match closing {
            Some(closing) if closing.start <= bound => closing.end,
            _ => {
                // The block covers at least the whole run, so each run is scanned once.
                let run_end = armor_run_end(bytes, body_start);
                match closing {
                    Some(closing) if closing.start <= run_end => closing.end,
                    _ => run_end.max(bound.min(bytes.len())),
                }
            }
        };
        if block_end > marker.start() {
            blocks.push(marker.start()..block_end);
            consumed_until = block_end;
        }
    }
    blocks
}

/// The private-key catalog entry (`pem-private-key`).
pub(crate) fn patterns() -> Vec<SecretPattern> {
    let (Some(begin), Some(end)) = (
        bytes_regex(BEGIN_SOURCE, false),
        bytes_regex(END_SOURCE, false),
    ) else {
        return Vec::new();
    };

    vec![
        SecretPattern::new(
            "pem-private-key",
            SecretPatternClass::GenericSecret,
            "Private key (PEM format)",
            Confidence::High,
            Matcher::custom(move |text| find_blocks(&begin, &end, text)),
        )
        .with_prefilter("begin "),
    ]
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::super::test_support::{assert_within_budget, is_match, matched_texts, ranges};
    use super::*;

    static PATTERNS: LazyLock<Vec<SecretPattern>> = LazyLock::new(patterns);

    fn pattern() -> &'static SecretPattern {
        &PATTERNS[0]
    }

    #[test]
    fn exports_exactly_one_pattern() {
        assert_eq!(PATTERNS.len(), 1);
    }

    #[test]
    fn has_a_stable_id_and_metadata() {
        assert_eq!(pattern().id, "pem-private-key");
        assert_eq!(pattern().class, SecretPatternClass::GenericSecret);
        assert_eq!(pattern().confidence, Confidence::High);
        assert_eq!(pattern().description, "Private key (PEM format)");
    }

    #[test]
    fn matches_every_key_type_variant() {
        for prefix in ["RSA ", "EC ", "OPENSSH ", "DSA ", "ENCRYPTED ", ""] {
            let block = format!(
                "-----BEGIN {prefix}PRIVATE KEY-----\nMIIBOgIBAAJBAK6sample+fake+base64+body==\n-----END {prefix}PRIVATE KEY-----"
            );
            assert!(is_match(pattern(), &block), "{prefix:?}");
        }
    }

    #[test]
    fn matches_pgp_and_ssh2_private_key_blocks() {
        for block in [
            "-----BEGIN PGP PRIVATE KEY BLOCK-----\n\nlQOYBF0fake\n=abcd\n-----END PGP PRIVATE KEY BLOCK-----",
            "---- BEGIN SSH2 ENCRYPTED PRIVATE KEY ----\nComment: \"fake\"\nP2/56wAAAfake\n---- END SSH2 ENCRYPTED PRIVATE KEY ----",
        ] {
            let text = format!("before\n{block}\nafter");
            assert_eq!(matched_texts(pattern(), &text), [block]);
        }
        assert!(!is_match(
            pattern(),
            "-----BEGIN PGP PUBLIC KEY BLOCK-----\nbody\n-----END PGP PUBLIC KEY BLOCK-----"
        ));
    }

    #[test]
    fn does_not_match_a_public_key_block() {
        let block =
            "-----BEGIN PUBLIC KEY-----\nMIIBIjsample+fake+body==\n-----END PUBLIC KEY-----";
        assert!(!is_match(pattern(), block));
    }

    #[test]
    fn matches_the_whole_encrypted_block_span() {
        let block = "-----BEGIN ENCRYPTED PRIVATE KEY-----\nMIIFHDBOBgkqhkiG9w0BBQ0wQTApBgkq\n-----END ENCRYPTED PRIVATE KEY-----";
        let text = format!("x\n{block}\ny");
        assert_eq!(matched_texts(pattern(), &text), [block]);
    }

    #[test]
    fn a_repeated_encrypted_begin_marker_is_linear() {
        let input = "-----BEGIN ENCRYPTED PRIVATE KEY-----".repeat(10_000);
        assert_within_budget("repeated encrypted BEGIN", || {
            assert_covers_all(&input);
        });
    }

    /// Asserts the blocks found in `input` are disjoint and leave nothing uncovered but fragments
    /// of a `BEGIN` marker cut by a block's bound (each shorter than a whole marker).
    fn assert_covers_all(input: &str) {
        let found = ranges(pattern(), input);
        assert!(!found.is_empty());
        let mut cursor = 0;
        for range in found {
            assert!(range.start >= cursor);
            assert!(range.start - cursor < 40, "gap {cursor}..{}", range.start);
            cursor = range.end;
        }
        assert!(input.len() - cursor < 40);
    }

    #[test]
    fn plain_text_does_not_match() {
        assert!(!is_match(
            pattern(),
            "just some ordinary text, nothing secret here"
        ));
    }

    #[test]
    fn a_long_block_with_no_end_marker_is_cheap_and_redacted_through_its_armor_run() {
        let marker = "-----BEGIN RSA PRIVATE KEY-----";
        let input = format!("{marker}\n{}", "a".repeat(500_000));
        assert_within_budget("no END marker", || {
            assert_eq!(ranges(pattern(), &input), vec![0..input.len()]);
        });
    }

    /// A base64 body of `lines` 64-byte lines.
    fn armor_body(lines: usize) -> String {
        "MIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQC7fake+body/0==\n".repeat(lines)
    }

    #[test]
    fn a_pem_body_longer_than_the_bound_is_redacted_in_full() {
        let body = armor_body(BODY_MAX / 64 * 4);
        assert!(body.len() > 4 * BODY_MAX);
        let key = format!("-----BEGIN RSA PRIVATE KEY-----\n{body}-----END RSA PRIVATE KEY-----");
        let text = format!("before\n{key}\nafter");
        assert_eq!(matched_texts(pattern(), &text), [key.as_str()]);
    }

    #[test]
    fn a_legacy_encrypted_pem_body_with_headers_longer_than_the_bound_is_redacted_in_full() {
        let body = armor_body(BODY_MAX / 64 + 10);
        let key = format!(
            "-----BEGIN RSA PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,0123ABCD\n\n{body}-----END RSA PRIVATE KEY-----"
        );
        assert_eq!(matched_texts(pattern(), &key), [key.as_str()]);
    }

    #[test]
    fn a_pgp_key_block_longer_than_the_bound_is_redacted_in_full() {
        let body = armor_body(BODY_MAX / 64 * 3);
        let key = format!(
            "-----BEGIN PGP PRIVATE KEY BLOCK-----\nVersion: GnuPG v2\nComment: a long \\\n  continued comment, with \"punctuation\"\n\n{body}=abcd\n-----END PGP PRIVATE KEY BLOCK-----"
        );
        let text = format!("x\n{key}\ny");
        assert_eq!(matched_texts(pattern(), &text), [key.as_str()]);
    }

    #[test]
    fn an_end_on_the_same_line_as_the_body_closes_a_long_block() {
        let body = "A".repeat(BODY_MAX * 2);
        let key = format!("-----BEGIN PRIVATE KEY-----{body}-----END PRIVATE KEY-----");
        assert_eq!(matched_texts(pattern(), &key), [key.as_str()]);
    }

    #[test]
    fn a_long_unterminated_body_is_redacted_to_the_end_of_its_armor_run() {
        let marker = "-----BEGIN PGP PRIVATE KEY BLOCK-----";
        let body = armor_body(BODY_MAX / 64 * 2);
        let text = format!("{marker}\n{body}### log line after the key; {{\"k\": 1}}");
        let run = marker.len() + 1 + body.len();
        assert!(run > marker.len() + BODY_MAX);
        assert_eq!(ranges(pattern(), &text), vec![0..run]);
    }

    #[test]
    fn a_long_unterminated_body_runs_to_the_end_of_the_input() {
        let text = format!("-----BEGIN OPENSSH PRIVATE KEY-----\n{}", armor_body(600));
        assert_eq!(ranges(pattern(), &text), vec![0..text.len()]);
    }

    #[test]
    fn an_end_after_the_armor_run_and_the_bound_does_not_close_the_block() {
        let marker = "-----BEGIN PRIVATE KEY-----";
        let prose = format!("short body\n# {}\n", "not armor; ".repeat(2_000));
        let text = format!("{marker}{prose}-----END PRIVATE KEY-----");
        assert!(prose.len() > BODY_MAX);
        // Fails closed to the bound, not to the far END marker.
        assert_eq!(ranges(pattern(), &text), vec![0..marker.len() + BODY_MAX]);
    }

    #[test]
    fn a_short_armor_run_still_fails_closed_to_the_bound() {
        let marker = "-----BEGIN EC PRIVATE KEY-----";
        let text = format!("{marker}\nMIIfake\n{}", "#".repeat(BODY_MAX * 2));
        assert_eq!(ranges(pattern(), &text), vec![0..marker.len() + BODY_MAX]);
    }

    #[test]
    fn a_mebibyte_armor_body_is_linear() {
        let body = armor_body(1_048_576 / 64);
        let input = format!("-----BEGIN PRIVATE KEY-----\n{body}-----END PRIVATE KEY-----");
        assert_within_budget("mebibyte armor body", || {
            assert_eq!(ranges(pattern(), &input), vec![0..input.len()]);
        });
        let unterminated = format!("-----BEGIN PRIVATE KEY-----\n{body}");
        assert_within_budget("mebibyte unterminated armor body", || {
            assert_eq!(
                ranges(pattern(), &unterminated),
                vec![0..unterminated.len()]
            );
        });
    }

    #[test]
    fn many_begin_markers_separated_by_armor_lines_are_linear() {
        let input = "-----BEGIN PRIVATE KEY-----\nMII=\n".repeat(30_000);
        assert_within_budget("BEGIN markers between armor lines", || {
            assert_covers_all(&input);
        });
    }

    #[test]
    fn armor_header_lines_are_recognised() {
        assert!(is_header_line(b"Version: GnuPG"));
        assert!(is_header_line(b"DEK-Info: AES"));
        assert!(!is_header_line(b"Version:GnuPG"));
        assert!(!is_header_line(b"-Version: x"));
        assert!(!is_header_line(b"9abc: x"));
        assert!(!is_header_line(b""));
    }

    #[test]
    fn an_unterminated_block_runs_to_the_end_of_short_input() {
        let text = "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANtruncated";
        assert_eq!(matched_texts(pattern(), text), [text]);
        let text = "-----BEGIN OPENSSH PRIVATE KEY-----";
        assert_eq!(matched_texts(pattern(), text), [text]);
    }

    #[test]
    fn near_miss_end_markers_are_cheap() {
        let near_miss = "-----END CERTIFICATE-----\n";
        let input = format!(
            "-----BEGIN RSA PRIVATE KEY-----\n{}",
            near_miss.repeat(20_000)
        );
        assert_within_budget("near-miss END", || {
            assert_eq!(ranges(pattern(), &input).len(), 1);
        });
    }

    #[test]
    fn a_repeated_begin_marker_is_linear() {
        let input = "-----BEGIN PRIVATE KEY-----".repeat(10_000);
        assert_within_budget("repeated BEGIN", || {
            assert_covers_all(&input);
        });
    }

    #[test]
    fn detects_a_realistic_multi_line_key_and_every_key_in_a_text_with_several() {
        let body = "MIIEvQIBADANBgkqhkiG9w0BAQEFAASC".repeat(60);
        let key = format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----");
        let text = format!("x\n{key}\ny\n{key}\nz");
        assert_eq!(
            matched_texts(pattern(), &text),
            [key.as_str(), key.as_str()]
        );
    }

    #[test]
    fn a_nested_begin_marker_is_consumed_by_the_outer_block() {
        let text = "-----BEGIN RSA PRIVATE KEY-----\nMIIBOUTERBODYLEAK1\n-----BEGIN RSA PRIVATE KEY-----\nMIIBINNERBODY0001\n-----END RSA PRIVATE KEY-----";
        assert_eq!(matched_texts(pattern(), text), [text]);
    }

    #[test]
    fn nested_begin_markers_of_any_type_are_consumed() {
        let inner = "-----BEGIN PRIVATE KEY-----\nbody\n-----END PRIVATE KEY-----";
        let text = format!("-----BEGIN RSA PRIVATE KEY-----\nouter secret\n{inner}\nafter");
        let found = matched_texts(pattern(), &text);
        assert_eq!(found.len(), 1);
        assert!(found[0].contains("outer secret"));
        assert!(found[0].ends_with("-----END PRIVATE KEY-----"));

        let text =
            "-----BEGIN PRIVATE KEY-----\n-----BEGIN CERTIFICATE-----\n-----END PRIVATE KEY-----";
        assert_eq!(matched_texts(pattern(), text), [text]);
    }

    #[test]
    fn a_block_ends_at_the_first_end_marker_and_a_later_block_is_separate() {
        let first = "-----BEGIN PRIVATE KEY-----\none\n-----END PRIVATE KEY-----";
        let second = "-----BEGIN EC PRIVATE KEY-----\ntwo\n-----END EC PRIVATE KEY-----";
        let text = format!("{first}\nlast words\n{second}");
        assert_eq!(matched_texts(pattern(), &text), [first, second]);
    }

    #[test]
    fn an_unterminated_outer_block_does_not_hide_a_following_complete_block() {
        let outer = "-----BEGIN RSA PRIVATE KEY-----";
        let inner = "-----BEGIN PRIVATE KEY-----\nbody\n-----END PRIVATE KEY-----";
        let filler = "a".repeat(BODY_MAX + 10);
        let text = format!("{outer}{filler}\n{inner}");
        let found = matched_texts(pattern(), &text);
        assert_eq!(found.len(), 2);
        // The outer block runs through its armor run, which stops at the inner BEGIN marker.
        assert_eq!(found[0].len(), outer.len() + filler.len() + 1);
        assert_eq!(found[1], inner);
    }

    #[test]
    fn many_begin_markers_with_no_end_are_cheap_at_the_input_limit() {
        let marker = "-----BEGIN RSA PRIVATE KEY-----";
        let input = marker.repeat(1_048_576 / marker.len());
        assert_within_budget("mebibyte of BEGIN markers", || {
            assert_covers_all(&input);
        });
    }

    #[test]
    fn many_begin_markers_followed_by_one_end_are_one_block() {
        let marker = "-----BEGIN RSA PRIVATE KEY-----\n";
        let end = "-----END RSA PRIVATE KEY-----";
        let count = 400;
        let input = format!("{}{end}", marker.repeat(count));
        assert_within_budget("many BEGIN then END", || {
            assert_eq!(matched_texts(pattern(), &input), [input.as_str()]);
        });
    }

    #[test]
    fn the_body_must_not_be_empty() {
        // An END right after the BEGIN does not close it; the block is unterminated and fails
        // closed to the end of the input.
        let empty = "-----BEGIN PRIVATE KEY----------END PRIVATE KEY----- tail";
        assert_eq!(ranges(pattern(), empty), vec![0..empty.len()]);
        assert!(is_match(
            pattern(),
            "-----BEGIN PRIVATE KEY-----x-----END PRIVATE KEY-----"
        ));
    }

    #[test]
    fn past_the_bound_only_an_armor_body_is_closed_by_its_end() {
        let begin = "-----BEGIN PRIVATE KEY-----";
        let end = "-----END PRIVATE KEY-----";
        let at_limit = format!("{begin}{}{end}", "#".repeat(BODY_MAX));
        let over_limit = format!("{begin}{}{end}", "#".repeat(BODY_MAX + 1));
        let armor_over_limit = format!("{begin}{}{end}", "a".repeat(BODY_MAX + 1));
        // Within the bound any body closes.
        assert_eq!(ranges(pattern(), &at_limit), vec![0..at_limit.len()]);
        // Past the bound a non-armor body is not closed and is redacted to the bound.
        assert_eq!(
            ranges(pattern(), &over_limit),
            vec![0..begin.len() + BODY_MAX]
        );
        // An armor body of any length is closed by its END.
        assert_eq!(
            ranges(pattern(), &armor_over_limit),
            vec![0..armor_over_limit.len()]
        );
    }

    #[test]
    fn non_ascii_text_around_a_block_is_handled() {
        let key = "-----BEGIN PRIVATE KEY-----\nbody\n-----END PRIVATE KEY-----";
        let text = format!("\u{e9}{key}\u{e9}");
        assert_eq!(matched_texts(pattern(), &text), [key]);
    }
}
