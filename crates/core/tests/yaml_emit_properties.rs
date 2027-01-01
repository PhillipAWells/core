//! Fixed-seed properties of the emitter (R342 to R346, R353 to R357 and R361
//! of `docs/spec-emit.md`), over the values of `common::gen_value`.
//!
//! The oracle is this crate's own parser, and the parts of the contract that
//! `gen_value` states on its own. A failure message identifies what failed,
//! usually by the number of the case in its seeded run, and may show generated
//! content: values through `dump`, and emitted text, strings and tags as they
//! are. All of it is generated, so none of it is secret.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "yaml/mod.rs"]
mod common;

use std::collections::BTreeSet;

use common::dump::dump;
use common::gen_value::{self as r#gen, Counts, tagged};
use common::splitmix::Rng;
use pawells_core::yaml::{
    DuplicateKeys, EmitError, EmitOptions, LimitKind, Limits, Mapping, NodeKind, NodeRef, Number,
    Options, Stream, TokenKind, Value, emit, emit_all, parse, parse_all,
};

const SEED: u64 = 0xE317_7E12_0A11_5EED;

/// The characters R343 to R350 never let through unescaped, LF and tab apart.
fn is_escape_required(c: char) -> bool {
    matches!(
        c,
        '\0'..='\u{1F}' | '\u{7F}'..='\u{9F}' | '\u{2028}' | '\u{2029}' | '\u{FEFF}'
            | '\u{FFFE}' | '\u{FFFF}'
    )
}

/// Block scalars on and off, each with indent 2 and 8.
fn every_options() -> [EmitOptions; 4] {
    [(2, true), (2, false), (8, true), (8, false)].map(|(indent, blocks)| {
        EmitOptions::new()
            .with_indent(indent)
            .with_block_scalars(blocks)
    })
}

/// Merge keys on and off under both duplicate-key policies (R342).
fn every_reader(limits: Limits) -> [Options; 4] {
    [
        (true, DuplicateKeys::Error),
        (true, DuplicateKeys::LastWins),
        (false, DuplicateKeys::Error),
        (false, DuplicateKeys::LastWins),
    ]
    .map(|(merge, duplicates)| {
        Options::new()
            .with_limits(limits)
            .with_merge_keys(merge)
            .with_duplicate_keys(duplicates)
    })
}

fn short(text: &str) -> String {
    text.chars().take(600).collect()
}

fn describe(value: &Value, options: &EmitOptions) -> String {
    format!(
        "indent {}, blocks {}, value {}",
        options.indent(),
        options.block_scalars(),
        short(&dump(value))
    )
}

/// R344 and R354 on written text: LF line breaks only, a final LF, no
/// trailing blank, no byte order mark and no raw escape-required character.
fn shape_fault(text: &str) -> Option<&'static str> {
    if !text.ends_with('\n') {
        return Some("no final LF");
    }
    if text
        .chars()
        .any(|c| !matches!(c, '\n' | '\t') && is_escape_required(c))
    {
        return Some("a raw escape-required character");
    }
    if text.split('\n').any(|line| line.ends_with([' ', '\t'])) {
        return Some("a line ends with a blank");
    }
    None
}

/// What is wrong with the text of one in-domain value, if anything: it must
/// be accepted, be well shaped, read back as the value under every reader and
/// be written again byte for byte, from the value and from what was read.
fn round_trip_fault(value: &Value, options: &EmitOptions) -> Option<String> {
    let text = match emit(value, options) {
        Ok(text) => text,
        Err(error) => return Some(format!("emit failed: {error}")),
    };
    if emit(value, options).as_ref() != Ok(&text) {
        return Some("emit is not deterministic".to_owned());
    }
    if let Some(fault) = shape_fault(&text) {
        return Some(format!("{fault}: {:?}", short(&text)));
    }
    if text
        .split('\n')
        .any(|line| line.starts_with("---") || line.starts_with("..."))
    {
        return Some(format!("a marker in one document: {:?}", short(&text)));
    }
    let wanted = r#gen::normalised(value);
    for reader in every_reader(*options.limits()) {
        let back = match parse(&text, &reader) {
            Ok(back) => back,
            Err(error) => return Some(format!("parse: {error}: {:?}", short(&text))),
        };
        if back != wanted {
            return Some(format!(
                "read back {} from {:?}",
                short(&dump(&back)),
                short(&text)
            ));
        }
        // `Value` equality ignores the order of mapping entries; the bytes do
        // not.
        if emit(&back, options).as_ref() != Ok(&text) {
            return Some(format!("emit(parse(emit(v))) differs: {:?}", short(&text)));
        }
    }
    None
}

#[track_caller]
fn assert_no_faults(faults: &[String]) {
    assert!(
        faults.is_empty(),
        "{} faults, the first ones:\n{}",
        faults.len(),
        faults
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The faults of `cases` under the four option sets, one per case at most.
fn faults_of(cases: impl IntoIterator<Item = Value>) -> Vec<String> {
    cases
        .into_iter()
        .enumerate()
        .filter_map(|(case, value)| {
            every_options().iter().find_map(|options| {
                round_trip_fault(&value, options)
                    .map(|fault| format!("case {case}: {fault}; {}", describe(&value, options)))
            })
        })
        .collect()
}

#[test]
fn generated_values_round_trip() {
    let mut rng = Rng::new(SEED);
    let faults = faults_of((0..3000).map(|_| r#gen::document(&mut rng)));
    assert_no_faults(&faults);
}

/// `node` as the root, a mapping value, an item, a key, a value and an item
/// inside a complex key, and an explicit value, with siblings after it.
fn positions(node: &Value) -> Vec<Value> {
    let n = || node.clone();
    let after = || Value::from("after");
    let map = |entries: Vec<(Value, Value)>| Value::Mapping(r#gen::distinct_mapping(entries));
    vec![
        n(),
        map(vec![(Value::from("k"), n()), (after(), Value::from(1_i64))]),
        Value::Sequence(vec![n(), after()]),
        map(vec![(n(), Value::from(1_i64)), (after(), n())]),
        map(vec![
            (Value::Sequence(vec![n(), after()]), n()),
            (after(), Value::Null),
        ]),
        map(vec![(
            map(vec![(n(), n()), (after(), n())]),
            map(vec![(n(), after())]),
        )]),
        Value::Sequence(vec![
            Value::Sequence(vec![map(vec![(Value::Sequence(Vec::new()), n())]), after()]),
            n(),
        ]),
        tagged(
            "!outer",
            map(vec![(n(), tagged("!inner", Value::Sequence(vec![n()])))]),
        ),
    ]
}

#[test]
fn hostile_strings_round_trip_in_every_position() {
    let mut rng = Rng::new(SEED ^ 1);
    let mut faults = Vec::new();
    for _ in 0..700 {
        let text = Value::String(r#gen::string(&mut rng));
        let node = if rng.chance(4) {
            tagged(r#gen::writable_tag(&mut rng), text)
        } else {
            text
        };
        faults.extend(faults_of(positions(&node)));
    }
    assert_no_faults(&faults);
}

#[test]
fn arbitrary_characters_round_trip_alone_and_between_others() {
    let mut faults = Vec::new();
    // Every character of the ranges the writer treats specially.
    let ranges = [
        0x00..=0xA0_u32,
        0x2020..=0x2030,
        0xD7F0..=0xD7FF,
        0xE000..=0xE001,
        0xFEFE..=0xFF00,
        0xFFF0..=0x1_0001,
        0x10_FFFE..=0x10_FFFF,
    ];
    for c in ranges.into_iter().flatten().filter_map(char::from_u32) {
        let forms = [
            format!("{c}"),
            format!("{c}a"),
            format!("a{c}"),
            format!("a{c}b"),
            format!("a {c}"),
            format!("{c} a"),
            format!("a\n{c}b"),
            format!("{c}\nb"),
            format!("a{c}\n"),
            format!("a\n{c}\n\n"),
        ];
        faults.extend(faults_of(forms.into_iter().map(|form| {
            let key = Value::from(form.clone());
            Value::Mapping(Mapping::from_iter([(key, Value::from(form))]))
        })));
    }
    assert_no_faults(&faults);
}

#[test]
fn short_strings_over_the_syntax_alphabet_round_trip() {
    // Every string of up to three of these: the neighbourhoods where plain,
    // quoted and block forms are decided.
    let alphabet = [
        "a", "1", ".", "+", "-", "?", ":", " ", "#", "'", "\"", "\\", "\n", "\t", "e", "<", "=",
        "~", "!", "&", "*", "|", ">", "%", "[", "]", "{", "}", ",", "@", "`",
    ];
    let mut strings = vec![String::new()];
    let mut layer = vec![String::new()];
    for _ in 0..3 {
        layer = layer
            .iter()
            .flat_map(|prefix| alphabet.iter().map(move |c| format!("{prefix}{c}")))
            .collect();
        strings.extend(layer.iter().cloned());
    }
    let options = [
        EmitOptions::new(),
        EmitOptions::new().with_block_scalars(false),
    ];
    let mut faults = Vec::new();
    for chunk in strings.chunks(500) {
        // Each string as a value and as a key of one entry.
        let items = chunk
            .iter()
            .map(|text| {
                let value = Value::from(text.as_str());
                Value::Mapping(Mapping::from_iter([(value.clone(), value)]))
            })
            .collect();
        let value = Value::Sequence(items);
        for options in &options {
            if round_trip_fault(&value, options).is_some() {
                // Narrow the chunk down to the strings at fault.
                faults.extend(chunk.iter().filter_map(|text| {
                    let value = Value::from(text.as_str());
                    let one = Value::Mapping(Mapping::from_iter([(value.clone(), value)]));
                    round_trip_fault(&one, options).map(|fault| format!("{text:?}: {fault}"))
                }));
            }
        }
    }
    assert_no_faults(&faults);
}

#[test]
fn floats_round_trip_bit_for_bit() {
    let mut rng = Rng::new(SEED ^ 2);
    let mut floats: Vec<f64> = (0..20_000).map(|_| r#gen::float(&mut rng)).collect();
    // Both sides of every power of ten the notation of R351 can meet.
    for exponent in -324..=308 {
        let power: f64 = format!("1e{exponent}").parse().expect("a float");
        for bits in [
            power.to_bits().saturating_sub(1),
            power.to_bits(),
            power.to_bits() + 1,
        ] {
            let x = f64::from_bits(bits);
            floats.extend([x, -x]);
        }
    }
    let options = EmitOptions::new();
    let mut faults = Vec::new();
    for x in floats {
        let value = Value::from(x);
        if let Some(fault) = round_trip_fault(&value, &options) {
            faults.push(format!("{:#018x}: {fault}", x.to_bits()));
            continue;
        }
        let text = emit(&value, &options).expect("checked above");
        let line = text.trim_end_matches('\n');
        if x.is_finite() && !line.contains('.') {
            faults.push(format!("a finite float without a point: {line}"));
        }
        // `Value` equality is `total_cmp`, so the sign of zero is covered.
        if x.is_nan() && line != ".nan" {
            faults.push(format!("a NaN written {line}"));
        }
    }
    assert_no_faults(&faults);
}

/// What the generator must reach for the round trips to mean something.
#[derive(Default)]
struct Coverage(BTreeSet<&'static str>);

impl Coverage {
    const WANTED: [&'static str; 17] = [
        "null",
        "bool",
        "signed",
        "unsigned above i64",
        "finite float",
        "negative zero",
        "infinity",
        "canonical NaN",
        "stray NaN",
        "empty collection",
        "collection key",
        "tagged key",
        "tagged collection",
        "tagged string",
        "key over 1024 characters",
        "key of 1000 to 1024 characters",
        "multi-line string",
    ];

    fn node(&mut self, value: &Value, is_key: bool) {
        match value {
            Value::Null => drop(self.0.insert("null")),
            Value::Bool(_) => drop(self.0.insert("bool")),
            Value::Number(n) => {
                let name = match n.as_f64() {
                    None if n.as_i64().is_some() => "signed",
                    None => "unsigned above i64",
                    Some(x) if x.is_infinite() => "infinity",
                    Some(x) if x.to_bits() == f64::NAN.to_bits() => "canonical NaN",
                    Some(x) if x.is_nan() => "stray NaN",
                    Some(x) if x == 0.0 && x.is_sign_negative() => "negative zero",
                    Some(_) => "finite float",
                };
                self.0.insert(name);
            }
            Value::String(text) => {
                if text.contains('\n') {
                    self.0.insert("multi-line string");
                }
                let chars = text.chars().count();
                if is_key && chars > 1024 {
                    self.0.insert("key over 1024 characters");
                } else if is_key && chars >= 1000 {
                    self.0.insert("key of 1000 to 1024 characters");
                }
            }
            Value::Sequence(items) => {
                if is_key {
                    self.0.insert("collection key");
                }
                if items.is_empty() {
                    self.0.insert("empty collection");
                }
                for item in items {
                    self.node(item, false);
                }
            }
            Value::Mapping(map) => {
                if is_key {
                    self.0.insert("collection key");
                }
                if map.is_empty() {
                    self.0.insert("empty collection");
                }
                for (key, entry) in map.iter() {
                    self.node(key, true);
                    self.node(entry, false);
                }
            }
            Value::Tagged(t) => {
                if is_key {
                    self.0.insert("tagged key");
                }
                self.0.insert(match t.value() {
                    Value::String(_) => "tagged string",
                    _ => "tagged collection",
                });
                self.node(t.value(), is_key);
            }
        }
    }
}

/// The written forms the coverage test counts.
const FORMS: [&str; 5] = [
    "literal block",
    "explicit entry",
    "double quotes",
    "single quotes",
    "verbatim tag",
];

/// Which of [`FORMS`] `text` uses, judged by the tokens of its syntax tree and
/// not by its characters: what a string holds is part of one scalar token, so
/// it cannot stand for a form. A literal block counts when it strips or keeps
/// its final breaks.
fn written_forms(text: &str) -> BTreeSet<&'static str> {
    let [literal, explicit, double, single, verbatim] = FORMS;
    let stream = Stream::parse(text, &Options::new()).expect("parses");
    let mut stack: Vec<NodeRef<'_>> = stream
        .documents()
        .filter_map(|document| document.root())
        .collect();
    let mut forms = BTreeSet::new();
    while let Some(node) = stack.pop() {
        for token in node.tokens() {
            let written = token.text();
            let form = match token.kind() {
                TokenKind::BlockScalarHeader
                    if written.starts_with("|-") || written.starts_with("|+") =>
                {
                    literal
                }
                TokenKind::KeyIndicator => explicit,
                TokenKind::DoubleQuoted => double,
                TokenKind::SingleQuoted => single,
                TokenKind::Tag if written.starts_with("!<") => verbatim,
                _ => continue,
            };
            forms.insert(form);
        }
        stack.extend(node.properties());
        stack.extend(node.children());
    }
    forms
}

#[test]
fn only_syntax_counts_as_a_written_form() {
    // Plain strings that spell every form.
    let spelled = ["a ? b", "a \"b\" c", "a 'b' c", "a !<x> y", "a |-", "a |+"];
    let value = Value::Sequence(spelled.into_iter().map(Value::from).collect());
    let text = emit(&value, &EmitOptions::new()).expect("in the domain");
    for mark in ["? ", "\"", "'", "!<", "|-\n", "|+\n"] {
        assert!(text.contains(mark), "{mark:?} is not in {text:?}");
    }
    assert_eq!(written_forms(&text), BTreeSet::new(), "{text:?}");

    // One value per form, in the order of `FORMS`.
    let used = [
        Value::from("a\nb"),
        Value::Mapping(Mapping::from_iter([(
            Value::Sequence(Vec::new()),
            Value::Null,
        )])),
        Value::from("a\tb"),
        Value::from(""),
        tagged("x", Value::from("v")),
    ];
    for (value, form) in used.into_iter().zip(FORMS) {
        // As a mapping value, so that the walk has to descend.
        let value = Value::Mapping(Mapping::from_iter([(Value::from("k"), value)]));
        let text = emit(&value, &EmitOptions::new()).expect("in the domain");
        assert_eq!(written_forms(&text), BTreeSet::from([form]), "{text:?}");
    }
}

#[test]
fn the_generator_reaches_every_feature() {
    // The seed and count of `generated_values_round_trip`.
    let mut rng = Rng::new(SEED);
    let mut coverage = Coverage::default();
    // The outputs that use each of `FORMS`.
    let mut counts = [0_usize; FORMS.len()];
    for _ in 0..3000 {
        let value = r#gen::document(&mut rng);
        coverage.node(&value, false);
        let text = emit(&value, &EmitOptions::new()).expect("in the domain");
        let forms = written_forms(&text);
        for (count, form) in counts.iter_mut().zip(FORMS) {
            *count += usize::from(forms.contains(form));
        }
    }
    let missing: Vec<&str> = Coverage::WANTED
        .into_iter()
        .filter(|name| !coverage.0.contains(name))
        .collect();
    assert!(missing.is_empty(), "never generated: {missing:?}");
    for (name, count) in FORMS.into_iter().zip(counts) {
        assert!(count >= 20, "{name} in only {count} outputs");
    }
}

#[test]
fn generated_streams_round_trip_and_concatenate() {
    let mut rng = Rng::new(SEED ^ 3);
    for case in 0..600 {
        let values: Vec<Value> = (0..rng.below(5))
            .map(|_| r#gen::document(&mut rng))
            .collect();
        let wanted: Vec<Value> = values.iter().map(r#gen::normalised).collect();
        for options in every_options() {
            let text = emit_all(&values, &options).expect("in the domain");
            assert!(
                emit_all(&values, &options).as_ref() == Ok(&text),
                "case {case}: not deterministic"
            );
            let parts: Vec<String> = values
                .iter()
                .map(|value| emit(value, &options).expect("in the domain"))
                .collect();
            assert_eq!(text, parts.join("---\n"), "case {case}");
            if values.is_empty() {
                assert_eq!(text, "", "case {case}");
            } else {
                assert_eq!(shape_fault(&text), None, "case {case}");
            }
            let markers = text
                .split('\n')
                .filter(|line| line.starts_with("---") || line.starts_with("..."))
                .collect::<Vec<_>>();
            assert_eq!(
                markers,
                vec!["---"; values.len().saturating_sub(1)],
                "case {case}"
            );
            for reader in every_reader(Limits::new()) {
                let back = parse_all(&text, &reader)
                    .unwrap_or_else(|error| panic!("case {case}: {error}: {:?}", short(&text)));
                assert!(back == wanted, "case {case}: {:?}", short(&text));
                assert!(
                    emit_all(&back, &options).as_ref() == Ok(&text),
                    "case {case}: emitting the parsed stream gives other bytes"
                );
            }
        }
    }
}

/// R354: no anchor, alias, comment or byte order mark below `node`.
fn forbidden_syntax(node: NodeRef<'_>) -> Option<&'static str> {
    let mut stack = vec![node];
    while let Some(node) = stack.pop() {
        if node.kind() == NodeKind::Alias {
            return Some("alias");
        }
        for token in node.tokens() {
            match token.kind() {
                TokenKind::Anchor => return Some("anchor"),
                TokenKind::Alias => return Some("alias"),
                TokenKind::Comment => return Some("comment"),
                TokenKind::ByteOrderMark => return Some("byte order mark"),
                TokenKind::Directive => return Some("directive"),
                _ => {}
            }
        }
        stack.extend(node.properties());
        stack.extend(node.children());
    }
    None
}

#[test]
fn equal_subtrees_are_written_in_full_without_anchors_or_comments() {
    let mut rng = Rng::new(SEED ^ 4);
    for case in 0..400 {
        let shared = r#gen::document(&mut rng);
        let value = Value::Sequence(vec![shared.clone(), shared]);
        let text = emit(&value, &EmitOptions::new()).expect("in the domain");
        let stream = Stream::parse(&text, &Options::new()).expect("parses");
        for document in stream.documents() {
            assert_eq!(document.directives().count(), 0, "case {case}");
            let root = document.root().expect("a root");
            assert_eq!(forbidden_syntax(root), None, "case {case}");
        }
    }
}

/// A value outside the domain with the error it must give.
fn fault(rng: &mut Rng) -> (Value, EmitError) {
    let inner = |rng: &mut Rng| match rng.below(3) {
        0 => Value::from(r#gen::string(rng)),
        1 => Value::Sequence(vec![r#gen::value(rng, 1)]),
        _ => Value::Mapping(Mapping::new()),
    };
    match rng.below(4) {
        0 => {
            let value = inner(rng);
            (
                tagged(r#gen::unwritable_tag(rng), value),
                EmitError::UnsupportedTag,
            )
        }
        1 => {
            let scalar = match rng.below(3) {
                0 => Value::Null,
                1 => Value::Bool(rng.chance(2)),
                _ => Value::Number(r#gen::number(rng)),
            };
            // The inner value is judged before the tag.
            let tag = if rng.chance(3) {
                r#gen::unwritable_tag(rng)
            } else {
                r#gen::writable_tag(rng)
            };
            (tagged(tag, scalar), EmitError::TaggedScalar)
        }
        2 => {
            let tag = |rng: &mut Rng| {
                if rng.chance(3) {
                    r#gen::unwritable_tag(rng)
                } else {
                    r#gen::writable_tag(rng)
                }
            };
            let below = if rng.chance(3) {
                Value::Null
            } else {
                inner(rng)
            };
            let nested = tagged(tag(rng), below);
            (tagged(tag(rng), nested), EmitError::NestedTag)
        }
        _ => (colliding_mapping(rng), EmitError::DuplicateKey),
    }
}

/// A mapping with two keys that differ only in the bits of a `NaN`, at a
/// random depth inside the keys.
fn colliding_mapping(rng: &mut Rng) -> Value {
    let stray = r#gen::stray_nan(rng);
    let shape = rng.below(5);
    let wrap = |x: f64| {
        let nan = Value::Number(Number::from_f64(x));
        let one = || Value::from(1_i64);
        match shape {
            0 => nan,
            1 => Value::Sequence(vec![one(), nan]),
            2 => Value::Mapping(Mapping::from_iter([(nan, one())])),
            3 => Value::Mapping(Mapping::from_iter([(one(), nan)])),
            _ => tagged("!t", Value::Sequence(vec![Value::Sequence(vec![nan])])),
        }
    };
    let mut entries = vec![
        (wrap(f64::NAN), Value::from("first")),
        (wrap(stray), Value::from("second")),
    ];
    if rng.chance(2) {
        entries.reverse();
    }
    if rng.chance(2) {
        entries.insert(1, (Value::from("between"), r#gen::value(rng, 2)));
    }
    let map = Mapping::from_iter(entries);
    assert!(map.len() >= 2, "the keys are unequal before normalisation");
    Value::Mapping(map)
}

#[test]
fn one_fault_anywhere_gives_its_error() {
    let mut rng = Rng::new(SEED ^ 5);
    let mut seen = BTreeSet::new();
    let mut faults = Vec::new();
    for case in 0..4000 {
        let host = r#gen::document(&mut rng);
        let (node, wanted) = fault(&mut rng);
        let value = r#gen::plant(&mut rng, &host, &node);
        let before = r#gen::document(&mut rng);
        for options in every_options() {
            let single = emit(&value, &options);
            let stream = emit_all(&[before.clone(), value.clone()], &options);
            for got in [single, stream] {
                if got != Err(wanted) {
                    let got = got.map(|text| short(&text));
                    faults.push(format!(
                        "case {case}: wanted {wanted:?}, got {got:?}; {}",
                        describe(&value, &options)
                    ));
                }
            }
        }
        seen.insert(wanted.to_string());
    }
    assert_no_faults(&faults);
    assert_eq!(seen.len(), 4, "every kind of fault is generated: {seen:?}");
}

#[test]
fn several_faults_give_one_deterministic_error() {
    let mut rng = Rng::new(SEED ^ 6);
    for case in 0..1500 {
        let mut value = r#gen::document(&mut rng);
        let mut planted = Vec::new();
        for _ in 0..2 + rng.below(3) {
            let (node, error) = fault(&mut rng);
            value = r#gen::plant(&mut rng, &value, &node);
            planted.push(error);
        }
        let first = emit(&value, &EmitOptions::new());
        // A later fault can replace an earlier one, never all of them.
        let error = first.clone().expect_err("outside the domain");
        assert!(planted.contains(&error), "case {case}: {error:?}");
        for options in every_options() {
            assert_eq!(emit(&value, &options), first, "case {case}");
        }
    }
}

#[test]
fn arbitrary_tags_are_written_or_refused_by_the_table() {
    let mut rng = Rng::new(SEED ^ 7);
    let mut faults = Vec::new();
    let (mut written, mut refused) = (0, 0);
    for case in 0..6000 {
        let mut tag = match rng.below(4) {
            0 => String::new(),
            1 => "!".to_owned(),
            2 => r#gen::CORE_PREFIX.to_owned(),
            _ => "x:".to_owned(),
        };
        for _ in 0..rng.below(4) {
            if rng.chance(2) {
                tag.push(r#gen::any_char(&mut rng));
            } else if rng.chance(2) {
                tag.push_str(r#gen::pick(&mut rng, &r#gen::CORE_NAMES));
            } else {
                tag.push_str(r#gen::pick(
                    &mut rng,
                    &[
                        "!", "%", "%4", "%41", "<", ">", ":", " ", "a", ",", "[", "{",
                    ],
                ));
            }
        }
        let value = tagged(tag.clone(), Value::from("x"));
        match r#gen::written_tag(&tag) {
            Some(form) => {
                written += 1;
                let text = emit(&value, &EmitOptions::new());
                if text != Ok(format!("{form} x\n")) {
                    faults.push(format!("case {case}: {tag:?} gave {text:?}"));
                }
                faults.extend(faults_of(positions(&value)));
            }
            None => {
                refused += 1;
                let got = emit(&value, &EmitOptions::new());
                if got != Err(EmitError::UnsupportedTag) {
                    faults.push(format!("case {case}: {tag:?} gave {got:?}"));
                }
            }
        }
    }
    assert_no_faults(&faults);
    assert!(written > 500 && refused > 500, "{written} and {refused}");
}

/// The values of one stream and what each budget must hold to accept it: the
/// nodes of all documents together, the largest depth and scalar of any.
struct Budgets {
    nodes: usize,
    depth: usize,
    scalar_bytes: usize,
}

fn budgets(values: &[Value]) -> Budgets {
    let mut most = Budgets {
        nodes: 0,
        depth: 0,
        scalar_bytes: 0,
    };
    for value in values {
        let mut counts = Counts::default();
        let mut typed = Vec::new();
        r#gen::count(value, 0, &mut counts, &mut typed);
        // For null, a bool or a number the limit counts the written text,
        // which the goldens of `tests/yaml_emit.rs` pin.
        let longest_typed = typed
            .iter()
            .map(|scalar| {
                let line = emit(scalar, &EmitOptions::new()).expect("a scalar");
                line.len() - 1
            })
            .max()
            .unwrap_or(0);
        most.nodes += counts.nodes;
        most.depth = most.depth.max(counts.depth);
        most.scalar_bytes = most.scalar_bytes.max(counts.text_bytes).max(longest_typed);
    }
    most
}

#[test]
fn every_budget_accepts_its_boundary_and_refuses_one_less() {
    let mut rng = Rng::new(SEED ^ 8);
    let mut faults = Vec::new();
    for case in 0..500 {
        let values: Vec<Value> = (0..1 + rng.below(3))
            .map(|_| r#gen::document(&mut rng))
            .collect();
        let wanted: Vec<Value> = values.iter().map(r#gen::normalised).collect();
        let need = budgets(&values);
        for options in every_options() {
            let text = emit_all(&values, &options).expect("in the domain");
            let exact = Limits::new()
                .with_max_documents(values.len())
                .with_max_nodes(need.nodes)
                .with_max_depth(need.depth)
                .with_max_scalar_bytes(need.scalar_bytes)
                .with_max_bytes(text.len());
            let at = emit_all(&values, &options.with_limits(exact));
            if at.as_ref() != Ok(&text) {
                let at = at.map(|out| short(&out));
                faults.push(format!("case {case}: at every boundary: {at:?}"));
                continue;
            }
            // Text that is returned parses under the same limits.
            for reader in every_reader(exact) {
                match parse_all(&text, &reader) {
                    Ok(back) if back == wanted => {}
                    Ok(_) => faults.push(format!("case {case}: other values at the limits")),
                    Err(error) => faults.push(format!(
                        "case {case}: parse at the limits {} nodes, {} depth, {} scalar bytes: \
                         {error}: {:?}",
                        need.nodes,
                        need.depth,
                        need.scalar_bytes,
                        short(&text)
                    )),
                }
            }
            let below = [
                (
                    exact.with_max_documents(values.len() - 1),
                    Some(values.len()),
                    LimitKind::Documents,
                ),
                (
                    exact.with_max_nodes(need.nodes.saturating_sub(1)),
                    Some(need.nodes),
                    LimitKind::Nodes,
                ),
                (
                    exact.with_max_depth(need.depth.saturating_sub(1)),
                    Some(need.depth),
                    LimitKind::Depth,
                ),
                (
                    exact.with_max_scalar_bytes(need.scalar_bytes.saturating_sub(1)),
                    Some(need.scalar_bytes),
                    LimitKind::ScalarBytes,
                ),
                (
                    exact.with_max_bytes(text.len() - 1),
                    Some(text.len()),
                    LimitKind::Bytes,
                ),
            ];
            for (limits, boundary, kind) in below {
                if boundary == Some(0) {
                    continue;
                }
                let got = emit_all(&values, &options.with_limits(limits));
                if got != Err(EmitError::Limit(kind)) {
                    let got = got.map(|out| short(&out));
                    faults.push(format!("case {case}: one below {kind:?}: {got:?}"));
                }
            }
        }
    }
    assert_no_faults(&faults);
}

#[test]
fn random_budgets_give_a_limit_error_or_text_that_parses_under_them() {
    let mut rng = Rng::new(SEED ^ 9);
    let (mut accepted, mut refused) = (0, 0);
    for case in 0..4000 {
        let values: Vec<Value> = (0..rng.below(3))
            .map(|_| r#gen::document(&mut rng))
            .collect();
        let bound = |rng: &mut Rng, wide: usize, narrow: usize| {
            if rng.chance(3) {
                rng.below(narrow)
            } else {
                wide
            }
        };
        let limits = Limits::new()
            .with_max_documents(bound(&mut rng, 3, 3))
            .with_max_nodes(bound(&mut rng, 100_000, 20))
            .with_max_depth(bound(&mut rng, 64, 5))
            .with_max_scalar_bytes(bound(&mut rng, 100_000, 40))
            .with_max_bytes(bound(&mut rng, 1_000_000, 400));
        let options = every_options()[rng.below(4)].with_limits(limits);
        match emit_all(&values, &options) {
            Ok(text) => {
                accepted += 1;
                assert!(text.len() <= limits.max_bytes(), "case {case}");
                let wanted: Vec<Value> = values.iter().map(r#gen::normalised).collect();
                let reader = Options::new().with_limits(limits);
                let back = parse_all(&text, &reader)
                    .unwrap_or_else(|error| panic!("case {case}: {error}: {:?}", short(&text)));
                assert!(back == wanted, "case {case}: {:?}", short(&text));
            }
            Err(error) => {
                refused += 1;
                assert!(matches!(error, EmitError::Limit(_)), "case {case}: {error}");
            }
        }
    }
    assert!(accepted > 400 && refused > 400, "{accepted} and {refused}");
}

/// `leaf` under `levels` collections of random kinds: items, values, keys and
/// tags, with a sibling beside some of them.
fn chain(rng: &mut Rng, levels: usize, leaf: Value) -> Value {
    (0..levels).fold(leaf, |inner, _| {
        let sibling = if rng.chance(4) {
            Some(Value::from(r#gen::string(rng)))
        } else {
            None
        };
        let node = match rng.below(3) {
            0 => {
                let mut items = vec![inner];
                if let Some(sibling) = sibling {
                    items.insert(rng.below(2), sibling);
                }
                Value::Sequence(items)
            }
            kind => {
                let other = Value::from(r#gen::string(rng));
                let mut entries = vec![if kind == 1 {
                    (other, inner)
                } else {
                    (inner, other)
                }];
                if let Some(sibling) = sibling {
                    entries.insert(rng.below(2), (sibling, Value::Null));
                }
                Value::Mapping(r#gen::distinct_mapping(entries))
            }
        };
        if rng.chance(6) {
            tagged(r#gen::writable_tag(rng), node)
        } else {
            node
        }
    })
}

#[test]
fn values_at_the_default_depth_round_trip() {
    let mut rng = Rng::new(SEED ^ 10);
    let levels = Limits::DEFAULT_MAX_DEPTH;
    let faults = faults_of((0..150).map(|case| {
        let leaf = match case % 3 {
            0 => Value::Sequence(Vec::new()),
            1 => Value::Sequence(vec![Value::from("a\nb\n\n")]),
            _ => Value::Mapping(Mapping::from_iter([(
                Value::from(r#gen::long_string(&mut rng)),
                Value::from(r#gen::multiline_string(&mut rng)),
            )])),
        };
        let below = if case % 3 == 0 {
            levels - 1
        } else {
            levels - 1 - rng.below(2)
        };
        chain(&mut rng, below, leaf)
    }));
    assert_no_faults(&faults);
}

#[test]
fn wide_mappings_keep_order_and_find_colliding_keys() {
    let mut rng = Rng::new(SEED ^ 11);
    for case in 0..60 {
        // Past the size at which a mapping builds its lookup index.
        let entries: Vec<(Value, Value)> = (0..17 + rng.below(200))
            .map(|n| {
                let key = if rng.chance(2) {
                    Value::from(format!("{n}{}", r#gen::string(&mut rng)))
                } else {
                    r#gen::value(&mut rng, 2)
                };
                (key, r#gen::value(&mut rng, 1))
            })
            .collect();
        let mut map = r#gen::distinct_mapping(entries);
        // Dropping equal keys has not left it below that size.
        let len = map.len();
        assert!(len > 16, "case {case}: only {len} entries");
        let value = Value::Mapping(map.clone());
        assert_no_faults(&faults_of([value]));

        let stray = r#gen::stray_nan(&mut rng);
        let key = |x: f64| Value::Sequence(vec![Value::from("collides"), Value::from(x)]);
        map.insert(key(stray), Value::Null);
        // One stray `NaN` key is in the domain.
        assert_no_faults(&faults_of([Value::Mapping(map.clone())]));
        map.insert(key(f64::NAN), Value::Null);
        // Neither insert replaced an entry: the two keys differ as they are.
        assert_eq!(map.len(), len + 2, "case {case}");
        assert_eq!(
            emit(&Value::Mapping(map), &EmitOptions::new()),
            Err(EmitError::DuplicateKey),
            "case {case}"
        );
    }
}
