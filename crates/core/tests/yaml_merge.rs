//! Merge-key tests: P4 precedence, forms, errors, budgets, determinism.
//!
//! Compiles the defining modules directly like `tests/yaml_compose.rs`. Failures
//! name the case and print the dump of the values, never `Debug`.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![allow(
    dead_code,
    unused_imports,
    reason = "compiles library modules by #[path] without the rest of the crate, so items and imports that only other modules use look unused"
)]

mod yaml {
    #[path = "../../src/yaml/compose/mod.rs"]
    pub mod compose;
    #[path = "../../src/yaml/cst/mod.rs"]
    pub mod cst;
    #[path = "../../src/yaml/error.rs"]
    pub mod error;
    #[path = "../../src/yaml/limits.rs"]
    pub mod limits;
    #[path = "../../src/yaml/options.rs"]
    pub mod options;
    #[path = "../../src/yaml/parser/mod.rs"]
    pub mod parser;
    #[path = "../../src/yaml/scanner/mod.rs"]
    pub mod scanner;
    #[path = "../../src/yaml/span.rs"]
    pub mod span;
    #[path = "../../src/yaml/value/mod.rs"]
    pub mod value;
}

use yaml::cst::NodeKind;
use yaml::error::{LimitKind, SemanticKind, SyntaxKind, YamlError};
use yaml::limits::Limits;
use yaml::options::{DuplicateKeys, Options};
use yaml::value::Value;

const SECRET: &str = "S3CR3T-sentinel";

// ---- helpers -------------------------------------------------------------

enum Item<'a> {
    Value(&'a Value),
    Text(&'static str),
}

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 || u32::from(c) == 0x7f => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Test-only renderer, the same notation as `tests/yaml/dump.rs`.
fn dump(value: &Value) -> String {
    let mut out = String::new();
    let mut stack = vec![Item::Value(value)];
    while let Some(item) = stack.pop() {
        match item {
            Item::Text(text) => out.push_str(text),
            Item::Value(value) => match value {
                Value::Null => out.push_str("null"),
                Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
                Value::Number(n) => {
                    if let Some(i) = n.as_i64() {
                        out.push_str(&i.to_string());
                    } else if let Some(u) = n.as_u64() {
                        out.push_str(&u.to_string());
                    } else if let Some(f) = n.as_f64() {
                        if f.is_nan() {
                            out.push_str("{\"$float\": \"nan\"}");
                        } else if f.is_infinite() {
                            out.push_str(if f > 0.0 {
                                "{\"$float\": \"inf\"}"
                            } else {
                                "{\"$float\": \"-inf\"}"
                            });
                        } else {
                            out.push_str(&format!("{f:?}"));
                        }
                    }
                }
                Value::String(s) => quote(s, &mut out),
                Value::Sequence(items) => {
                    out.push('[');
                    stack.push(Item::Text("]"));
                    for (n, item) in items.iter().enumerate().rev() {
                        stack.push(Item::Value(item));
                        if n > 0 {
                            stack.push(Item::Text(", "));
                        }
                    }
                }
                Value::Mapping(map) => {
                    out.push('{');
                    stack.push(Item::Text("}"));
                    let entries: Vec<_> = map.iter().collect();
                    for (n, (key, val)) in entries.into_iter().enumerate().rev() {
                        stack.push(Item::Value(val));
                        stack.push(Item::Text(": "));
                        stack.push(Item::Value(key));
                        if n > 0 {
                            stack.push(Item::Text(", "));
                        }
                    }
                }
                Value::Tagged(tagged) => {
                    let mut tag = String::from("{\"$tag\": ");
                    quote(tagged.tag().as_str(), &mut tag);
                    tag.push_str(", \"$value\": ");
                    out.push_str(&tag);
                    stack.push(Item::Text("}"));
                    stack.push(Item::Value(tagged.value()));
                }
            },
        }
    }
    out
}

fn compose_all(text: &str, options: &Options) -> Result<Vec<Value>, YamlError> {
    let cst = yaml::parser::parse_stream(text, options.limits())?;
    yaml::compose::compose_stream(cst, options)
}

fn dump_all(text: &str, options: &Options) -> String {
    match compose_all(text, options) {
        Ok(values) => values.iter().map(dump).collect::<Vec<_>>().join(" | "),
        Err(_) => String::from("<error>"),
    }
}

fn fail_with(text: &str, options: &Options) -> YamlError {
    match compose_all(text, options) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e,
    }
}

fn fail(text: &str) -> YamlError {
    fail_with(text, &Options::new())
}

fn with_limits(limits: Limits) -> Options {
    Options::new().with_limits(limits)
}

fn out(text: &str) -> String {
    dump_all(text, &Options::new())
}

macro_rules! ok {
    ($name:ident, $yaml:expr, $want:expr) => {
        #[test]
        fn $name() {
            let got = out($yaml);
            assert!(
                got == $want,
                "case {}: got {got}, want {}",
                stringify!($name),
                $want
            );
        }
    };
}

macro_rules! bad {
    ($name:ident, $yaml:expr, $line:expr, $col:expr) => {
        #[test]
        fn $name() {
            match fail($yaml) {
                YamlError::Semantic {
                    kind: SemanticKind::BadMerge,
                    at,
                } => assert_eq!(
                    (at.position.line, at.position.column),
                    ($line, $col),
                    "case {}",
                    stringify!($name)
                ),
                _ => panic!("case {}: wrong error", stringify!($name)),
            }
        }
    };
}

// ---- forms ---------------------------------------------------------------------

ok!(
    alias_to_mapping,
    "base: &b {x: 1, y: 2}\nm:\n  <<: *b\n  z: 3\n",
    "{\"base\": {\"x\": 1, \"y\": 2}, \"m\": {\"z\": 3, \"x\": 1, \"y\": 2}}"
);
ok!(
    inline_flow_mapping,
    "m:\n  <<: {a: 1}\n  b: 2\n",
    "{\"m\": {\"b\": 2, \"a\": 1}}"
);
ok!(
    inline_block_mapping,
    "m:\n  <<:\n    a: 1\n  b: 2\n",
    "{\"m\": {\"b\": 2, \"a\": 1}}"
);
ok!(
    sequence_of_aliases,
    "a: &a {x: 1}\nb: &b {y: 2}\nm:\n  <<: [*a, *b]\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"y\": 2}, \"m\": {\"x\": 1, \"y\": 2}}"
);
ok!(
    block_sequence_of_aliases,
    "a: &a {x: 1}\nb: &b {y: 2}\nm:\n  <<:\n    - *a\n    - *b\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"y\": 2}, \"m\": {\"x\": 1, \"y\": 2}}"
);
ok!(
    sequence_mixing_alias_and_inline,
    "a: &a {x: 1}\nm:\n  <<: [*a, {y: 2}]\n",
    "{\"a\": {\"x\": 1}, \"m\": {\"x\": 1, \"y\": 2}}"
);
ok!(
    empty_sequence_merges_nothing,
    "m:\n  <<: []\n  a: 1\n",
    "{\"m\": {\"a\": 1}}"
);
ok!(
    empty_mapping_merges_nothing,
    "m:\n  <<: {}\n  a: 1\n",
    "{\"m\": {\"a\": 1}}"
);
ok!(
    merge_only_mapping,
    "a: &a {x: 1}\nm:\n  <<: *a\n",
    "{\"a\": {\"x\": 1}, \"m\": {\"x\": 1}}"
);
ok!(
    root_mapping_merge,
    "<<: {a: 1}\nb: 2\n",
    "{\"b\": 2, \"a\": 1}"
);
ok!(
    gitlab_defaults_form,
    ".defaults: &defaults\n  image: rust\n  tags: [linux]\ntest:\n  <<: *defaults\n  script: [cargo test]\n",
    "{\".defaults\": {\"image\": \"rust\", \"tags\": [\"linux\"]}, \"test\": {\"script\": [\"cargo test\"], \"image\": \"rust\", \"tags\": [\"linux\"]}}"
);
ok!(
    gitlab_list_form,
    ".a: &a\n  image: rust\n.b: &b\n  tags: [linux]\ntest:\n  <<: [*a, *b]\n  script: [x]\n",
    "{\".a\": {\"image\": \"rust\"}, \".b\": {\"tags\": [\"linux\"]}, \"test\": {\"script\": [\"x\"], \"image\": \"rust\", \"tags\": [\"linux\"]}}"
);
ok!(
    merge_in_sequence_item,
    "d: &d {k: v}\nitems:\n  - <<: *d\n    n: 1\n  - <<: *d\n    n: 2\n",
    "{\"d\": {\"k\": \"v\"}, \"items\": [{\"n\": 1, \"k\": \"v\"}, {\"n\": 2, \"k\": \"v\"}]}"
);
ok!(
    merge_in_flow_mapping,
    "d: &d {k: v}\nm: {<<: *d, n: 1}\n",
    "{\"d\": {\"k\": \"v\"}, \"m\": {\"n\": 1, \"k\": \"v\"}}"
);
ok!(
    merged_value_types_are_kept,
    "d: &d {n: 1, s: x, f: 1.5, b: true, z: null, l: [1, 2]}\nm:\n  <<: *d\n",
    "{\"d\": {\"n\": 1, \"s\": \"x\", \"f\": 1.5, \"b\": true, \"z\": null, \"l\": [1, 2]}, \"m\": {\"n\": 1, \"s\": \"x\", \"f\": 1.5, \"b\": true, \"z\": null, \"l\": [1, 2]}}"
);
ok!(
    merged_values_are_copies,
    "d: &d {l: [1]}\na:\n  <<: *d\nb:\n  <<: *d\n",
    "{\"d\": {\"l\": [1]}, \"a\": {\"l\": [1]}, \"b\": {\"l\": [1]}}"
);
ok!(
    merge_in_second_document,
    "a: 1\n---\nd: &d {x: 1}\nm:\n  <<: *d\n",
    "{\"a\": 1} | {\"d\": {\"x\": 1}, \"m\": {\"x\": 1}}"
);
ok!(
    non_string_keys_merge,
    "d: &d {1: a, true: b}\nm:\n  <<: *d\n  1: c\n",
    "{\"d\": {1: \"a\", true: \"b\"}, \"m\": {1: \"c\", true: \"b\"}}"
);

// ---- precedence -----------------------------------------------------------------

ok!(
    explicit_key_wins_after,
    "d: &d {x: 1}\nm:\n  <<: *d\n  x: 2\n",
    "{\"d\": {\"x\": 1}, \"m\": {\"x\": 2}}"
);
ok!(
    explicit_key_wins_before,
    "d: &d {x: 1}\nm:\n  x: 2\n  <<: *d\n",
    "{\"d\": {\"x\": 1}, \"m\": {\"x\": 2}}"
);
ok!(
    explicit_keys_come_first,
    "d: &d {x: 1, y: 2}\nm:\n  <<: *d\n  y: 9\n  z: 3\n",
    "{\"d\": {\"x\": 1, \"y\": 2}, \"m\": {\"y\": 9, \"z\": 3, \"x\": 1}}"
);
ok!(
    earlier_source_wins_in_sequence,
    "a: &a {x: 1}\nb: &b {x: 2, y: 3}\nm:\n  <<: [*a, *b]\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"x\": 2, \"y\": 3}, \"m\": {\"x\": 1, \"y\": 3}}"
);
ok!(
    reversed_sequence_reverses_winner,
    "a: &a {x: 1}\nb: &b {x: 2}\nm:\n  <<: [*b, *a]\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"x\": 2}, \"m\": {\"x\": 2}}"
);
ok!(
    earlier_merge_key_wins,
    "a: &a {x: 1}\nb: &b {x: 2, y: 3}\nm:\n  <<: *a\n  <<: *b\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"x\": 2, \"y\": 3}, \"m\": {\"x\": 1, \"y\": 3}}"
);
ok!(
    explicit_between_merge_keys_still_wins,
    "a: &a {x: 1}\nb: &b {x: 2}\nm:\n  <<: *a\n  x: 0\n  <<: *b\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"x\": 2}, \"m\": {\"x\": 0}}"
);
ok!(
    explicit_key_equal_by_value_wins,
    "d: &d {1: a}\nm:\n  <<: *d\n  0x1: b\n",
    "{\"d\": {1: \"a\"}, \"m\": {1: \"b\"}}"
);
ok!(
    string_and_int_keys_are_distinct,
    "d: &d {\"1\": a}\nm:\n  <<: *d\n  1: b\n",
    "{\"d\": {\"1\": \"a\"}, \"m\": {1: \"b\", \"1\": \"a\"}}"
);
ok!(
    duplicate_explicit_keys_still_error,
    "d: &d {x: 1, y: 2}\nm:\n  <<: *d\n  y: 8\n  y: 9\n",
    "<error>"
);

// ---- nesting --------------------------------------------------------------------

ok!(
    nested_merge_through_alias,
    "a: &a {x: 1}\nb: &b\n  <<: *a\n  y: 2\nc:\n  <<: *b\n  z: 3\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"y\": 2, \"x\": 1}, \"c\": {\"z\": 3, \"y\": 2, \"x\": 1}}"
);
ok!(
    nested_merge_inline,
    "a: &a {x: 1}\nm:\n  <<:\n    <<: *a\n    y: 2\n  z: 3\n",
    "{\"a\": {\"x\": 1}, \"m\": {\"z\": 3, \"y\": 2, \"x\": 1}}"
);
ok!(
    nested_merge_precedence,
    "a: &a {x: 1, w: 0}\nb: &b\n  <<: *a\n  x: 2\nc:\n  <<: *b\n",
    "{\"a\": {\"x\": 1, \"w\": 0}, \"b\": {\"x\": 2, \"w\": 0}, \"c\": {\"x\": 2, \"w\": 0}}"
);
ok!(
    merge_inside_a_merged_value,
    "d: &d {inner: {k: 1}}\nm:\n  <<: *d\nn:\n  inner:\n    <<: *d\n",
    "{\"d\": {\"inner\": {\"k\": 1}}, \"m\": {\"inner\": {\"k\": 1}}, \"n\": {\"inner\": {\"inner\": {\"k\": 1}}}}"
);
ok!(
    anchor_on_merged_mapping_is_reusable,
    "a: &a {x: 1}\nm: &m\n  <<: *a\n  y: 2\nn: *m\n",
    "{\"a\": {\"x\": 1}, \"m\": {\"y\": 2, \"x\": 1}, \"n\": {\"y\": 2, \"x\": 1}}"
);

// ---- ordinary `<<` --------------------------------------------------------------

#[test]
fn disabled_merge_keeps_an_ordinary_key() {
    let options = Options::new().with_merge_keys(false);
    assert_eq!(
        dump_all("d: &d {x: 1}\nm:\n  <<: *d\n  y: 2\n", &options),
        "{\"d\": {\"x\": 1}, \"m\": {\"<<\": {\"x\": 1}, \"y\": 2}}"
    );
}

#[test]
fn disabled_merge_accepts_a_scalar_value() {
    let options = Options::new().with_merge_keys(false);
    assert_eq!(dump_all("<<: 1\n", &options), "{\"<<\": 1}");
}

ok!(
    quoted_key_is_not_a_merge,
    "d: &d {x: 1}\nm:\n  \"<<\": *d\n",
    "{\"d\": {\"x\": 1}, \"m\": {\"<<\": {\"x\": 1}}}"
);
ok!(single_quoted_key_is_not_a_merge, "'<<': 5\n", "{\"<<\": 5}");
ok!(tagged_key_is_not_a_merge, "!!str <<: 5\n", "{\"<<\": 5}");
ok!(value_marker_is_not_a_merge, "a: <<\n", "{\"a\": \"<<\"}");
ok!(longer_plain_key_is_not_a_merge, "<<x: 1\n", "{\"<<x\": 1}");
ok!(merge_as_sequence_item_is_a_string, "- <<\n", "[\"<<\"]");

// ---- bad values -----------------------------------------------------------------

bad!(scalar_value_is_bad, "m:\n  <<: 1\n", 2, 3);
bad!(string_value_is_bad, "m:\n  <<: text\n", 2, 3);
bad!(null_value_is_bad, "m:\n  <<:\n", 2, 3);
bad!(alias_to_scalar_is_bad, "s: &s text\nm:\n  <<: *s\n", 3, 3);
bad!(
    sequence_with_scalar_is_bad,
    "a: &a {x: 1}\nm:\n  <<: [*a, 1]\n",
    3,
    3
);
bad!(nested_sequence_is_bad, "m:\n  <<: [[{a: 1}]]\n", 2, 3);
bad!(
    alias_to_sequence_of_scalars_is_bad,
    "s: &s [1, 2]\nm:\n  <<: *s\n",
    3,
    3
);
bad!(
    bad_second_merge_key_is_reported_at_it,
    "a: &a {x: 1}\nm:\n  <<: *a\n  <<: 5\n",
    4,
    3
);
bad!(root_bad_merge, "<<: 1\n", 1, 1);
bad!(tagged_source_is_bad, "m:\n  <<: !custom {a: 1}\n", 2, 3);
bad!(
    first_of_two_bad_sources_is_reported,
    "m:\n  <<: 1\n  <<: 2\n",
    2,
    3
);

#[test]
fn duplicate_explicit_key_is_reported_before_a_bad_merge() {
    match fail("m:\n  <<: 1\n  a: 1\n  a: 2\n") {
        YamlError::Semantic {
            kind: SemanticKind::DuplicateKey,
            at,
        } => assert_eq!((at.position.line, at.position.column), (4, 3)),
        _ => panic!("wrong error"),
    }
}

#[test]
fn bad_merge_error_is_value_free() {
    let yaml = format!("m:\n  <<: {SECRET}\n");
    let error = fail(&yaml);
    assert!(
        !format!("{error} {error:?}").contains(SECRET),
        "merge error leaks"
    );
}

// ---- budgets --------------------------------------------------------------------

#[test]
fn doubling_bomb_through_merge_hits_the_node_limit() {
    let mut yaml = String::from("l0: &l0 {a: 1}\n");
    for n in 1..=30 {
        let p = n - 1;
        yaml.push_str(&format!("l{n}: &l{n}\n  <<: [*l{p}, *l{p}]\n  k{n}: 1\n"));
    }
    match fail(&yaml) {
        YamlError::Limit {
            limit: LimitKind::Nodes,
            ..
        } => {}
        _ => panic!("bomb: wrong error"),
    }
}

#[test]
fn merge_alias_expansion_is_charged() {
    // Root 1, `d` key 1, its mapping 5, `m` key 1, mapping 1, `<<` key 1 and
    // the 5-node alias.
    let yaml = "d: &d {a: 1, b: 2}\nm:\n  <<: *d\n";
    let at = with_limits(Limits::new().with_max_nodes(15));
    let below = with_limits(Limits::new().with_max_nodes(14));
    assert!(compose_all(yaml, &at).is_ok());
    assert!(matches!(
        compose_all(yaml, &below),
        Err(YamlError::Limit {
            limit: LimitKind::Nodes,
            ..
        })
    ));
}

#[test]
fn merge_result_respects_the_depth_limit() {
    let yaml = "d: &d {a: {b: 1}}\nm:\n  <<: *d\n";
    assert!(compose_all(yaml, &with_limits(Limits::new().with_max_depth(4))).is_ok());
    assert!(compose_all(yaml, &with_limits(Limits::new().with_max_depth(3))).is_err());
}

// ---- determinism ----------------------------------------------------------------

#[test]
fn repeated_composition_is_identical() {
    let yaml = "a: &a {x: 1, y: 2}\nb: &b {y: 3, z: 4}\nm:\n  k: 0\n  <<: [*a, *b]\n";
    let first = out(yaml);
    for _ in 0..5 {
        assert_eq!(out(yaml), first);
    }
    assert_eq!(
        first,
        "{\"a\": {\"x\": 1, \"y\": 2}, \"b\": {\"y\": 3, \"z\": 4}, \"m\": {\"k\": 0, \"x\": 1, \"y\": 2, \"z\": 4}}"
    );
}

#[test]
fn large_merge_is_ordered_and_complete() {
    let mut yaml = String::from("d: &d\n");
    for n in 0..200 {
        yaml.push_str(&format!("  k{n}: {n}\n"));
    }
    yaml.push_str("m:\n  <<: *d\n  k5: x\n");
    let values = compose_all(&yaml, &Options::new()).unwrap_or_default();
    let Some(Value::Mapping(root)) = values.first() else {
        panic!("large merge: no mapping");
    };
    let Some(Value::Mapping(m)) = root.get_str("m") else {
        panic!("large merge: no m");
    };
    assert_eq!(m.len(), 200);
    assert_eq!(m.keys().next().and_then(Value::as_str), Some("k5"));
    assert_eq!(m.get_str("k5").and_then(Value::as_str), Some("x"));
    assert_eq!(dump(m.get_str("k6").unwrap_or(&Value::Null)), "6");
}
