//! One-line scalars: plain, single-quoted, double-quoted and numbers (R347 to
//! R349 and R351 of `docs/spec-emit.md`).

use std::fmt::Write as _;

use crate::yaml::compose::resolve::{Resolved, resolve_plain};
use crate::yaml::value::Number;

use super::error::EmitError;
use super::is_escape_required;

/// The smallest decimal exponent of a float written positionally (R351).
const MIN_POSITIONAL_EXPONENT: i32 = -5;
/// The largest decimal exponent of a float written positionally (R351).
const MAX_POSITIONAL_EXPONENT: i32 = 15;

/// The content of a scalar node.
///
/// It has no `Debug`, so content cannot be printed through it.
#[derive(Clone, Copy)]
pub(super) enum ScalarValue<'a> {
    /// Written `null`.
    Null,
    /// Written `true` or `false`.
    Bool(bool),
    /// Written by R351.
    Number(&'a Number),
    /// Written plain (R347, R348) or else quoted (R349).
    String(&'a str),
}

/// Appends the one-line form of `scalar` to `out`.
///
/// # Contract
///
/// - Appends the scalar text only, quotes and escapes included: no tag, no
///   leading or trailing space, no `:` indicator and no line break. The
///   appended text is never empty and holds no escape-required character.
/// - The text is the same for a key and for a value: keys are written in block
///   context, and R347 and R348 apply at every position, so no position is
///   passed. A string is never written as a literal block here; where R350
///   allows one, the caller asks `block` first.
/// - `out` may already hold text. It is only appended to: nothing before the
///   old end is read or changed, and the plain checks look at the string, not
///   at `out`.
/// - No limit is checked. The caller bounds a string by `max_scalar_bytes`
///   before the call. For the other kinds that limit counts the written text.
///   The caller measures what was appended for every limit on it (that one,
///   the output size, the length of an implicit key), so it may pass an empty
///   scratch string.
/// - A tagged string is written like any other string.
///
/// # Errors
///
/// [`EmitError::Internal`] only, for a broken invariant; no input raises it.
/// What `out` holds after an error is unspecified.
pub(super) fn write_scalar(out: &mut String, scalar: ScalarValue<'_>) -> Result<(), EmitError> {
    match scalar {
        ScalarValue::Null => out.push_str("null"),
        ScalarValue::Bool(true) => out.push_str("true"),
        ScalarValue::Bool(false) => out.push_str("false"),
        ScalarValue::Number(number) => write_number(out, number)?,
        ScalarValue::String(text) => write_string(out, text)?,
    }
    Ok(())
}

/// Appends a number by R351.
fn write_number(out: &mut String, number: &Number) -> Result<(), EmitError> {
    if let Some(signed) = number.as_i64() {
        write!(out, "{signed}").map_err(|_| EmitError::Internal)
    } else if let Some(unsigned) = number.as_u64() {
        write!(out, "{unsigned}").map_err(|_| EmitError::Internal)
    } else {
        write_float(out, number.as_f64().ok_or(EmitError::Internal)?)
    }
}

/// Appends a float by R351: the shortest digits that read back to the same
/// value, always with a `.` when finite.
fn write_float(out: &mut String, float: f64) -> Result<(), EmitError> {
    if float.is_nan() {
        out.push_str(".nan");
        return Ok(());
    }
    if float.is_infinite() {
        out.push_str(if float.is_sign_negative() {
            "-.inf"
        } else {
            ".inf"
        });
        return Ok(());
    }
    // `LowerExp` gives `[-]d[.ddd]e[-]E` with the shortest round-trip digits.
    let scientific = format!("{float:e}");
    let (mantissa, exponent) = scientific.split_once('e').ok_or(EmitError::Internal)?;
    let exponent: i32 = exponent.parse().map_err(|_| EmitError::Internal)?;
    let mantissa = match mantissa.strip_prefix('-') {
        Some(magnitude) => {
            out.push('-');
            magnitude
        }
        None => mantissa,
    };
    let (first, rest) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if (MIN_POSITIONAL_EXPONENT..=MAX_POSITIONAL_EXPONENT).contains(&exponent) {
        write_positional(out, first, rest, exponent)
    } else {
        let fraction = if rest.is_empty() { "0" } else { rest };
        let sign = if exponent < 0 { '-' } else { '+' };
        let magnitude = exponent.unsigned_abs();
        write!(out, "{first}.{fraction}e{sign}{magnitude}").map_err(|_| EmitError::Internal)
    }
}

/// Appends the digit `first` followed by the digits `rest`, scaled by ten to
/// the power `exponent`, with at least one digit on each side of the point.
fn write_positional(
    out: &mut String,
    first: &str,
    rest: &str,
    exponent: i32,
) -> Result<(), EmitError> {
    let places = usize::try_from(exponent.unsigned_abs()).map_err(|_| EmitError::Internal)?;
    if exponent < 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', places.saturating_sub(1)));
        out.push_str(first);
        out.push_str(rest);
        return Ok(());
    }
    // `places` digits of `rest` belong in front of the point.
    let (whole, fraction) = rest.split_at_checked(places).unwrap_or((rest, ""));
    out.push_str(first);
    out.push_str(whole);
    out.extend(std::iter::repeat_n('0', places.saturating_sub(whole.len())));
    out.push('.');
    out.push_str(if fraction.is_empty() { "0" } else { fraction });
    Ok(())
}

/// Appends a string: plain when R347 allows it, else quoted by R349.
fn write_string(out: &mut String, text: &str) -> Result<(), EmitError> {
    if is_plain_safe(text) {
        out.push_str(text);
        Ok(())
    } else if text.chars().any(is_escape_required) {
        write_double_quoted(out, text)
    } else {
        write_single_quoted(out, text);
        Ok(())
    }
}

/// Whether `text` may be written plain: rules 1 to 9 of R347.
fn is_plain_safe(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return false;
    };
    // Typing is the core resolver's alone.
    matches!(resolve_plain(text), Resolved::Str)
        && text != "<<"
        && !text.starts_with(' ')
        && !text.ends_with(' ')
        && !is_indicator(first)
        && !text.contains(": ")
        && !text.contains(" #")
        && !text.ends_with(':')
        && !text.chars().any(is_escape_required)
        && !text.starts_with("---")
        && !text.starts_with("...")
        && !is_typed_by_yaml_1_1(text)
}

/// Whether `c` may not start a plain scalar (rule 5 of R347).
const fn is_indicator(c: char) -> bool {
    matches!(
        c,
        '-' | '?'
            | ':'
            | ','
            | '['
            | ']'
            | '{'
            | '}'
            | '#'
            | '&'
            | '*'
            | '!'
            | '|'
            | '>'
            | '\''
            | '"'
            | '%'
            | '@'
            | '`'
    )
}

/// Whether a YAML 1.1 reader could type `text` as something other than a
/// string, as far as R348 goes: the cases the core schema does not cover.
fn is_typed_by_yaml_1_1(text: &str) -> bool {
    if matches!(
        text,
        "y" | "Y"
            | "yes"
            | "Yes"
            | "YES"
            | "n"
            | "N"
            | "no"
            | "No"
            | "NO"
            | "on"
            | "On"
            | "ON"
            | "off"
            | "Off"
            | "OFF"
            | "="
    ) {
        return true;
    }
    starts_like_a_number(text) || is_float_without_integer_digits(text)
}

/// Whether `text` starts with a digit, or with `+`, `-` or `.` and a digit.
fn starts_like_a_number(text: &str) -> bool {
    match text.as_bytes() {
        [b'+' | b'-' | b'.', second, ..] => second.is_ascii_digit(),
        [first, ..] => first.is_ascii_digit(),
        [] => false,
    }
}

/// Whether the whole of `text` matches
/// `[-+]?\.[0-9.]*([eE][-+][0-9]+)?`.
fn is_float_without_integer_digits(text: &str) -> bool {
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    let Some(tail) = unsigned.strip_prefix('.') else {
        return false;
    };
    match tail.split_once(['e', 'E']) {
        None => is_digits_and_points(tail),
        Some((fraction, exponent)) => {
            is_digits_and_points(fraction)
                && exponent.strip_prefix(['-', '+']).is_some_and(|digits| {
                    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
                })
        }
    }
}

fn is_digits_and_points(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// Appends `text`, which holds no escape-required character, single-quoted.
fn write_single_quoted(out: &mut String, text: &str) {
    out.push('\'');
    for (index, piece) in text.split('\'').enumerate() {
        if index > 0 {
            out.push_str("''");
        }
        out.push_str(piece);
    }
    out.push('\'');
}

/// Appends `text` double-quoted, on one line, by the table of R349.
fn write_double_quoted(out: &mut String, text: &str) -> Result<(), EmitError> {
    out.push('"');
    for c in text.chars() {
        let named = match c {
            '\\' => Some("\\\\"),
            '"' => Some("\\\""),
            '\0' => Some("\\0"),
            '\u{7}' => Some("\\a"),
            '\u{8}' => Some("\\b"),
            '\t' => Some("\\t"),
            '\n' => Some("\\n"),
            '\u{B}' => Some("\\v"),
            '\u{C}' => Some("\\f"),
            '\r' => Some("\\r"),
            '\u{1B}' => Some("\\e"),
            '\u{85}' => Some("\\N"),
            '\u{2028}' => Some("\\L"),
            '\u{2029}' => Some("\\P"),
            _ => None,
        };
        if let Some(escape) = named {
            out.push_str(escape);
        } else if is_escape_required(c) {
            let code = u32::from(c);
            // No escape-required character lies above U+FFFF.
            if code <= 0xFF {
                write!(out, "\\x{code:02X}").map_err(|_| EmitError::Internal)?;
            } else {
                write!(out, "\\u{code:04X}").map_err(|_| EmitError::Internal)?;
            }
        } else {
            out.push(c);
        }
    }
    out.push('"');
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Number, ScalarValue, is_escape_required, write_scalar};
    use crate::yaml::options::Options;
    use crate::yaml::stream::parse;
    use crate::yaml::value::{Mapping, Value};

    fn written(scalar: ScalarValue<'_>) -> String {
        let mut out = String::new();
        write_scalar(&mut out, scalar).expect("scalars are always writable");
        out
    }

    fn text_of(text: &str) -> String {
        written(ScalarValue::String(text))
    }

    fn read(source: &str) -> Value {
        parse(source, &Options::new()).expect("written text parses")
    }

    fn mapping(entries: impl IntoIterator<Item = (Value, Value)>) -> Value {
        Value::from(entries.into_iter().collect::<Mapping>())
    }

    /// Reads `scalar` back at the root, as a value, as an implicit and an
    /// explicit key, as a sequence item and in compact and nested positions.
    fn assert_reads_back(scalar: &str, expected: &Value) {
        let k = || Value::from("k");
        let v = || Value::from("v");
        let seq = |item: Value| Value::from(vec![item]);
        let table = [
            (format!("{scalar}\n"), expected.clone()),
            (format!("k: {scalar}\n"), mapping([(k(), expected.clone())])),
            (format!("{scalar}: v\n"), mapping([(expected.clone(), v())])),
            (format!("- {scalar}\n"), seq(expected.clone())),
            (
                format!("- {scalar}: v\n"),
                seq(mapping([(expected.clone(), v())])),
            ),
            (
                format!("? {scalar}\n: {scalar}\n"),
                mapping([(expected.clone(), expected.clone())]),
            ),
            (
                format!("k:\n  - - {scalar}\n"),
                mapping([(k(), seq(seq(expected.clone())))]),
            ),
        ];
        for (source, value) in table {
            assert_eq!(read(&source), value, "source {source:?}");
        }
    }

    fn assert_string_round_trips(text: &str) {
        let scalar = text_of(text);
        assert!(!scalar.is_empty(), "{text:?}");
        assert!(!scalar.chars().any(is_escape_required), "{text:?}");
        assert_reads_back(&scalar, &Value::from(text));
    }

    fn assert_plain(table: &[&str]) {
        for &text in table {
            assert_eq!(text_of(text), text, "{text:?}");
            assert_string_round_trips(text);
        }
    }

    fn assert_single_quoted(table: &[&str]) {
        for &text in table {
            let expected = format!("'{}'", text.replace('\'', "''"));
            assert_eq!(text_of(text), expected, "{text:?}");
            assert_string_round_trips(text);
        }
    }

    #[test]
    fn null_and_bools() {
        let table = [
            (ScalarValue::Null, "null", Value::Null),
            (ScalarValue::Bool(true), "true", Value::from(true)),
            (ScalarValue::Bool(false), "false", Value::from(false)),
        ];
        for (scalar, text, value) in table {
            assert_eq!(written(scalar), text);
            assert_reads_back(text, &value);
        }
    }

    #[test]
    fn only_appends() {
        let table = [
            (ScalarValue::Null, "- null"),
            (ScalarValue::String("a"), "- a"),
            (ScalarValue::String("a'"), "- a'"),
            (ScalarValue::String("'a"), "- '''a'"),
            (ScalarValue::String("\t"), "- \"\\t\""),
        ];
        for (scalar, expected) in table {
            let mut out = String::from("- ");
            write_scalar(&mut out, scalar).expect("writable");
            assert_eq!(out, expected);
        }
    }

    #[test]
    fn core_typed_shapes_are_quoted() {
        assert_single_quoted(&[
            "",
            "~",
            "null",
            "Null",
            "NULL",
            "true",
            "True",
            "TRUE",
            "false",
            "False",
            "FALSE",
            "0",
            "12",
            "-12",
            "+12",
            "007",
            "0o17",
            "0x1F",
            "9223372036854775807",
            "-9223372036854775808",
            "18446744073709551615",
            "18446744073709551616",
            "-9223372036854775809",
            "99999999999999999999",
            "0xFFFFFFFFFFFFFFFFF",
            "0o7777777777777777777777777",
            "1.0",
            "-1.5",
            "+1.5",
            "1.",
            ".5",
            "-.5",
            "1e3",
            "1E+3",
            "1.5e-6",
            "1e999",
            ".inf",
            ".Inf",
            ".INF",
            "+.inf",
            "+.Inf",
            "+.INF",
            "-.inf",
            "-.Inf",
            "-.INF",
            ".nan",
            ".NaN",
            ".NAN",
        ]);
    }

    #[test]
    fn yaml_1_1_shapes_are_quoted() {
        assert_single_quoted(&[
            "y", "Y", "yes", "Yes", "YES", "n", "N", "no", "No", "NO", "on", "On", "ON", "off",
            "Off", "OFF", "=",
        ]);
        // Digit, or sign or point and then a digit.
        assert_single_quoted(&[
            "0777",
            "1:30",
            "1.2.3",
            "1.10",
            "2000-01-01",
            "1_000",
            "0b101",
            "1x",
            "10.0.0.1",
            "+1x",
            "-1x",
            ".5x",
            "+1_000",
            ".1.2",
        ]);
        // The float pattern without integer digits.
        assert_single_quoted(&[
            ".", "..", "+.", "-.", "..1", ".e+1", ".E-12", "+..e+0", "-..", ".1e+",
        ]);
    }

    #[test]
    fn near_misses_are_plain() {
        assert_plain(&[
            "demo",
            "yEs",
            "yES",
            "oN",
            "oFF",
            "nO",
            "yy",
            "nope",
            "==",
            "a=b",
            "=a",
            "nul",
            "nULL",
            "tRue",
            "+x",
            "+",
            "~x",
            "~~",
            ".base",
            "._",
            ".e1",
            ".e+",
            ".e+x",
            ".e+1x",
            "+.x",
            ".x",
            "+.nan",
            ".iNf",
            "x1",
            "_1",
            "e5",
            "+_1",
            "+..x",
            "<",
            "<<<",
            "a<<",
            "it's",
            "a\\b",
            "a\"b",
            "a[1], {b}",
            "a:b",
            "a#b",
            "a :b",
            "a# b",
            "a - b",
            "a ? b",
            "a  b",
            "a & *b !c |d >e %f @g `h",
            "x---",
            "x...",
            "..x",
            "a\u{A0}",
            "\u{A0}a",
            "\u{3000}",
            "\u{E9}",
            "\u{1F600}",
            "\u{FFFD}",
            "\u{10FFFF}",
        ]);
    }

    #[test]
    fn syntax_shapes_are_single_quoted() {
        assert_single_quoted(&[
            "<<",
            " ",
            "  ",
            " a",
            "a ",
            "a: b",
            ": ",
            "a:",
            "a::",
            "a #b",
            " #",
            "...",
            "...x",
            "... x",
            "---",
            "---x",
            "--- x",
            "'x",
            "it's: here",
            "a\\: b",
            "a\": b",
        ]);
    }

    #[test]
    fn every_indicator_start_is_quoted() {
        for indicator in "-?:,[]{}#&*!|>'\"%@`".chars() {
            let alone = indicator.to_string();
            let joined = format!("{indicator}x");
            let spaced = format!("{indicator} x");
            assert_single_quoted(&[alone.as_str(), joined.as_str(), spaced.as_str()]);
        }
    }

    #[test]
    fn merge_key_text_stays_a_key() {
        let source = format!("{}: v\n", text_of("<<"));
        let expected = mapping([(Value::from("<<"), Value::from("v"))]);
        for merge_keys in [true, false] {
            let options = Options::new().with_merge_keys(merge_keys);
            assert_eq!(parse(&source, &options).expect("parses"), expected);
        }
    }

    #[test]
    fn double_quoted_table() {
        let table = [
            ("a\tb", r#""a\tb""#),
            ("a\nb", r#""a\nb""#),
            ("a\r\n", r#""a\r\n""#),
            ("\n", r#""\n""#),
            ("a \nb", r#""a \nb""#),
            (" a\nb", r#"" a\nb""#),
            ("\0\u{7}\u{8}\t", r#""\0\a\b\t""#),
            ("\n\u{B}\u{C}\r\u{1B}", r#""\n\v\f\r\e""#),
            ("a\u{85}b", r#""a\Nb""#),
            ("\u{2028}\u{2029}", r#""\L\P""#),
            ("\u{1}\u{6}\u{E}\u{1A}\u{1F}", r#""\x01\x06\x0E\x1A\x1F""#),
            ("a\u{7F}", r#""a\x7F""#),
            ("\u{80}\u{84}\u{86}\u{9F}", r#""\x80\x84\x86\x9F""#),
            ("\u{FEFF}a", r#""\uFEFFa""#),
            ("\u{FFFE}\u{FFFF}", r#""\uFFFE\uFFFF""#),
            ("\\\"\t", r#""\\\"\t""#),
            ("'\t#: ", r#""'\t#: ""#),
            (" \u{A0}\u{1F600}\t ", "\" \u{A0}\u{1F600}\\t \""),
            ("---\n...", r#""---\n...""#),
            ("\u{1}0f", r#""\x010f""#),
        ];
        for (text, expected) in table {
            assert_eq!(text_of(text), expected, "{text:?}");
            assert_string_round_trips(text);
        }
    }

    /// Every `char`, in the middle, alone, at the start and at the end of a
    /// string, as a key and as a value.
    #[test]
    fn every_char_round_trips() {
        let chars: Vec<char> = ('\0'..=char::MAX).collect();
        // Above U+FFFF only a sample: the writer treats all of them alike.
        let sampled: Vec<char> = chars
            .into_iter()
            .filter(|&c| u32::from(c) <= 0xFFFF || u32::from(c) % 251 == 0 || c == char::MAX)
            .collect();
        for chunk in sampled.chunks(256) {
            let strings = chunk
                .iter()
                .flat_map(|&c| {
                    [
                        format!("a{c}b"),
                        format!("{c}"),
                        format!("{c}z"),
                        format!("z{c}"),
                    ]
                })
                .collect();
            assert_batch_round_trips(strings);
        }
    }

    /// Every string of up to three characters from an alphabet of the
    /// characters that matter to the syntax and to typing.
    #[test]
    fn short_hostile_strings_round_trip() {
        const ALPHABET: [char; 40] = [
            'a', 'e', 'x', 'o', 'n', '0', '1', ' ', '\t', '\n', '\r', ':', '#', '-', '+', '?', '.',
            ',', '\'', '"', '\\', '<', '=', '~', '_', '[', ']', '{', '}', '&', '*', '!', '|', '>',
            '%', '@', '`', '\u{85}', '\u{A0}', '\u{FEFF}',
        ];
        let mut all = vec![String::new()];
        let mut previous = vec![String::new()];
        for _ in 0..3 {
            previous = previous
                .iter()
                .flat_map(|prefix| ALPHABET.iter().map(move |c| format!("{prefix}{c}")))
                .collect();
            all.extend_from_slice(&previous);
        }
        for chunk in all.chunks(1024) {
            assert_batch_round_trips(chunk.to_vec());
        }
    }

    /// Reads distinct strings back in one document each as sequence items, as
    /// mapping keys and as mapping values.
    fn assert_batch_round_trips(mut strings: Vec<String>) {
        strings.sort();
        strings.dedup();
        let mut items = String::new();
        let mut entries = String::new();
        for text in &strings {
            let scalar = text_of(text);
            assert!(!scalar.chars().any(is_escape_required), "{text:?}");
            items.push_str(&format!("- {scalar}\n"));
            entries.push_str(&format!("{scalar}: {scalar}\n"));
        }
        let sequence = Value::from(
            strings
                .iter()
                .map(|text| Value::from(text.as_str()))
                .collect::<Vec<_>>(),
        );
        let table = mapping(
            strings
                .iter()
                .map(|text| (Value::from(text.as_str()), Value::from(text.as_str()))),
        );
        for (source, expected) in [(items, sequence), (entries, table)] {
            if parse(&source, &Options::new()).ok().as_ref() != Some(&expected) {
                // Name the string at fault.
                for text in &strings {
                    assert_string_round_trips(text);
                }
                panic!("batch differs although each string reads back");
            }
        }
        // A root scalar has no indicator in front of it.
        for text in &strings {
            let source = format!("{}\n", text_of(text));
            assert_eq!(read(&source), Value::from(text.as_str()), "{text:?}");
        }
    }

    fn assert_number(number: Number, expected: &str) {
        assert_eq!(written(ScalarValue::Number(&number)), expected);
        assert_reads_back(expected, &Value::from(number));
    }

    #[test]
    fn integers() {
        let table = [
            (Number::from_i64(0), "0"),
            (Number::from_i64(7), "7"),
            (Number::from_i64(-7), "-7"),
            (Number::from_i64(i64::MAX), "9223372036854775807"),
            (Number::from_i64(i64::MIN), "-9223372036854775808"),
            (Number::from_u64(1 << 63), "9223372036854775808"),
            (Number::from_u64(u64::MAX), "18446744073709551615"),
        ];
        for (number, expected) in table {
            assert_number(number, expected);
        }
    }

    #[test]
    fn floats() {
        let table = [
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (-1.0, "-1.0"),
            (1.5, "1.5"),
            (100.0, "100.0"),
            (123.456, "123.456"),
            (-123.456, "-123.456"),
            (0.1, "0.1"),
            (0.1 + 0.2, "0.30000000000000004"),
            (1.0e-4, "0.0001"),
            // Both thresholds of the positional form.
            (1.0e-5, "0.00001"),
            (-1.25e-5, "-0.0000125"),
            (9.9e-6, "9.9e-6"),
            (1.0e-6, "1.0e-6"),
            (1.5e-6, "1.5e-6"),
            (1.0e15, "1000000000000000.0"),
            (1_234_567_890_123_456.8, "1234567890123456.8"),
            (9_999_999_999_999_998.0, "9999999999999998.0"),
            (1.0e16, "1.0e+16"),
            (-1.25e16, "-1.25e+16"),
            (1.0e100, "1.0e+100"),
            (1.0e-100, "1.0e-100"),
            (f64::MAX, "1.7976931348623157e+308"),
            (f64::MIN, "-1.7976931348623157e+308"),
            (f64::MIN_POSITIVE, "2.2250738585072014e-308"),
            (f64::from_bits(1), "5.0e-324"),
            (-f64::from_bits(1), "-5.0e-324"),
            (f64::INFINITY, ".inf"),
            (f64::NEG_INFINITY, "-.inf"),
            (f64::NAN, ".nan"),
        ];
        for (float, expected) in table {
            assert_number(Number::from_f64(float), expected);
        }
    }

    #[test]
    fn every_nan_is_written_alike() {
        let payload = f64::from_bits(f64::NAN.to_bits() | 1);
        for nan in [f64::NAN, -f64::NAN, payload] {
            let number = Number::from_f64(nan);
            assert_eq!(written(ScalarValue::Number(&number)), ".nan");
        }
        assert_eq!(read(".nan\n"), Value::from(f64::NAN));
    }

    /// Every power of ten and its neighbours, then fixed-seed bit patterns.
    #[test]
    fn floats_read_back_bit_for_bit() {
        let mut floats = Vec::new();
        for exponent in -324..=308 {
            let power: f64 = format!("1e{exponent}").parse().expect("a float");
            for bits in [
                power.to_bits().saturating_sub(1),
                power.to_bits(),
                power.to_bits() + 1,
            ] {
                floats.push(f64::from_bits(bits));
                floats.push(-f64::from_bits(bits));
            }
        }
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        for _ in 0..20_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            floats.push(f64::from_bits(state));
        }
        for chunk in floats
            .into_iter()
            .filter(|x| !x.is_nan())
            .collect::<Vec<_>>()
            .chunks(1024)
        {
            let mut source = String::new();
            for &float in chunk {
                let scalar = written(ScalarValue::Number(&Number::from_f64(float)));
                assert!(scalar.contains('.'), "{scalar}");
                source.push_str(&format!("- {scalar}\n"));
            }
            let expected: Vec<Value> = chunk.iter().map(|&x| Value::from(x)).collect();
            assert_eq!(read(&source), Value::from(expected));
        }
    }
}
