//! Composer tests: CST to `Value` for scalars, collections, anchors and
//! aliases, tags, duplicate keys, limits and error locations.
//!
//! The test uses internal items of the composer, which the crate does not
//! export, so it compiles the defining modules directly; module names match
//! the crate's so `crate::yaml::...` paths inside them resolve. Failures name the
//! case and print the dump of the values (a test-only renderer, never
//! `Debug`).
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

macro_rules! ok {
    ($name:ident, $yaml:expr, $want:expr) => {
        #[test]
        fn $name() {
            let got = dump_all($yaml, &Options::new());
            assert!(
                got == $want,
                "case {}: got {got}, want {}",
                stringify!($name),
                $want
            );
        }
    };
}

macro_rules! sem {
    ($name:ident, $yaml:expr, $kind:ident, $line:expr, $col:expr) => {
        #[test]
        fn $name() {
            match fail($yaml) {
                YamlError::Semantic {
                    kind: SemanticKind::$kind,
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

// ---- scalar typing ---------------------------------------------------------

ok!(plain_string, "hello", "\"hello\"");
ok!(plain_int, "12", "12");
ok!(plain_negative_int, "-7", "-7");
ok!(plain_positive_int, "+7", "7");
ok!(octal_int, "0o17", "15");
ok!(hex_int, "0xFF", "255");
ok!(leading_zero_is_decimal, "0777", "777");
ok!(u64_max, "18446744073709551615", "18446744073709551615");
ok!(i64_min, "-9223372036854775808", "-9223372036854775808");
ok!(plain_float, "1.5", "1.5");
ok!(float_exponent, "1e3", "1000.0");
ok!(float_leading_dot, ".5", "0.5");
ok!(float_trailing_zero_is_float, "1.10", "1.1");
ok!(inf, ".inf", "{\"$float\": \"inf\"}");
ok!(neg_inf, "-.inf", "{\"$float\": \"-inf\"}");
ok!(nan, ".NaN", "{\"$float\": \"nan\"}");
ok!(bool_true, "true", "true");
ok!(bool_mixed_case, "[True, FALSE]", "[true, false]");
ok!(yes_is_a_string, "yes", "\"yes\"");
ok!(on_is_a_string, "[on, off, no]", "[\"on\", \"off\", \"no\"]");
ok!(
    null_forms,
    "[~, null, Null, NULL]",
    "[null, null, null, null]"
);
ok!(empty_value_is_null, "a:\nb: 1", "{\"a\": null, \"b\": 1}");
ok!(
    quoted_scalars_are_strings,
    "[\"12\", 'true', \"~\"]",
    "[\"12\", \"true\", \"~\"]"
);
ok!(double_quoted_escapes, "\"a\\tb\\n\"", "\"a\\tb\\n\"");
ok!(unicode_escape, "\"\\u00e9\"", "\"é\"");
ok!(single_quote_escape, "'it''s'", "\"it's\"");
ok!(plain_multiline_folds, "k: a\n  b\n", "{\"k\": \"a b\"}");
ok!(literal_block, "k: |\n  a\n  b\n", "{\"k\": \"a\\nb\\n\"}");
ok!(literal_strip, "k: |-\n  a\n  b\n", "{\"k\": \"a\\nb\"}");
ok!(literal_keep, "k: |+\n  a\n\n", "{\"k\": \"a\\n\\n\"}");
ok!(folded_block, "k: >\n  a\n  b\n", "{\"k\": \"a b\\n\"}");
ok!(
    block_scalar_is_a_string,
    "k: |\n  12\n",
    "{\"k\": \"12\\n\"}"
);
ok!(
    explicit_indentation_in_mapping,
    "k: |1\n  x\n",
    "{\"k\": \" x\\n\"}"
);
ok!(
    explicit_indentation_in_compact_mapping,
    "- k: |2\n    x\n",
    "[{\"k\": \"x\\n\"}]"
);
ok!(
    explicit_indentation_top_level,
    "--- |1\n  x\n",
    "\"  x\\n\""
);
ok!(
    crlf_in_plain_scalar_folds,
    "k: a\r\n  b\r\n",
    "{\"k\": \"a b\"}"
);

// ---- collections ----------------------------------------------------------

ok!(block_mapping, "a: 1\nb: x\n", "{\"a\": 1, \"b\": \"x\"}");
ok!(
    nested_mapping,
    "a:\n  b:\n    c: 1\n",
    "{\"a\": {\"b\": {\"c\": 1}}}"
);
ok!(block_sequence, "- 1\n- two\n- 3.5\n", "[1, \"two\", 3.5]");
ok!(
    sequence_of_mappings,
    "- a: 1\n  b: 2\n- c: 3\n",
    "[{\"a\": 1, \"b\": 2}, {\"c\": 3}]"
);
ok!(
    indentless_sequence,
    "a:\n- 1\n- 2\nb: 3\n",
    "{\"a\": [1, 2], \"b\": 3}"
);
ok!(
    flow_sequence,
    "[1, [2, 3], {a: b}]",
    "[1, [2, 3], {\"a\": \"b\"}]"
);
ok!(flow_mapping, "{a: 1, b: [x]}", "{\"a\": 1, \"b\": [\"x\"]}");
ok!(empty_flow_collections, "[[], {}]", "[[], {}]");
ok!(
    flow_key_without_value,
    "{a, b: c}",
    "{\"a\": null, \"b\": \"c\"}"
);
ok!(
    single_pair_in_sequence,
    "[a: b, c]",
    "[{\"a\": \"b\"}, \"c\"]"
);
ok!(explicit_key, "? a\n: b\n", "{\"a\": \"b\"}");
ok!(explicit_key_without_value, "? a\n", "{\"a\": null}");
ok!(complex_key, "? [a, b]\n: c\n", "{[\"a\", \"b\"]: \"c\"}");
ok!(empty_key, ": v\n", "{null: \"v\"}");
ok!(
    mapping_key_types,
    "1: a\ntrue: b\nnull: c\n",
    "{1: \"a\", true: \"b\", null: \"c\"}"
);
ok!(
    compact_nested_sequence,
    "- - a\n  - b\n- c\n",
    "[[\"a\", \"b\"], \"c\"]"
);
ok!(literal_in_sequence, "- |\n  a\n- b\n", "[\"a\\n\", \"b\"]");

// ---- documents --------------------------------------------------------------

ok!(two_documents, "a\n---\nb\n", "\"a\" | \"b\"");
ok!(document_end_marker, "a\n...\n---\nb\n", "\"a\" | \"b\"");
ok!(empty_explicit_document, "---\n", "null");
ok!(explicit_document_with_content, "--- a\n", "\"a\"");
ok!(
    comments_do_not_matter,
    "# top\na: 1 # one\n# mid\nb: 2\n",
    "{\"a\": 1, \"b\": 2}"
);

#[test]
fn empty_stream_has_no_documents() {
    assert!(compose_all("", &Options::new()).unwrap().is_empty());
}

#[test]
fn comment_only_stream_has_no_documents() {
    assert!(
        compose_all("# nothing\n\n", &Options::new())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn bom_is_ignored() {
    assert_eq!(dump_all("\u{feff}a: 1\n", &Options::new()), "{\"a\": 1}");
}

// ---- anchors and aliases ------------------------------------------------------

ok!(alias_to_scalar, "a: &x 1\nb: *x\n", "{\"a\": 1, \"b\": 1}");
ok!(
    alias_to_sequence,
    "a: &s [1, 2]\nb: *s\n",
    "{\"a\": [1, 2], \"b\": [1, 2]}"
);
ok!(
    alias_to_mapping,
    "a: &m {x: 1}\nb: *m\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"x\": 1}}"
);
ok!(
    alias_in_sequence,
    "- &a x\n- *a\n- *a\n",
    "[\"x\", \"x\", \"x\"]"
);
ok!(anchor_shadowing, "- &a 1\n- &a 2\n- *a\n", "[1, 2, 2]");
ok!(
    anchored_empty_node,
    "a: &x\nb: *x\n",
    "{\"a\": null, \"b\": null}"
);
ok!(
    anchored_string_alias_stays_string,
    "a: &x \"1\"\nb: *x\n",
    "{\"a\": \"1\", \"b\": \"1\"}"
);
ok!(
    anchor_on_block_collection_line_before,
    "a: &m\n  x: 1\nb: *m\n",
    "{\"a\": {\"x\": 1}, \"b\": {\"x\": 1}}"
);
ok!(
    alias_inside_flow,
    "- &a x\n- [*a, {k: *a}]\n",
    "[\"x\", [\"x\", {\"k\": \"x\"}]]"
);
ok!(alias_as_mapping_key, "&k key: 1\n? *k\n: 2\n", "<error>");
ok!(
    anchor_scope_is_the_document,
    "a: &x 1\n---\nb: *x\n",
    "<error>"
);

sem!(unknown_alias, "a: *x\n", UnknownAlias, 1, 4);
sem!(alias_before_anchor, "a: *x\nb: &x 1\n", UnknownAlias, 1, 4);
sem!(
    anchor_of_other_document,
    "a: &x 1\n---\nb: *x\n",
    UnknownAlias,
    3,
    4
);
sem!(recursive_flow_sequence, "&a [*a]\n", RecursiveAlias, 1, 5);
sem!(
    recursive_block_mapping,
    "a: &a\n  b: *a\n",
    RecursiveAlias,
    2,
    6
);
sem!(
    recursive_through_a_value,
    "&a {k: [x, *a]}\n",
    RecursiveAlias,
    1,
    12
);

#[test]
fn alias_to_a_closed_sibling_is_not_recursive() {
    assert_eq!(
        dump_all("[&a [x], *a]", &Options::new()),
        "[[\"x\"], [\"x\"]]"
    );
}

#[test]
fn tree_records_subtree_sizes_and_shares_alias_targets() {
    let options = Options::new();
    let cst = yaml::parser::parse_stream("[&a [x, y], *a]", options.limits()).unwrap();
    let document = cst
        .root()
        .unwrap()
        .child_nodes()
        .find(|n| n.kind() == NodeKind::Document)
        .unwrap();
    let tree = yaml::compose::build_tree(&cst, document, &options).unwrap();
    // root, inner sequence, x, y, alias
    assert_eq!(tree.nodes.len(), 5);
    assert_eq!(tree.root, 0);
    assert_eq!(tree.nodes[0].size, 1 + 3 + 3);
    assert_eq!(tree.nodes[1].size, 3);
    assert_eq!(tree.nodes[4].size, 3);
    assert_eq!(tree.produced, 7);
}

// ---- alias bombs and the budget ------------------------------------------------

fn bomb(levels: usize) -> String {
    let mut text = String::from("a0: &a0 [x, x]\n");
    for i in 1..levels {
        let prev = i - 1;
        text.push_str(&format!("a{i}: &a{i} [*a{prev}, *a{prev}]\n"));
    }
    text
}

#[test]
fn doubling_bomb_of_30_levels_hits_the_node_limit() {
    let text = bomb(30);
    match fail(&text) {
        YamlError::Limit {
            limit: LimitKind::Nodes,
            ..
        } => {}
        _ => panic!("expected the node limit"),
    }
}

#[test]
fn bomb_is_rejected_before_copying() {
    // 30 levels expand to about 4 * 2^30 nodes. The arena of the accepted
    // 15-level prefix stays tiny: aliases are references, not copies.
    let options = Options::new();
    let text = bomb(15);
    let cst = yaml::parser::parse_stream(&text, options.limits()).unwrap();
    let document = cst
        .root()
        .unwrap()
        .child_nodes()
        .find(|n| n.kind() == NodeKind::Document)
        .unwrap();
    let tree = yaml::compose::build_tree(&cst, document, &options).unwrap();
    assert!(tree.nodes.len() < 100);
    assert_eq!(tree.produced, (1 << 17) - 3);
}

#[test]
fn node_limit_boundary() {
    // [1, 2, 3] is four nodes.
    let at = with_limits(Limits::new().with_max_nodes(4));
    assert_eq!(dump_all("[1, 2, 3]", &at), "[1, 2, 3]");
    let below = with_limits(Limits::new().with_max_nodes(3));
    assert!(matches!(
        fail_with("[1, 2, 3]", &below),
        YamlError::Limit {
            limit: LimitKind::Nodes,
            ..
        }
    ));
}

#[test]
fn alias_expansion_counts_against_the_node_limit() {
    // [&a x, *a] is three nodes.
    let at = with_limits(Limits::new().with_max_nodes(3));
    assert_eq!(dump_all("[&a x, *a]", &at), "[\"x\", \"x\"]");
    let below = with_limits(Limits::new().with_max_nodes(2));
    match fail_with("[&a x, *a]", &below) {
        YamlError::Limit {
            limit: LimitKind::Nodes,
            at,
        } => assert_eq!((at.position.line, at.position.column), (1, 8)),
        _ => panic!("expected the node limit"),
    }
}

#[test]
fn alias_of_a_big_collection_is_rejected_by_size() {
    let options = with_limits(Limits::new().with_max_nodes(8));
    let text = "- &a [1, 2, 3]\n- *a\n- *a\n";
    assert!(matches!(
        fail_with(text, &options),
        YamlError::Limit {
            limit: LimitKind::Nodes,
            ..
        }
    ));
}

#[test]
fn depth_through_aliases_is_limited() {
    let text = "- &a [[x]]\n- [[*a]]\n";
    let four = with_limits(Limits::new().with_max_depth(4));
    assert!(matches!(
        fail_with(text, &four),
        YamlError::Limit {
            limit: LimitKind::Depth,
            ..
        }
    ));
    let five = with_limits(Limits::new().with_max_depth(5));
    assert_eq!(dump_all(text, &five), "[[[\"x\"]], [[[[\"x\"]]]]]");
}

#[test]
fn copied_scalar_bytes_are_limited() {
    let big = "x".repeat(1000);
    let one_alias = format!("[&a \"{big}\", *a]");
    let two_aliases = format!("[&a \"{big}\", *a, *a]");
    let options = with_limits(Limits::new().with_max_bytes(1500));
    assert!(compose_all(&one_alias, &options).is_ok());
    assert!(matches!(
        fail_with(&two_aliases, &options),
        YamlError::Limit {
            limit: LimitKind::ScalarBytes,
            ..
        }
    ));
}

#[test]
fn scalar_byte_limit_applies_to_decoding() {
    let options = with_limits(Limits::new().with_max_scalar_bytes(3));
    assert_eq!(dump_all("abc", &options), "\"abc\"");
    for text in ["abcd", "\"abcd\"", "'abcd'", "|\n abcd\n"] {
        assert!(
            matches!(
                fail_with(text, &options),
                YamlError::Limit {
                    limit: LimitKind::ScalarBytes,
                    ..
                }
            ),
            "case {text:?}"
        );
    }
}

#[test]
fn nesting_at_the_depth_limit_composes() {
    let depth = 64;
    let text = format!("{}x{}", "[".repeat(depth), "]".repeat(depth));
    let values = compose_all(&text, &Options::new()).unwrap();
    assert_eq!(values.len(), 1);
}

#[test]
fn deep_nesting_does_not_recurse() {
    // The build is iterative: 2500 levels reach the composition cap without
    // recursing, whatever max_depth says.
    let depth = 2500;
    let text = format!("{}x{}", "[".repeat(depth), "]".repeat(depth));
    let options = with_limits(Limits::new().with_max_depth(5000));
    assert!(matches!(
        fail_with(&text, &options),
        YamlError::Limit {
            limit: LimitKind::Depth,
            ..
        }
    ));
}

#[test]
fn composing_caps_the_depth_at_max_compose_depth() {
    let cap = Limits::MAX_COMPOSE_DEPTH;
    let options = with_limits(Limits::new().with_max_depth(usize::MAX));
    let at = format!("{}x{}", "[".repeat(cap), "]".repeat(cap));
    let over = format!("{}x{}", "[".repeat(cap + 1), "]".repeat(cap + 1));
    assert_eq!(compose_all(&at, &options).unwrap().len(), 1);
    assert!(matches!(
        fail_with(&over, &options),
        YamlError::Limit {
            limit: LimitKind::Depth,
            ..
        }
    ));
}

// ---- tags --------------------------------------------------------------------

ok!(tag_str_on_number, "!!str 12", "\"12\"");
ok!(tag_int_on_quoted, "!!int \"12\"", "12");
ok!(tag_float_on_integer_text, "!!float 1", "1.0");
ok!(tag_bool, "!!bool true", "true");
ok!(tag_null, "!!null ~", "null");
ok!(tag_str_on_empty, "!!str", "\"\"");
ok!(tag_seq_on_sequence, "!!seq [a]", "[\"a\"]");
ok!(tag_map_on_mapping, "!!map {a: b}", "{\"a\": \"b\"}");
ok!(tag_map_on_block_mapping, "!!map\na: b\n", "{\"a\": \"b\"}");
ok!(non_specific_tag_forces_string, "! 12", "\"12\"");
ok!(
    local_tag_is_kept,
    "!foo bar",
    "{\"$tag\": \"!foo\", \"$value\": \"bar\"}"
);
ok!(
    reference_tag_on_sequence,
    "!reference [a, b]",
    "{\"$tag\": \"!reference\", \"$value\": [\"a\", \"b\"]}"
);
ok!(
    reference_tag_as_sequence_item,
    "script:\n  - !reference [.base, script]\n  - echo\n",
    "{\"script\": [{\"$tag\": \"!reference\", \"$value\": [\".base\", \"script\"]}, \"echo\"]}"
);
ok!(
    reference_tag_as_mapping_value,
    "a: !reference [.x, y]\n",
    "{\"a\": {\"$tag\": \"!reference\", \"$value\": [\".x\", \"y\"]}}"
);
ok!(
    unknown_core_tag_is_kept,
    "!!foo bar",
    "{\"$tag\": \"tag:yaml.org,2002:foo\", \"$value\": \"bar\"}"
);
ok!(
    unknown_tag_on_number_is_a_string,
    "!x 12",
    "{\"$tag\": \"!x\", \"$value\": \"12\"}"
);
ok!(
    verbatim_core_tag_is_interpreted,
    "!<tag:yaml.org,2002:int> \"12\"",
    "12"
);
ok!(
    verbatim_local_tag,
    "!<!foo> bar",
    "{\"$tag\": \"!foo\", \"$value\": \"bar\"}"
);
ok!(
    tag_directive_named_handle,
    "%TAG !e! tag:example.com,2000:\n---\n!e!x 1\n",
    "{\"$tag\": \"tag:example.com,2000:x\", \"$value\": \"1\"}"
);
ok!(
    tag_directive_redefines_secondary_handle,
    "%TAG !! tag:example.com,2000:\n---\n!!str 1\n",
    "{\"$tag\": \"tag:example.com,2000:str\", \"$value\": \"1\"}"
);
ok!(
    tag_directive_redefines_primary_handle,
    "%TAG ! tag:e,2000:\n---\n!x 1\n",
    "{\"$tag\": \"tag:e,2000:x\", \"$value\": \"1\"}"
);
ok!(
    tag_directive_applies_to_its_document_only,
    "%TAG !e! tag:a:\n---\n!e!x 1\n---\n!!str 2\n",
    "{\"$tag\": \"tag:a:x\", \"$value\": \"1\"} | \"2\""
);
ok!(
    tag_suffix_is_percent_decoded,
    "!a%41 x",
    "{\"$tag\": \"!aA\", \"$value\": \"x\"}"
);
ok!(tag_on_key, "!!str 1: x\n", "{\"1\": \"x\"}");
ok!(anchor_and_tag, "&a !!str 1\n", "\"1\"");
ok!(
    alias_keeps_the_tag_of_its_target,
    "a: &x !foo 1\nb: *x\n",
    "{\"a\": {\"$tag\": \"!foo\", \"$value\": \"1\"}, \"b\": {\"$tag\": \"!foo\", \"$value\": \"1\"}}"
);
ok!(
    yaml_1_1_directive_keeps_core_schema,
    "%YAML 1.1\n---\n[yes, 0777, 0b1]\n",
    "[\"yes\", 777, \"0b1\"]"
);

sem!(tag_int_mismatch, "!!int abc", TagMismatch, 1, 7);
sem!(tag_bool_mismatch, "!!bool yes", TagMismatch, 1, 8);
sem!(tag_null_mismatch, "!!null x", TagMismatch, 1, 8);
sem!(tag_float_mismatch, "!!float x", TagMismatch, 1, 9);
sem!(tag_map_on_scalar, "!!map x", TagMismatch, 1, 7);
sem!(tag_seq_on_mapping, "!!seq {a: b}", TagMismatch, 1, 7);
sem!(tag_map_on_sequence, "!!map [a]", TagMismatch, 1, 7);
sem!(tag_int_on_sequence, "!!int [1]", TagMismatch, 1, 7);
sem!(tag_str_on_mapping, "!!str {a: b}", TagMismatch, 1, 7);
sem!(
    tag_mismatch_inside_a_collection,
    "a:\n  b: !!int x\n",
    TagMismatch,
    2,
    12
);

// ---- integer overflow ------------------------------------------------------------

sem!(
    integer_above_u64,
    "a: 18446744073709551616\n",
    IntegerOutOfRange,
    1,
    4
);
sem!(
    integer_below_i64,
    "-9223372036854775809",
    IntegerOutOfRange,
    1,
    1
);
sem!(
    hex_integer_above_u64,
    "0x1FFFFFFFFFFFFFFFF",
    IntegerOutOfRange,
    1,
    1
);
sem!(
    tagged_integer_above_u64,
    "!!int 99999999999999999999",
    IntegerOutOfRange,
    1,
    7
);

#[test]
fn quoted_big_integer_is_a_string() {
    assert_eq!(
        dump_all("\"99999999999999999999\"", &Options::new()),
        "\"99999999999999999999\""
    );
}

// ---- duplicate keys -----------------------------------------------------------------

sem!(duplicate_key, "a: 1\na: 2\n", DuplicateKey, 2, 1);
sem!(duplicate_key_in_flow, "{a: 1, a: 2}", DuplicateKey, 1, 8);
sem!(duplicate_integer_keys, "1: a\n0x1: b\n", DuplicateKey, 2, 1);
sem!(duplicate_null_keys, "null: 1\n~: 2\n", DuplicateKey, 2, 1);
sem!(
    duplicate_complex_keys,
    "? [a]\n: 1\n? [a]\n: 2\n",
    DuplicateKey,
    3,
    3
);
sem!(
    duplicate_key_through_an_alias,
    "&k key: 1\n*k : 2\n",
    DuplicateKey,
    2,
    1
);
sem!(
    duplicate_key_in_a_nested_mapping,
    "o:\n  x: 1\n  x: 2\n",
    DuplicateKey,
    3,
    3
);

#[test]
fn last_wins_keeps_the_first_position() {
    let options = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
    assert_eq!(
        dump_all("a: 1\nb: 2\na: 3\n", &options),
        "{\"a\": 3, \"b\": 2}"
    );
}

#[test]
fn last_wins_accepts_duplicates_in_flow_mappings() {
    let options = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
    assert_eq!(dump_all("{a: 1, a: 2}", &options), "{\"a\": 2}");
}

#[test]
fn keys_of_different_types_are_distinct() {
    assert_eq!(
        dump_all("1: a\n\"1\": b\n1.0: c\n", &Options::new()),
        "{1: \"a\", \"1\": \"b\", 1.0: \"c\"}"
    );
}

// ---- merge-key marking (the merge itself is in tests/yaml_merge.rs) -----------------------

#[test]
fn merge_key_is_ordinary_when_disabled() {
    let options = Options::new().with_merge_keys(false);
    assert_eq!(
        dump_all("x: &x {b: 1}\nc:\n  <<: *x\n", &options),
        "{\"x\": {\"b\": 1}, \"c\": {\"<<\": {\"b\": 1}}}"
    );
}

#[test]
fn quoted_merge_key_is_ordinary() {
    assert_eq!(
        dump_all("\"<<\": 1\n'<<2': 2\n", &Options::new()),
        "{\"<<\": 1, \"<<2\": 2}"
    );
}

#[test]
fn tagged_merge_key_is_ordinary() {
    assert_eq!(dump_all("!!str <<: 1\n", &Options::new()), "{\"<<\": 1}");
}

#[test]
fn merge_marker_as_a_value_is_ordinary() {
    assert_eq!(dump_all("a: <<\n", &Options::new()), "{\"a\": \"<<\"}");
}

// ---- errors from decoding ------------------------------------------------------------

#[test]
fn bad_escape_is_a_syntax_error() {
    // The scanner rejects it while parsing; the composer never sees it.
    assert!(matches!(
        fail("\"\\q\""),
        YamlError::Syntax {
            kind: SyntaxKind::InvalidEscape,
            ..
        }
    ));
}

#[test]
fn undefined_tag_handle_is_rejected() {
    assert!(matches!(
        fail("!e!x 1"),
        YamlError::Syntax {
            kind: SyntaxKind::UndefinedTagHandle,
            ..
        }
    ));
}

// ---- errors carry no input text ----------------------------------------------------

#[test]
fn errors_are_value_free() {
    let cases = [
        format!("{SECRET}: 1\n{SECRET}: 2\n"),
        format!("a: *{SECRET}\n"),
        format!("&{SECRET} [*{SECRET}]\n"),
        format!("!!int {SECRET}\n"),
        format!("!!map {SECRET}\n"),
        format!("{SECRET}: 18446744073709551616\n"),
        format!("&{SECRET} x\n---\n*{SECRET}\n"),
        format!("<<: {SECRET}\n"),
    ];
    for (n, text) in cases.iter().enumerate() {
        let error = fail(text);
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains(SECRET), "case {n}: error shows input");
        assert!(!shown.contains("S3CR3T"), "case {n}: error shows input");
    }
}

#[test]
fn tree_debug_shows_counts_only() {
    let options = Options::new();
    let text = format!("{SECRET}: {SECRET}\n");
    let cst = yaml::parser::parse_stream(&text, options.limits()).unwrap();
    let document = cst
        .root()
        .unwrap()
        .child_nodes()
        .find(|n| n.kind() == NodeKind::Document)
        .unwrap();
    let tree = yaml::compose::build_tree(&cst, document, &options).unwrap();
    let shown = format!("{tree:?}");
    assert!(!shown.contains("S3CR3T"));
    assert!(shown.contains("nodes"));
}

#[test]
fn value_debug_of_composed_values_is_redacted() {
    let values = compose_all(&format!("{SECRET}: [{SECRET}]\n"), &Options::new()).unwrap();
    let shown = format!("{:?}", values[0]);
    assert!(!shown.contains("S3CR3T"));
}

// ---- determinism and shape -------------------------------------------------------------

#[test]
fn composing_twice_gives_equal_values() {
    let text = "a: &x [1, 2]\nb: *x\nc: {d: e}\n";
    let first = compose_all(text, &Options::new()).unwrap();
    let second = compose_all(text, &Options::new()).unwrap();
    assert!(first == second);
}

#[test]
fn mapping_keeps_source_order() {
    assert_eq!(
        dump_all("z: 1\ny: 2\nx: 3\n", &Options::new()),
        "{\"z\": 1, \"y\": 2, \"x\": 3}"
    );
}

#[test]
fn many_keys_use_the_index_and_keep_order() {
    let mut text = String::new();
    for i in 0..200 {
        text.push_str(&format!("k{i}: {i}\n"));
    }
    let values = compose_all(&text, &Options::new()).unwrap();
    let map = values[0].as_mapping().unwrap();
    assert_eq!(map.len(), 200);
    assert_eq!(
        map.get_str("k137")
            .and_then(Value::as_number)
            .and_then(|n| n.as_i64()),
        Some(137)
    );
    assert_eq!(dump(map.keys().next().unwrap()), "\"k0\"");
}

#[test]
fn many_duplicate_keys_are_found() {
    let mut text = String::new();
    for i in 0..200 {
        text.push_str(&format!("k{i}: {i}\n"));
    }
    text.push_str("k42: again\n");
    assert!(matches!(
        fail(&text),
        YamlError::Semantic {
            kind: SemanticKind::DuplicateKey,
            ..
        }
    ));
}

#[test]
fn many_documents_compose_in_order() {
    let mut text = String::new();
    for i in 0..50 {
        text.push_str(&format!("---\nn: {i}\n"));
    }
    let values = compose_all(&text, &Options::new()).unwrap();
    assert_eq!(values.len(), 50);
    assert_eq!(dump(&values[49]), "{\"n\": 49}");
}

#[test]
fn error_in_a_later_document_is_reported() {
    match fail("a: 1\n---\nb: *x\n") {
        YamlError::Semantic {
            kind: SemanticKind::UnknownAlias,
            at,
        } => assert_eq!(at.position.line, 3),
        _ => panic!("wrong error"),
    }
}

#[test]
fn gitlab_style_document() {
    let text = "\
.base: &base
  image: rust:1
  script:
    - 'echo \"a: b\"'
job:
  stage: test
  rules:
    - if: '$CI_COMMIT_BRANCH == \"dev\"'
  needs: []
  script:
    - !reference [.base, script]
    - |
      cargo test
";
    let got = dump_all(text, &Options::new());
    assert_eq!(
        got,
        "{\".base\": {\"image\": \"rust:1\", \"script\": [\"echo \\\"a: b\\\"\"]}, \
         \"job\": {\"stage\": \"test\", \"rules\": [{\"if\": \"$CI_COMMIT_BRANCH == \\\"dev\\\"\"}], \
         \"needs\": [], \"script\": [{\"$tag\": \"!reference\", \"$value\": [\".base\", \"script\"]}, \"cargo test\\n\"]}}"
    );
}
