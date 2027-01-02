//! Literal block scalars (R350 of `docs/spec-emit.md`).

use super::error::EmitError;
use super::is_escape_required;
use crate::yaml::error::LimitKind;

/// Whether the content of `text` allows a literal block scalar: rules 3 to 7
/// of R350.
///
/// # Contract
///
/// Rules 1 and 2 belong to the caller: it asks only when
/// `EmitOptions::block_scalars` is on and the string, tagged or not, is the
/// root, a sequence item or a mapping value, never a key. The answer depends
/// on `text` alone, not on a tag, a column or a limit. `false` is always safe:
/// the caller then writes a quoted or plain scalar.
pub(super) fn is_literal_eligible(text: &str) -> bool {
    // Rule 3.
    text.contains('\n')
        // Rule 4.
        && text
            .chars()
            .all(|c| matches!(c, '\n' | '\t') || !is_escape_required(c))
        // Rule 5.
        && !text.split('\n').any(|line| line.ends_with([' ', '\t']))
        // Rules 6 and 7: a line that is not empty exists exactly when some
        // character is not LF.
        && text
            .split('\n')
            .find(|line| !line.is_empty())
            .is_some_and(|first| !first.starts_with([' ', '\t']))
}

/// Appends `text` to `out` as a literal block scalar.
///
/// # Contract
///
/// - The caller has already appended whatever precedes the header on its line:
///   nothing at the root; otherwise the indicator and a space; and for a
///   tagged string the tag and a space.
/// - Appends the header (`|-`, `|` or `|+`), LF, then every content line and,
///   for two or more final breaks in `text`, the further empty lines. Every
///   appended line, the last included, ends with LF, so the caller adds no
///   line break.
/// - `content_column` is the number of spaces in front of every non-empty
///   content line; an empty line gets none. It is an absolute column chosen by
///   the caller by R345, at least 2 and greater than the column of the
///   enclosing block collection. No indentation indicator is written.
/// - `max_bytes` bounds `out.len()` as a whole, text that was there before the
///   call included. It is checked after each appended piece (the header, each
///   indentation, each line, each break), and writing stops at the first piece
///   that passes it, so the block is never built whole and then measured. A
///   length equal to `max_bytes` is accepted.
/// - The caller has bounded `text` by `max_scalar_bytes`; that limit is not
///   checked here.
/// - `out` is only appended to.
/// - The caller passes only text for which [`is_literal_eligible`] returns
///   `true`. For other text the output is unspecified, but nothing panics.
///
/// # Errors
///
/// [`EmitError::Limit`] with `LimitKind::Bytes` when `out` grows past
/// `max_bytes`, and [`EmitError::Internal`] for a broken invariant. What `out`
/// holds after an error is unspecified.
pub(super) fn write_literal(
    out: &mut String,
    text: &str,
    content_column: usize,
    max_bytes: usize,
) -> Result<(), EmitError> {
    let body = text.trim_end_matches('\n');
    // The LF is one byte, so the difference in length counts the final breaks.
    let final_breaks = text.len().saturating_sub(body.len());
    let header = match final_breaks {
        0 => "|-",
        1 => "|",
        _ => "|+",
    };
    append(out, header, max_bytes)?;
    append(out, "\n", max_bytes)?;
    for line in body.split('\n') {
        if !line.is_empty() {
            out.extend(std::iter::repeat_n(' ', content_column));
            check_length(out, max_bytes)?;
            append(out, line, max_bytes)?;
        }
        append(out, "\n", max_bytes)?;
    }
    // The first final break ends the last line of the body.
    for _ in 1..final_breaks {
        append(out, "\n", max_bytes)?;
    }
    Ok(())
}

/// Appends one piece and checks the length of the whole output.
fn append(out: &mut String, piece: &str, max_bytes: usize) -> Result<(), EmitError> {
    out.push_str(piece);
    check_length(out, max_bytes)
}

/// `Limit(Bytes)` when `out` is longer than `max_bytes`.
const fn check_length(out: &str, max_bytes: usize) -> Result<(), EmitError> {
    if out.len() > max_bytes {
        Err(EmitError::Limit(LimitKind::Bytes))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{EmitError, LimitKind, is_escape_required, is_literal_eligible, write_literal};
    use crate::yaml::options::Options;
    use crate::yaml::stream::{parse, parse_all};
    use crate::yaml::value::{Mapping, Tag, Tagged, Value};

    /// Eligible strings that cover the chomping forms and the awkward content.
    const SAMPLES: &[&str] = &[
        "a\nb",
        "a\nb\n",
        "a\n",
        "a\n\n",
        "a\nb\n\n\n\n",
        "\na",
        "\n\n\na\n",
        "a\n\n\nb",
        "a\n\nb\n\n",
        "---\n...",
        "---\n",
        "...\n\n",
        "\n---\n...\n--- a\n... b\n",
        "a\n  indented\n\tafter a tab\n \t both\nb",
        "# no comment\nkey: value\n- item\n? key\n: value\n",
        "%YAML 1.2\n---\n!tag &anchor *alias",
        "|\n>\n|+2\n",
        "'single' \"double\" \\n\n[flow], {flow}",
        "a\tb\nc",
        "true\nnull\n12",
        "\u{A0}x\u{A0}\n\u{3000}\ny\u{3000}",
        "caf\u{e9} \u{1F600}\n\u{10FFFF}\u{FFFD}\u{1FFFE}",
        "x: |-\n  y",
    ];

    /// A place for a literal block: the text before it, the content column for
    /// an indentation step, the text after it and the value it all reads as.
    struct Context {
        name: &'static str,
        before: &'static str,
        column: fn(usize) -> usize,
        after: &'static str,
        wrap: fn(Value) -> Value,
    }

    fn map<const N: usize>(entries: [(&str, Value); N]) -> Value {
        let entries = entries.map(|(key, value)| (Value::from(key), value));
        Value::from(entries.into_iter().collect::<Mapping>())
    }

    fn seq<const N: usize>(items: [Value; N]) -> Value {
        Value::from(Vec::from(items))
    }

    fn contexts() -> Vec<Context> {
        vec![
            Context {
                name: "root",
                before: "",
                column: |indent| indent,
                after: "",
                wrap: |value| value,
            },
            Context {
                name: "mapping value, last",
                before: "key: ",
                column: |indent| indent,
                after: "",
                wrap: |value| map([("key", value)]),
            },
            Context {
                name: "mapping value, followed",
                before: "key: ",
                column: |indent| indent,
                after: "next: z\n",
                wrap: |value| map([("key", value), ("next", Value::from("z"))]),
            },
            Context {
                name: "nested mapping value",
                before: "outer:\n  key: ",
                column: |indent| 2 + indent,
                after: "  next: z\nlast: w\n",
                wrap: |value| {
                    let inner = map([("key", value), ("next", Value::from("z"))]);
                    map([("outer", inner), ("last", Value::from("w"))])
                },
            },
            Context {
                name: "sequence item",
                before: "- ",
                column: |indent| indent,
                after: "- z\n",
                wrap: |value| seq([value, Value::from("z")]),
            },
            Context {
                name: "compact nested sequence item",
                before: "- - ",
                column: |indent| 2 + indent,
                after: "  - y\n- z\n",
                wrap: |value| seq([seq([value, Value::from("y")]), Value::from("z")]),
            },
            Context {
                name: "value in a compact mapping item",
                before: "- key: ",
                column: |indent| 2 + indent,
                after: "  next: z\n- w\n",
                wrap: |value| {
                    let item = map([("key", value), ("next", Value::from("z"))]);
                    seq([item, Value::from("w")])
                },
            },
            Context {
                name: "explicit entry value",
                before: "? k\n: ",
                column: |indent| indent,
                after: "next: z\n",
                wrap: |value| map([("k", value), ("next", Value::from("z"))]),
            },
            Context {
                name: "tagged string",
                before: "key: !t ",
                column: |indent| indent,
                after: "next: z\n",
                wrap: |value| {
                    let tagged = Value::from(Tagged::new(Tag::new("!t"), value));
                    map([("key", tagged), ("next", Value::from("z"))])
                },
            },
        ]
    }

    fn written(text: &str, column: usize) -> String {
        let mut out = String::new();
        write_literal(&mut out, text, column, usize::MAX).expect("no limit");
        out
    }

    /// Writes `text` in every context with every indentation step and compares
    /// what the public `parse` reads.
    fn assert_round_trips(contexts: &[Context], text: &str, steps: &[usize]) {
        assert!(is_literal_eligible(text), "not eligible: {text:?}");
        for context in contexts {
            for &indent in steps {
                let mut out = String::from(context.before);
                write_literal(&mut out, text, (context.column)(indent), usize::MAX)
                    .expect("no limit");
                assert!(out.ends_with('\n'));
                out.push_str(context.after);
                let expected = (context.wrap)(Value::from(text));
                let read = parse(&out, &Options::new());
                assert!(
                    read.as_ref().ok() == Some(&expected),
                    "{}, indent {indent}, string {text:?}, text {out:?}, error {:?}",
                    context.name,
                    read.err(),
                );
            }
        }
    }

    #[test]
    fn samples_round_trip_everywhere() {
        let contexts = contexts();
        for text in SAMPLES {
            assert_round_trips(&contexts, text, &[2, 3, 4, 5, 6, 7, 8]);
        }
    }

    #[test]
    fn samples_round_trip_before_another_document() {
        for text in SAMPLES {
            let mut out = written(text, 2);
            out.push_str("---\n");
            write_literal(&mut out, text, 2, usize::MAX).expect("no limit");
            let read = parse_all(&out, &Options::new()).expect("two documents");
            assert_eq!(read, [Value::from(*text), Value::from(*text)], "{out:?}");
        }
    }

    #[test]
    fn writes_the_three_chomping_forms() {
        assert_eq!(written("a\nb", 2), "|-\n  a\n  b\n");
        assert_eq!(written("a\nb\n", 2), "|\n  a\n  b\n");
        assert_eq!(written("a\n\n", 2), "|+\n  a\n\n");
        assert_eq!(written("a\n\n\n\n", 2), "|+\n  a\n\n\n\n");
    }

    #[test]
    fn empty_lines_get_no_indentation() {
        assert_eq!(written("\na\n\nb", 4), "|-\n\n    a\n\n    b\n");
        assert_eq!(written("---\n...\n", 2), "|\n  ---\n  ...\n");
    }

    #[test]
    fn appends_after_existing_text() {
        let mut out = String::from("- !t ");
        write_literal(&mut out, "a\n", 2, usize::MAX).expect("no limit");
        assert_eq!(out, "- !t |\n  a\n");
    }

    #[test]
    fn ineligible_classes() {
        let table = [
            // Rule 3: no LF.
            "",
            "a",
            "a b",
            "a\tb",
            "---",
            // Rule 4: CR.
            "a\r\nb",
            "a\n\rb",
            "a\nb\r",
            // Rule 5: a line ends with a blank.
            "a \nb",
            "a\t\nb",
            "a\nb ",
            "a\nb\t",
            "a\nb \n",
            "a\n \nb",
            "a\n\t\nb",
            "a\n\n ",
            " \na",
            "\t\na",
            // Rule 6: the first line that is not empty starts with a blank.
            " a\nb",
            "\ta\nb",
            "\n a",
            "\n\n\ta\n",
            "  a\n",
            // Rule 7: only breaks.
            "\n",
            "\n\n",
            "\n\n\n\n",
        ];
        for text in table {
            assert!(!is_literal_eligible(text), "eligible: {text:?}");
        }
    }

    #[test]
    fn escape_required_characters_are_ineligible() {
        let mut count = 0_usize;
        for c in ('\0'..=char::MAX).filter(|&c| is_escape_required(c)) {
            if matches!(c, '\n' | '\t') {
                continue;
            }
            count += 1;
            for text in [
                format!("{c}a\nb"),
                format!("a{c}b\nc"),
                format!("a\n{c}b"),
                format!("a\nb{c}"),
                format!("a\n{c}\nb"),
            ] {
                assert!(!is_literal_eligible(&text), "eligible: {text:?}");
            }
        }
        assert!(count > 60);
    }

    #[test]
    fn samples_are_eligible() {
        for text in SAMPLES {
            assert!(is_literal_eligible(text), "not eligible: {text:?}");
        }
    }

    /// Every string of up to six characters over a small hostile alphabet.
    #[test]
    fn every_short_eligible_string_round_trips() {
        const ALPHABET: [char; 7] = ['a', ' ', '\t', '\n', '#', '-', '.'];
        let contexts: Vec<Context> = contexts()
            .into_iter()
            .filter(|context| {
                matches!(
                    context.name,
                    "root" | "nested mapping value" | "compact nested sequence item"
                )
            })
            .collect();
        assert_eq!(contexts.len(), 3);
        let mut level = vec![String::new()];
        let mut eligible = 0_usize;
        for _ in 0..6 {
            level = level
                .iter()
                .flat_map(|prefix| ALPHABET.iter().map(move |c| format!("{prefix}{c}")))
                .collect();
            for text in level.iter().filter(|text| is_literal_eligible(text)) {
                eligible += 1;
                assert_round_trips(&contexts, text, &[2]);
            }
        }
        assert!(eligible > 10_000, "{eligible}");
    }

    /// Longer strings built from hostile fragments with a fixed-seed
    /// generator.
    #[test]
    fn random_eligible_strings_round_trip() {
        const FRAGMENTS: &[&str] = &[
            "\n",
            "\n",
            "\n",
            "\n\n",
            " ",
            "  ",
            "\t",
            "a",
            "---",
            "...",
            "#",
            ": ",
            "- ",
            "? ",
            "|",
            ">",
            "+",
            "1",
            "%",
            "!",
            "&",
            "*",
            "'",
            "\"",
            "\\",
            "[",
            "{",
            "<<",
            "\u{A0}",
            "\u{3000}",
            "\u{1F600}",
            "\u{FFFD}",
        ];
        let contexts = contexts();
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move |bound: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let bound = u64::try_from(bound).expect("small bound");
            usize::try_from(state % bound).expect("below the bound")
        };
        let mut eligible = 0_usize;
        for _ in 0..20_000 {
            let length = 1 + next(24);
            let text: String = (0..length)
                .filter_map(|_| FRAGMENTS.get(next(FRAGMENTS.len())).copied())
                .collect();
            if is_literal_eligible(&text) {
                eligible += 1;
                let indent = 2 + next(7);
                assert_round_trips(&contexts, &text, &[indent]);
            }
        }
        assert!(eligible > 2_000, "{eligible}");
    }

    #[test]
    fn byte_budget_boundary_covers_the_whole_output() {
        for text in SAMPLES {
            for prefix in ["", "key: "] {
                let mut full = String::from(prefix);
                write_literal(&mut full, text, 4, usize::MAX).expect("no limit");

                let mut exact = String::from(prefix);
                assert_eq!(write_literal(&mut exact, text, 4, full.len()), Ok(()));
                assert_eq!(exact, full);

                // Every smaller budget fails, the one a byte short included.
                for max in 0..full.len() {
                    let mut out = String::from(prefix);
                    assert_eq!(
                        write_literal(&mut out, text, 4, max),
                        Err(EmitError::Limit(LimitKind::Bytes)),
                        "{text:?}, budget {max}",
                    );
                    assert!(full.starts_with(&out));
                }
            }
        }
    }

    #[test]
    fn writing_stops_at_the_first_piece_past_the_budget() {
        let text = "abcd\n".repeat(1_000);
        for (max, expected) in [
            (0, "|"),
            (1, "|\n"),
            (2, "|\n  "),
            (4, "|\n  abcd"),
            (8, "|\n  abcd\n"),
        ] {
            let mut out = String::new();
            assert_eq!(
                write_literal(&mut out, &text, 2, max),
                Err(EmitError::Limit(LimitKind::Bytes)),
            );
            assert_eq!(out, expected, "budget {max}");
        }
    }

    #[test]
    fn ineligible_text_does_not_panic() {
        for text in ["", "\n", "\n\n\n", "a", " a \r\n", "\u{0}\n"] {
            let mut out = String::new();
            write_literal(&mut out, text, 2, usize::MAX).expect("no limit");
        }
    }
}
