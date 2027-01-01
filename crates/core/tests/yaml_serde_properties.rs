// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![cfg(feature = "yaml-serde")]
//! Fixed-seed property tests of the typed layer (T4, first half).
//!
//! - P1 `from_value(to_value(x)) == x` over a generated derive-heavy model.
//! - P2 `to_value(from_value::<Value>(v)) == v` and `to_value(&v) == v` for
//!   random `Value`s (complex keys, `NaN`, `UInt`, tagged values).
//! - P3 text origin: the model is written as flow YAML by the writer below
//!   (no emitter exists); `from_str::<Model>(text) == model` and
//!   `from_str::<Value>(text) == parse(text)`.
//! - P4 seeded mutants of those texts never panic and their errors are
//!   value-free.
//!
//! Failures print the seed and the case index, never content.

#[path = "yaml/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use common::splitmix::Rng;
use pawells_core::yaml::{
    Mapping, Number, Options, Tag, Tagged, Value, from_str, from_value, parse, to_value,
};
use serde::{Deserialize, Serialize};

const CASES: usize = 2_000;
const SEED: u64 = 0x5e4d_e0a7_1c0f_fee5;
const SECRET: &str = "SECRET-7Zq-do-not-leak";

#[derive(Serialize, Deserialize, PartialEq, Clone)]
struct Inner {
    label: String,
    n: u32,
    kind: Kind,
}

#[derive(Serialize, Deserialize, PartialEq, Clone)]
enum Kind {
    Unit,
    New(i64),
    Tup(u8, String),
    Strct { a: bool, b: Option<i32> },
    List(Vec<Kind>),
}

#[derive(Serialize, Deserialize, PartialEq, Clone)]
struct Model {
    id: u64,
    small: i32,
    neg: i64,
    ratio: f64,
    name: String,
    flag: bool,
    ch: char,
    opt: Option<String>,
    nested: Option<Box<Inner>>,
    items: Vec<Inner>,
    by_int: BTreeMap<i64, String>,
    by_str: BTreeMap<String, Vec<u8>>,
    pair: (u8, String),
    bytes: Vec<u8>,
    kinds: Vec<Kind>,
}

/// Strings that look like numbers, booleans, nulls or structure.
const TRICKY: &[&str] = &[
    "",
    "1",
    "1.10",
    "-5",
    "true",
    "False",
    "null",
    "~",
    "0x1F",
    "0o17",
    ".inf",
    ".nan",
    "a: b",
    "# c",
    "- x",
    "{x}",
    "[y]",
    " lead",
    "trail ",
    "multi\nline",
    "tab\there",
    "q\"uote",
    "back\\slash",
    "caf\u{e9}",
    "\u{85}nel",
    "\u{2028}sep",
    "\u{feff}bom",
    "\u{1f600}",
    "\u{1}ctl",
    "&anchor",
    "*alias",
    "!tag",
    "%dir",
    "<<",
    "?",
    "'single'",
];

fn string(rng: &mut Rng) -> String {
    if rng.chance(2) {
        return TRICKY
            .get(rng.below(TRICKY.len()))
            .copied()
            .unwrap_or("")
            .to_owned();
    }
    let len = rng.below(10);
    (0..len)
        .map(|_| {
            let byte = u8::try_from(0x20 + rng.below(0x5f)).unwrap_or(b'x');
            char::from(byte)
        })
        .collect()
}

fn small(rng: &mut Rng, bound: usize) -> i64 {
    i64::try_from(rng.below(bound)).unwrap_or(0)
}

fn int64(rng: &mut Rng) -> i64 {
    match rng.below(5) {
        0 => i64::MIN,
        1 => i64::MAX,
        2 => small(rng, 2001) - 1000,
        _ => i64::from_ne_bytes(rng.next_u64().to_ne_bytes()),
    }
}

fn float(rng: &mut Rng) -> f64 {
    f64::from(i32::try_from(small(rng, 2001) - 1000).unwrap_or(0)) / 8.0
}

fn kind(rng: &mut Rng, depth: usize) -> Kind {
    match rng.below(if depth == 0 { 4 } else { 5 }) {
        0 => Kind::Unit,
        1 => Kind::New(int64(rng)),
        2 => Kind::Tup(u8::try_from(rng.below(256)).unwrap_or(0), string(rng)),
        3 => Kind::Strct {
            a: rng.chance(2),
            b: if rng.chance(2) {
                None
            } else {
                Some(i32::try_from(small(rng, 100_000) - 50_000).unwrap_or(0))
            },
        },
        _ => Kind::List((0..rng.below(3)).map(|_| kind(rng, depth - 1)).collect()),
    }
}

fn inner(rng: &mut Rng) -> Inner {
    Inner {
        label: string(rng),
        n: u32::try_from(rng.below(1 << 20)).unwrap_or(0),
        kind: kind(rng, 2),
    }
}

fn bytes(rng: &mut Rng) -> Vec<u8> {
    (0..rng.below(6))
        .map(|_| u8::try_from(rng.below(256)).unwrap_or(0))
        .collect()
}

fn model(rng: &mut Rng, name: Option<&str>) -> Model {
    let id = if rng.chance(3) {
        u64::MAX - u64::try_from(rng.below(1000)).unwrap_or(0)
    } else {
        rng.next_u64()
    };
    Model {
        id,
        small: i32::try_from(small(rng, 1 << 20) - (1 << 19)).unwrap_or(0),
        neg: int64(rng),
        ratio: float(rng),
        name: name.map_or_else(|| string(rng), str::to_owned),
        flag: rng.chance(2),
        ch: ['a', '1', '~', '\u{e9}', '"', '\n', '\u{1f600}']
            .get(rng.below(7))
            .copied()
            .unwrap_or('a'),
        opt: if rng.chance(2) {
            None
        } else {
            Some(string(rng))
        },
        nested: if rng.chance(2) {
            None
        } else {
            Some(Box::new(inner(rng)))
        },
        items: (0..rng.below(4)).map(|_| inner(rng)).collect(),
        by_int: (0..rng.below(4))
            .map(|_| (int64(rng), string(rng)))
            .collect(),
        by_str: (0..rng.below(4))
            .map(|_| (string(rng), bytes(rng)))
            .collect(),
        pair: (u8::try_from(rng.below(256)).unwrap_or(0), string(rng)),
        bytes: bytes(rng),
        kinds: (0..rng.below(3)).map(|_| kind(rng, 2)).collect(),
    }
}

/// A random `Value`; `complex` allows collection and tagged keys.
fn value(rng: &mut Rng, depth: usize, complex: bool) -> Value {
    let choices = if depth == 0 { 6 } else { 9 };
    match rng.below(choices) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(2)),
        2 => Value::Number(Number::from_i64(int64(rng))),
        3 => Value::Number(Number::from_u64(rng.next_u64())),
        4 => Value::Number(Number::from_f64(match rng.below(8) {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            _ => float(rng),
        })),
        5 => Value::String(string(rng)),
        6 => Value::Sequence(
            (0..rng.below(4))
                .map(|_| value(rng, depth - 1, complex))
                .collect(),
        ),
        7 => {
            let mut map = Mapping::new();
            for _ in 0..rng.below(4) {
                let key = if complex && rng.chance(4) {
                    value(rng, depth - 1, complex)
                } else if rng.chance(4) {
                    Value::Number(Number::from_i64(small(rng, 100)))
                } else {
                    Value::String(string(rng))
                };
                map.insert(key, value(rng, depth - 1, complex));
            }
            Value::Mapping(map)
        }
        _ => {
            let tag = ["!a", "!b", "!local"]
                .get(rng.below(3))
                .copied()
                .unwrap_or("!a");
            let mut inner = value(rng, depth - 1, complex);
            if !complex && matches!(inner, Value::Tagged(_)) {
                // Flow text cannot carry two tags on one node.
                inner = Value::Null;
            }
            Value::Tagged(Box::new(Tagged::new(Tag::new(tag), inner)))
        }
    }
}

/// Writes `value` as JSON-style flow YAML: strings double-quoted.
fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if u32::from(c) < 0x20
                || matches!(
                    c,
                    '\u{7f}' | '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{feff}'
                ) =>
            {
                out.push_str(&format!("\\u{:04X}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
            (Some(i), _, _) => out.push_str(&i.to_string()),
            (_, Some(u), _) => out.push_str(&u.to_string()),
            (_, _, Some(f)) if f.is_nan() => out.push_str(".nan"),
            (_, _, Some(f)) if f.is_infinite() => {
                out.push_str(if f > 0.0 { ".inf" } else { "-.inf" })
            }
            (_, _, Some(f)) => out.push_str(&format!("{f:?}")),
            _ => out.push_str("null"),
        },
        Value::String(s) => quote(s, out),
        Value::Sequence(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write(item, out);
            }
            out.push(']');
        }
        Value::Mapping(map) => {
            out.push('{');
            for (i, (k, v)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write(k, out);
                out.push_str(": ");
                write(v, out);
            }
            out.push('}');
        }
        Value::Tagged(t) => {
            out.push_str(t.tag().as_str());
            out.push(' ');
            write(t.value(), out);
        }
    }
}

fn text_of(model: &Model) -> Option<String> {
    let value = to_value(model).ok()?;
    let mut out = String::new();
    write(&value, &mut out);
    Some(out)
}

#[test]
fn p1_model_round_trips_through_value() {
    let mut rng = Rng::new(SEED);
    for case in 0..CASES {
        let m = model(&mut rng, None);
        let Ok(v) = to_value(&m) else {
            panic!("p1: to_value failed, seed {SEED:#x} case {case}");
        };
        let Ok(back) = from_value::<Model>(&v) else {
            panic!("p1: from_value failed, seed {SEED:#x} case {case}");
        };
        assert!(
            back == m,
            "p1: round trip differs, seed {SEED:#x} case {case}"
        );
    }
}

#[test]
fn p2_value_laws() {
    let mut rng = Rng::new(SEED ^ 2);
    for case in 0..CASES {
        let v = value(&mut rng, 5, true);
        let Ok(viaser) = to_value(&v) else {
            panic!("p2: to_value failed, seed {:#x} case {case}", SEED ^ 2);
        };
        assert!(
            viaser == v,
            "p2: to_value(v) != v, seed {:#x} case {case}",
            SEED ^ 2
        );
        let Ok(viade) = from_value::<Value>(&v) else {
            panic!("p2: from_value failed, seed {:#x} case {case}", SEED ^ 2);
        };
        assert!(
            viade == v,
            "p2: from_value(v) != v, seed {:#x} case {case}",
            SEED ^ 2
        );
        let Ok(again) = to_value(&viade) else {
            panic!(
                "p2: second to_value failed, seed {:#x} case {case}",
                SEED ^ 2
            );
        };
        assert!(
            again == v,
            "p2: to_value(from_value(v)) != v, seed {:#x} case {case}",
            SEED ^ 2
        );
    }
}

#[test]
fn p3_text_origin_matches_model_and_parse() {
    let seed = SEED ^ 3;
    let mut rng = Rng::new(seed);
    for case in 0..CASES {
        let m = model(&mut rng, None);
        let Some(text) = text_of(&m) else {
            panic!("p3: writer input failed, seed {seed:#x} case {case}");
        };
        let Ok(typed) = from_str::<Model>(&text) else {
            panic!("p3: from_str::<Model> failed, seed {seed:#x} case {case}");
        };
        assert!(typed == m, "p3: model differs, seed {seed:#x} case {case}");
        let Ok(parsed) = parse(&text, &Options::new()) else {
            panic!("p3: parse failed, seed {seed:#x} case {case}");
        };
        let Ok(as_value) = from_str::<Value>(&text) else {
            panic!("p3: from_str::<Value> failed, seed {seed:#x} case {case}");
        };
        assert!(
            as_value == parsed,
            "p3: value differs from parse, seed {seed:#x} case {case}"
        );
    }
}

#[test]
fn p3_random_values_without_complex_keys() {
    let seed = SEED ^ 5;
    let mut rng = Rng::new(seed);
    for case in 0..CASES {
        let v = value(&mut rng, 4, false);
        let mut text = String::new();
        write(&v, &mut text);
        let Ok(parsed) = parse(&text, &Options::new()) else {
            panic!("p3v: parse failed, seed {seed:#x} case {case}");
        };
        let Ok(typed) = from_str::<Value>(&text) else {
            panic!("p3v: from_str failed, seed {seed:#x} case {case}");
        };
        assert!(
            typed == parsed,
            "p3v: value differs from parse, seed {seed:#x} case {case}"
        );
    }
}

const INTERESTING: &[u8] = b"\n\t :-?#&*!|>'\"%@`{}[],\\\x00\x01\x7f0.~";

fn mutate(rng: &mut Rng, text: &str) -> String {
    let mut bytes = text.as_bytes().to_vec();
    let pos = rng.below(bytes.len().max(1));
    let pick = INTERESTING
        .get(rng.below(INTERESTING.len()))
        .copied()
        .unwrap_or(b' ');
    match rng.below(4) {
        0 if pos < bytes.len() => {
            bytes.remove(pos);
        }
        1 if pos < bytes.len() => {
            if let Some(b) = bytes.get_mut(pos) {
                *b = pick;
            }
        }
        2 => bytes.insert(pos, pick),
        _ => bytes.truncate(pos),
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[test]
fn p4_mutants_never_panic_and_errors_are_value_free() {
    let seed = SEED ^ 4;
    let mut rng = Rng::new(seed);
    let mut errors = 0usize;
    for case in 0..CASES {
        let m = model(&mut rng, Some(SECRET));
        let Some(text) = text_of(&m) else {
            panic!("p4: writer input failed, seed {seed:#x} case {case}");
        };
        for _ in 0..3 {
            let mutant = mutate(&mut rng, &text);
            let outcome = catch_unwind(AssertUnwindSafe(|| {
                let typed = from_str::<Model>(&mutant)
                    .err()
                    .map(|e| format!("{e} {e:?}"));
                let any = from_str::<Value>(&mutant)
                    .err()
                    .map(|e| format!("{e} {e:?}"));
                (typed, any)
            }));
            let Ok((typed, any)) = outcome else {
                panic!("p4: panic, seed {seed:#x} case {case}");
            };
            for rendered in typed.iter().chain(any.iter()) {
                errors += 1;
                assert!(
                    !rendered.contains(SECRET),
                    "p4: error leaks content, seed {seed:#x} case {case}"
                );
            }
        }
    }
    assert!(errors > 0, "p4: no mutant was rejected, seed {seed:#x}");
}
