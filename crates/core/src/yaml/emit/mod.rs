//! Emitter: a [`Value`] written as new YAML text.
//!
//! `writer` walks the value and owns layout, keys and budgets; `scalar`,
//! `block` and `tag` write one scalar, literal block or tag into the output it
//! passes them. The contract is `docs/spec-emit.md`.

pub(crate) mod error;
pub(crate) mod options;
pub(crate) mod writer;

mod block;
mod scalar;
mod tag;

use crate::yaml::error::LimitKind;
use crate::yaml::value::Value;

use error::EmitError;
use options::EmitOptions;
use writer::{Slot, write_node};

/// Writes `value` as one YAML document.
///
/// The output has no `---`, no `...` and no directive. It is block style, uses
/// LF line breaks only and ends with LF. Parsing the text under the limits of
/// `options` gives `value` back; a value that cannot be written that way is an
/// error and is never altered, except that every `NaN` is written `.nan` and
/// reads back as `f64::NAN`.
///
/// # Errors
///
/// An [`EmitError`] for a value outside the emit domain (an unwritable or
/// misplaced tag, two mapping keys that are equal once `NaN` is normalised) or
/// beyond a limit of `options`. No partial output is returned.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{EmitOptions, Value, emit};
///
/// let text = emit(&Value::from("demo"), &EmitOptions::new())?;
/// assert_eq!(text, "demo\n");
/// # Ok::<(), pawells_core::yaml::EmitError>(())
/// ```
pub fn emit(value: &Value, options: &EmitOptions) -> Result<String, EmitError> {
    emit_one(value, options)
}

fn emit_one(value: &Value, options: &EmitOptions) -> Result<String, EmitError> {
    check_documents(1, options)?;
    let mut out = String::new();
    write_node(&mut out, value, Slot::Root, options, &mut 0)?;
    Ok(out)
}

/// Writes `values` as a stream of YAML documents.
///
/// The first document is written as [`emit()`] writes it; every further one
/// follows a line that holds `---` alone. An empty list gives the empty
/// string.
///
/// # Errors
///
/// As [`emit()`], for the first document at fault. The number of documents,
/// the size of the whole output and the nodes of all documents together
/// (`max_nodes`) are limited too. No partial output is
/// returned.
///
/// # Examples
///
/// ```
/// use pawells_core::yaml::{EmitOptions, Value, emit_all};
///
/// let values = [Value::from(1_i64), Value::Null];
/// let text = emit_all(&values, &EmitOptions::new())?;
/// assert_eq!(text, "1\n---\nnull\n");
/// # Ok::<(), pawells_core::yaml::EmitError>(())
/// ```
pub fn emit_all(values: &[Value], options: &EmitOptions) -> Result<String, EmitError> {
    emit_stream(values, options)
}

fn emit_stream(values: &[Value], options: &EmitOptions) -> Result<String, EmitError> {
    check_documents(values.len(), options)?;
    let mut out = String::new();
    // One node count for the stream, as `parse_all` counts (R355).
    let mut nodes = 0;
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push_str("---\n");
            if out.len() > options.limits().max_bytes() {
                return Err(EmitError::Limit(LimitKind::Bytes));
            }
        }
        write_node(&mut out, value, Slot::Root, options, &mut nodes)?;
    }
    Ok(out)
}

/// Checks the number of documents, before anything is written (R355).
const fn check_documents(count: usize, options: &EmitOptions) -> Result<(), EmitError> {
    if count > options.limits().max_documents() {
        return Err(EmitError::Limit(LimitKind::Documents));
    }
    Ok(())
}

/// Whether `c` is an escape-required character of `docs/spec-emit.md`: one that
/// no plain or single-quoted scalar holds.
///
/// These are U+0000 to U+001F (tab, LF and CR included), U+007F to U+009F,
/// U+2028, U+2029, U+FEFF, U+FFFE and U+FFFF. Plain eligibility (R347), the
/// quoted styles (R349) and literal eligibility (R350, which also admits LF and
/// tab) all use this one definition.
pub(super) const fn is_escape_required(c: char) -> bool {
    matches!(
        c,
        '\u{0}'..='\u{1F}'
            | '\u{7F}'..='\u{9F}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{FEFF}'
            | '\u{FFFE}'
            | '\u{FFFF}'
    )
}

/// End-to-end round trips (R342, R355) over the places where the modules of
/// the emitter meet.
#[cfg(test)]
mod round_trip_tests {
    use super::{EmitError, EmitOptions, LimitKind, Value, emit, emit_all};
    use crate::yaml::limits::Limits;
    use crate::yaml::options::Options;
    use crate::yaml::stream::{parse, parse_all};
    use crate::yaml::value::{Mapping, Tag, Tagged};

    fn text(value: impl Into<String>) -> Value {
        Value::String(value.into())
    }

    fn int(value: i64) -> Value {
        Value::from(value)
    }

    fn seq(items: impl IntoIterator<Item = Value>) -> Value {
        Value::Sequence(items.into_iter().collect())
    }

    /// A mapping of exactly these entries: no key replaces another.
    fn map<const N: usize>(entries: [(Value, Value); N]) -> Value {
        let mapping: Mapping = entries.into_iter().collect();
        assert_eq!(mapping.len(), N);
        Value::Mapping(mapping)
    }

    fn tagged(tag: &str, value: Value) -> Value {
        Value::from(Tagged::new(Tag::new(tag), value))
    }

    /// A short name of a case: its group and its number in the group.
    type Case = (String, Value);

    fn numbered(group: &str, values: Vec<Value>) -> impl Iterator<Item = Case> {
        values
            .into_iter()
            .enumerate()
            .map(move |(index, value)| (format!("{group}{index}"), value))
    }

    /// `value` at the root and as a mapping value, an item, an explicit key
    /// and an explicit value, each followed by a sibling where one can be. A
    /// short scalar in the key position is an implicit key.
    fn positions(value: &Value) -> Vec<Value> {
        let v = || value.clone();
        vec![
            v(),
            map([(text("k"), v()), (text("after"), int(1))]),
            seq([v(), text("after")]),
            map([(v(), int(1)), (text("after"), int(2))]),
            map([(seq([]), v()), (text("after"), int(2))]),
        ]
    }

    fn everywhere(values: &[Value]) -> Vec<Value> {
        values.iter().flat_map(positions).collect()
    }

    fn tagged_first_keys() -> Vec<Value> {
        let tags = [
            "!t",
            "!a:",
            "!#",
            "!?",
            "tag:yaml.org,2002:x",
            "tag:example.com,2000:a",
        ];
        let mut values = Vec::new();
        for tag in tags {
            // The tag on the first key, on the mapping and on a later key.
            for (outer, first, second) in [("!m", tag, "!u"), (tag, "!t", "!u"), ("!m", "!t", tag)]
            {
                values.push(tagged(
                    outer,
                    map([
                        (tagged(first, text("a")), int(1)),
                        (tagged(second, text("b")), int(2)),
                    ]),
                ));
            }
            values.push(tagged(
                "!m",
                map([(tagged(tag, text("")), int(1)), (text("b"), int(2))]),
            ));
        }
        values
    }

    fn explicit_first_entries() -> Vec<Value> {
        vec![
            tagged("!m", map([(seq([]), int(1))])),
            tagged("!m", map([(seq([]), int(1)), (text("b"), int(2))])),
            tagged(
                "!m",
                map([(
                    tagged("!s", seq([text("a")])),
                    tagged("!u", map([(text("b"), text("c\nd"))])),
                )]),
            ),
            tagged(
                "!m",
                map([
                    (text("k".repeat(1025)), seq([int(1), int(2)])),
                    (text("b"), int(2)),
                ]),
            ),
        ]
    }

    fn keep_chomping() -> Vec<Value> {
        let kept = || map([(seq([text("a\n\n")]), text("b\n\n"))]);
        vec![
            kept(),
            seq([seq([kept(), text("z")]), text("w")]),
            // The last value inside a nested mapping key.
            map([
                (
                    map([(text("x"), map([(text("y"), text("a\n\n"))]))]),
                    text("v"),
                ),
                (text("after"), int(1)),
            ]),
            map([(map([(text("x"), text("a\n\n"))]), seq([text("b\n\n\n")]))]),
            text("a\n\n"),
            text("\n\n---\n\n"),
            text("...\n\n\n"),
            text("a\n\tb\n"),
            tagged("!t", text("a\n\n")),
            tagged("!t", seq([text("a\n\n")])),
        ]
    }

    /// Tagged and quoted keys on both sides of 1024 characters, each with its
    /// written length.
    fn long_key_forms() -> Vec<(Value, usize)> {
        let astral = |chars: usize| "\u{1F600}".repeat(chars);
        // `!t`, a space and the plain text.
        let plain = |len: usize| (tagged("!t", text(astral(len - 3))), len);
        // The quotes, and each of the ten quotes inside written twice.
        let single = |len: usize| {
            let content = "'".repeat(10) + &astral(len - 22);
            (text(content), len)
        };
        // The quotes and 100 times `\"\\\n\x01`, ten characters.
        let double = |len: usize| {
            let content = "\"\\\n\u{1}".repeat(100) + &astral(len - 1002);
            (text(content), len)
        };
        let tagged_double = |len: usize| {
            let (key, _) = double(len - 3);
            (tagged("!t", key), len)
        };
        [1024, 1025]
            .into_iter()
            .flat_map(|len| [plain(len), single(len), double(len), tagged_double(len)])
            .collect()
    }

    fn long_keys() -> Vec<Value> {
        long_key_forms()
            .into_iter()
            .map(|(key, _)| seq([seq([map([(key, int(1)), (text("next"), int(2))])])]))
            .collect()
    }

    fn long_non_keys() -> Vec<Value> {
        let x = || text("x".repeat(5000));
        vec![
            seq([
                x(),
                map([(text("k"), text("y".repeat(5000))), (text("j"), int(1))]),
            ]),
            map([(seq([int(1)]), text("y".repeat(2000))), (text("b"), int(2))]),
            x(),
        ]
    }

    fn odd_tags_and_merge_strings() -> Vec<Value> {
        let merged = || map([(text("a"), int(1))]);
        let mut values: Vec<Value> = [
            // Local tags that look like other forms.
            "!tag:yaml.org,2002:str",
            "!!str",
            "!<x>",
            // `!!` forms that are not the core tags.
            "tag:yaml.org,2002:str2",
            "tag:yaml.org,2002:str ",
            "tag:yaml.org,2002:%73tr",
            "tag:yaml.org,2002:!str",
            "tag:yaml.org,2002:merge",
            // Verbatim: the escape is kept as it is.
            "x:%41",
        ]
        .into_iter()
        .flat_map(|tag| {
            [
                tagged(tag, seq([])),
                tagged(tag, text("a")),
                map([(tagged(tag, text("k")), int(1))]),
                tagged(tag, merged()),
            ]
        })
        .collect();
        values.push(text("<<"));
        values.push(map([(text("<<"), merged()), (text("b"), int(2))]));
        for tag in [
            "!t",
            "tag:yaml.org,2002:merge",
            "tag:yaml.org,2002:x",
            "x:y",
        ] {
            values.push(map([
                (tagged(tag, text("<<")), merged()),
                (text("b"), int(2)),
            ]));
        }
        values
    }

    /// The values of the groups a to e, those of a to c in every position.
    fn layout_cases() -> Vec<Case> {
        numbered("a", everywhere(&tagged_first_keys()))
            .chain(numbered("b", everywhere(&explicit_first_entries())))
            .chain(numbered("c", everywhere(&keep_chomping())))
            .chain(numbered("d", long_keys()))
            .chain(numbered("e", long_non_keys()))
            .collect()
    }

    fn every_options() -> impl Iterator<Item = EmitOptions> {
        (2..=8).flat_map(|indent| {
            [true, false].map(|blocks| {
                EmitOptions::new()
                    .with_indent(indent)
                    .with_block_scalars(blocks)
            })
        })
    }

    fn readers(limits: Limits) -> [Options; 2] {
        [true, false].map(|merge| Options::new().with_limits(limits).with_merge_keys(merge))
    }

    /// What goes wrong when `values` are emitted and read back, if anything.
    fn stream_fault(values: &[Value], options: &EmitOptions) -> Option<String> {
        let out = match emit_all(values, options) {
            Ok(out) => out,
            Err(error) => return Some(format!("emit_all: {error:?}")),
        };
        readers(*options.limits())
            .iter()
            .find_map(|reader| match parse_all(&out, reader) {
                Ok(back) if back == values => None,
                Ok(_) => Some(format!("stream reads back differently: {out:?}")),
                Err(error) => Some(format!("stream does not parse: {error}: {out:?}")),
            })
    }

    fn single_fault(value: &Value, options: &EmitOptions) -> Option<String> {
        let out = match emit(value, options) {
            Ok(out) => out,
            Err(error) => return Some(format!("emit: {error:?}")),
        };
        readers(*options.limits())
            .iter()
            .find_map(|reader| match parse(&out, reader) {
                // `Value` equality ignores the order of mapping entries; the
                // bytes written for the result do not.
                Ok(back) if back == *value && emit(&back, options).as_ref() == Ok(&out) => None,
                Ok(_) => Some(format!("reads back differently: {out:?}")),
                Err(error) => Some(format!("does not parse: {error}: {out:?}")),
            })
    }

    /// The first fault of every case, alone, as the second document and in
    /// front of another one.
    fn assert_round_trips(cases: &[Case]) {
        let faults: Vec<String> = cases
            .iter()
            .filter_map(|(name, value)| {
                every_options().find_map(|options| {
                    let twice = [value.clone(), value.clone()];
                    let followed = [value.clone(), text("second")];
                    single_fault(value, &options)
                        .or_else(|| stream_fault(&twice, &options))
                        .or_else(|| stream_fault(&followed, &options))
                        .map(|fault| {
                            format!(
                                "{name}, indent {}, blocks {}: {fault:.600}",
                                options.indent(),
                                options.block_scalars()
                            )
                        })
                })
            })
            .collect();
        assert!(
            faults.is_empty(),
            "{} faults:\n{}",
            faults.len(),
            faults.join("\n")
        );
    }

    #[test]
    fn tagged_mappings_with_a_tagged_first_key() {
        assert_round_trips(&numbered("a", everywhere(&tagged_first_keys())).collect::<Vec<_>>());
    }

    #[test]
    fn tagged_mappings_with_an_explicit_first_entry() {
        assert_round_trips(
            &numbered("b", everywhere(&explicit_first_entries())).collect::<Vec<_>>(),
        );
    }

    #[test]
    fn keep_chomping_next_to_indicators() {
        assert_round_trips(&numbered("c", everywhere(&keep_chomping())).collect::<Vec<_>>());
    }

    #[test]
    fn keys_around_the_implicit_length() {
        // The lengths are what they claim to be.
        for (key, len) in long_key_forms() {
            let out = emit(&map([(key, int(1))]), &EmitOptions::new()).expect("emitted");
            let explicit = len > 1024;
            let frame = if explicit { "? \n: 1\n" } else { ": 1\n" };
            assert_eq!(out.starts_with("? "), explicit);
            assert_eq!(out.chars().count(), len + frame.len());
        }
        assert_round_trips(&numbered("d", long_keys()).collect::<Vec<_>>());
    }

    #[test]
    fn long_scalars_that_are_not_keys() {
        assert_round_trips(&numbered("e", long_non_keys()).collect::<Vec<_>>());
    }

    #[test]
    fn odd_tags_and_merge_key_strings() {
        assert_round_trips(
            &numbered("g", everywhere(&odd_tags_and_merge_strings())).collect::<Vec<_>>(),
        );
    }

    /// A limit under test: how to set it and the error below its boundary.
    type Bound = (fn(Limits, usize) -> Limits, usize, LimitKind);

    /// For each limit alone, the smallest value that `emit` accepts also reads
    /// the text back.
    #[test]
    fn limits_that_emit_accepts_also_parse() {
        let bounds: [Bound; 4] = [
            (
                Limits::with_max_depth,
                Limits::DEFAULT_MAX_DEPTH,
                LimitKind::Depth,
            ),
            (
                Limits::with_max_nodes,
                Limits::DEFAULT_MAX_NODES,
                LimitKind::Nodes,
            ),
            (
                Limits::with_max_scalar_bytes,
                Limits::DEFAULT_MAX_SCALAR_BYTES,
                LimitKind::ScalarBytes,
            ),
            (
                Limits::with_max_bytes,
                Limits::DEFAULT_MAX_BYTES,
                LimitKind::Bytes,
            ),
        ];
        let extra = vec![
            map([(seq([]), map([(map([]), seq([]))]))]),
            text("a\n".to_owned() + &"\n".repeat(100)),
            text("\n".repeat(50) + "a\nb"),
        ];
        let cases = layout_cases().into_iter().chain(numbered("f", extra));
        let mut faults = Vec::new();
        for (name, value) in cases {
            for options in every_options().filter(|o| o.indent() == 2 || o.indent() == 8) {
                for (set, default, kind) in bounds {
                    let under = |n| options.with_limits(set(Limits::new(), n));
                    // `low - 1` is refused or `low` is 0; `high` is accepted.
                    let (mut low, mut high) = (0, default);
                    while low < high {
                        let middle = low + (high - low) / 2;
                        match emit(&value, &under(middle)) {
                            Ok(_) => high = middle,
                            Err(EmitError::Limit(found)) if found == kind => low = middle + 1,
                            Err(error) => panic!("{name}, {kind:?} {middle}: {error:?}"),
                        }
                    }
                    if let Some(fault) = single_fault(&value, &under(low)) {
                        faults.push(format!(
                            "{name}, indent {}, blocks {}, {kind:?} = {low}: {fault:.600}",
                            options.indent(),
                            options.block_scalars()
                        ));
                    }
                }
            }
        }
        assert!(
            faults.is_empty(),
            "{} faults:\n{}",
            faults.len(),
            faults
                .iter()
                .take(40)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{EmitError, EmitOptions, LimitKind, Value, emit, emit_all, is_escape_required};
    use crate::yaml::limits::Limits;

    // Empty collections and tagged scalars are the values here: documents and
    // their budgets need no written scalar and no written tag.

    fn empty() -> Value {
        Value::Sequence(Vec::new())
    }

    /// `depth` sequences around nothing.
    fn nested(depth: usize) -> Value {
        (1..depth).fold(empty(), |inner, _| Value::Sequence(vec![inner]))
    }

    /// A value that is refused when it is examined.
    fn faulty() -> Value {
        Value::from(crate::yaml::value::Tagged::new(
            crate::yaml::value::Tag::new("!x"),
            Value::Null,
        ))
    }

    fn limited(limits: Limits) -> EmitOptions {
        EmitOptions::new().with_limits(limits)
    }

    #[test]
    fn documents_are_separated_by_a_marker_line() {
        let options = EmitOptions::new();
        assert_eq!(emit_all(&[], &options).as_deref(), Ok(""));
        assert_eq!(emit_all(&[empty()], &options).as_deref(), Ok("[]\n"));
        assert_eq!(
            emit_all(&[nested(2), empty(), nested(2)], &options).as_deref(),
            Ok("- []\n---\n[]\n---\n- []\n")
        );
    }

    #[test]
    fn document_limit_is_checked_before_writing() {
        let none = limited(Limits::new().with_max_documents(0));
        assert_eq!(emit_all(&[], &none).as_deref(), Ok(""));
        let over = Err(EmitError::Limit(LimitKind::Documents));
        assert_eq!(emit(&empty(), &none), over);
        assert_eq!(emit(&faulty(), &none), over);
        assert_eq!(emit_all(&[faulty()], &none), over);

        let one = limited(Limits::new().with_max_documents(1));
        assert_eq!(emit(&empty(), &one).as_deref(), Ok("[]\n"));
        assert_eq!(emit_all(&[empty()], &one).as_deref(), Ok("[]\n"));
        assert_eq!(emit_all(&[faulty(), empty()], &one), over);

        let two = limited(Limits::new().with_max_documents(2));
        assert!(emit_all(&[empty(), empty()], &two).is_ok());
        assert_eq!(emit_all(&[empty(), empty(), empty()], &two), over);
    }

    #[test]
    fn byte_limit_covers_all_documents() {
        let values = [empty(), empty()];
        let at = limited(Limits::new().with_max_bytes(10));
        assert_eq!(emit_all(&values, &at).as_deref(), Ok("[]\n---\n[]\n"));
        let past = limited(Limits::new().with_max_bytes(9));
        assert_eq!(
            emit_all(&values, &past),
            Err(EmitError::Limit(LimitKind::Bytes))
        );
    }

    #[test]
    fn separator_is_checked_before_the_next_value() {
        let values = [empty(), faulty()];
        // The marker line ends at byte 7.
        assert_eq!(
            emit_all(&values, &limited(Limits::new().with_max_bytes(6))),
            Err(EmitError::Limit(LimitKind::Bytes))
        );
        assert_eq!(
            emit_all(&values, &limited(Limits::new().with_max_bytes(7))),
            Err(EmitError::TaggedScalar)
        );
    }

    #[test]
    fn the_node_limit_spans_the_stream_and_the_depth_limit_each_document() {
        let options = limited(Limits::new().with_max_nodes(4).with_max_depth(2));
        assert!(emit_all(&[nested(2), nested(2)], &options).is_ok());
        assert_eq!(
            emit_all(&[nested(2), nested(2), nested(1)], &options),
            Err(EmitError::Limit(LimitKind::Nodes))
        );
        let deep = limited(Limits::new().with_max_depth(2));
        assert!(emit_all(&[nested(2), nested(2), nested(2)], &deep).is_ok());
        assert_eq!(
            emit_all(&[nested(2), nested(3)], &deep),
            Err(EmitError::Limit(LimitKind::Depth))
        );
    }

    #[test]
    fn first_document_at_fault_wins() {
        assert_eq!(
            emit_all(&[faulty(), nested(65)], &EmitOptions::new()),
            Err(EmitError::TaggedScalar)
        );
        assert_eq!(
            emit_all(&[nested(65), faulty()], &EmitOptions::new()),
            Err(EmitError::Limit(LimitKind::Depth))
        );
    }

    #[test]
    fn escape_required_set_is_exact() {
        let ranges = [
            (0x0000, 0x001F),
            (0x007F, 0x009F),
            (0x2028, 0x2029),
            (0xFEFF, 0xFEFF),
            (0xFFFE, 0xFFFF),
        ];
        for c in '\0'..=char::MAX {
            let code = u32::from(c);
            let expected = ranges
                .iter()
                .any(|&(low, high)| (low..=high).contains(&code));
            assert_eq!(is_escape_required(c), expected, "U+{code:04X}");
        }
    }
}
