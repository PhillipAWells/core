//! Limits and multi-document behaviour of the typed layer: boundaries on both
//! sides for every budget, the text-origin limits inherited from the composer,
//! the document stream contract and the `Options` policies seen through typed
//! reads.

// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![cfg(feature = "yaml-serde")]

use std::collections::BTreeMap;

use pawells_core::yaml::{
    DataKind, DeError, DocumentDeserializers, DuplicateKeys, LimitKind, Limits, Mapping, Options,
    SemanticKind, SerError, SerKind, Stream, Tag, Tagged, Value, YamlError, from_str, from_str_all,
    from_str_with, from_value, from_value_with, to_value, to_value_with,
};
use serde::Deserialize;
use serde::de::{DeserializeSeed, IgnoredAny, Visitor};
use serde::ser::{Serialize, SerializeSeq, Serializer};

/// A stack large enough for the deepest accepted nesting (256 levels).
const STACK: usize = 64 * 1024 * 1024;

fn on_big_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(f)
        .expect("spawns")
        .join()
        .expect("joins")
}

fn nested_value(levels: usize) -> Value {
    let mut value = Value::Null;
    for _ in 0..levels {
        value = Value::Sequence(vec![value]);
    }
    value
}

/// A value that serializes as `levels` nested one-element sequences around a unit.
struct Nest(usize);

impl Serialize for Nest {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0 == 0 {
            return serializer.serialize_unit();
        }
        let mut seq = serializer.serialize_seq(Some(1))?;
        seq.serialize_element(&Nest(self.0 - 1))?;
        seq.end()
    }
}

fn flow_nest(levels: usize) -> String {
    format!("{}{}\n", "[".repeat(levels), "]".repeat(levels))
}

fn limits_options(limits: Limits) -> Options {
    Options::new().with_limits(limits)
}

fn data_kind<T: std::fmt::Debug>(result: Result<T, DeError>) -> Option<DataKind> {
    result.expect_err("an error").kind()
}

fn yaml_limit<T: std::fmt::Debug>(result: Result<T, DeError>) -> LimitKind {
    match result.expect_err("an error") {
        DeError::Yaml(YamlError::Limit { limit, .. }) => limit,
        other => panic!("not a limit error: {other}"),
    }
}

// ---- depth ----

#[test]
fn from_str_depth_boundary() {
    assert!(from_str::<IgnoredAny>(&flow_nest(64)).is_ok());
    assert_eq!(
        yaml_limit(from_str::<IgnoredAny>(&flow_nest(65))),
        LimitKind::Depth
    );
}

#[test]
fn from_value_depth_boundary() {
    assert!(from_value::<IgnoredAny>(&nested_value(64)).is_ok());
    assert_eq!(
        data_kind(from_value::<IgnoredAny>(&nested_value(65))),
        Some(DataKind::Limit(LimitKind::Depth))
    );
}

#[test]
fn to_value_depth_boundary() {
    assert_eq!(to_value(&Nest(64)), Ok(nested_value(64)));
    assert_eq!(
        to_value(&Nest(65)),
        Err(SerError::Serialize {
            kind: SerKind::Limit(LimitKind::Depth)
        })
    );
}

#[test]
fn raised_max_depth_is_capped_at_256_for_values() {
    let (read_ok, read_over, write_ok, write_over) = on_big_stack(|| {
        let limits = Limits::new()
            .with_max_depth(1_000_000)
            .with_max_nodes(10_000_000);
        (
            from_value_with::<IgnoredAny>(&nested_value(256), &limits).is_ok(),
            from_value_with::<IgnoredAny>(&nested_value(257), &limits),
            to_value_with(&Nest(256), &limits).is_ok(),
            to_value_with(&Nest(257), &limits),
        )
    });
    assert!(read_ok);
    assert_eq!(
        data_kind(read_over),
        Some(DataKind::Limit(LimitKind::Depth))
    );
    assert!(write_ok);
    assert_eq!(
        write_over.map(|_| ()),
        Err(SerError::Serialize {
            kind: SerKind::Limit(LimitKind::Depth)
        })
    );
}

#[test]
fn lowered_max_depth_applies() {
    let limits = Limits::new().with_max_depth(2);
    assert!(from_value_with::<IgnoredAny>(&nested_value(2), &limits).is_ok());
    assert!(from_value_with::<IgnoredAny>(&nested_value(3), &limits).is_err());
    assert!(to_value_with(&Nest(2), &limits).is_ok());
    assert!(to_value_with(&Nest(3), &limits).is_err());
    let options = limits_options(limits);
    assert!(from_str_with::<IgnoredAny>(&flow_nest(2), &options).is_ok());
    assert_eq!(
        yaml_limit(from_str_with::<IgnoredAny>(&flow_nest(3), &options)),
        LimitKind::Depth
    );
}

// ---- directly nested tags on read ----

/// `links` tags around `value`, built without recursion.
fn tags_around(links: usize, mut value: Value) -> Value {
    for _ in 0..links {
        value = Value::Tagged(Box::new(Tagged::new(Tag::new("!t"), value)));
    }
    value
}

fn lists_around(levels: usize, mut value: Value) -> Value {
    for _ in 0..levels {
        value = Value::Sequence(vec![value]);
    }
    value
}

#[test]
fn a_very_deep_tag_chain_is_a_depth_error_on_read() {
    let (value, tagged, raised) = std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let chain = tags_around(100_000, Value::Null);
            let raised = Limits::new().with_max_depth(1_000_000);
            let read = (
                data_kind(from_value::<Value>(&chain)),
                data_kind(from_value::<Tagged>(&chain)),
                data_kind(from_value_with::<Value>(&chain, &raised)),
            );
            // Dropping the chain recurses once per link.
            std::mem::forget(chain);
            read
        })
        .expect("spawns")
        .join()
        .expect("joins");
    let depth = Some(DataKind::Limit(LimitKind::Depth));
    assert_eq!((value, tagged, raised), (depth, depth, depth));
}

/// `to_value_with` and `from_value_with` accept exactly the same nesting: the
/// value `fits` reads back from what was written, and `over` fails both ways.
#[track_caller]
fn assert_same_boundary(limits: &Limits, fits: &Value, over: &Value) {
    let written = to_value_with(fits, limits).expect("writes at the limit");
    assert_eq!(&written, fits);
    assert_eq!(
        from_value_with::<Value>(&written, limits).as_ref(),
        Ok(fits)
    );
    assert_eq!(
        to_value_with(over, limits).map(drop),
        Err(SerError::Serialize {
            kind: SerKind::Limit(LimitKind::Depth)
        })
    );
    assert_eq!(
        data_kind(from_value_with::<Value>(over, limits)),
        Some(DataKind::Limit(LimitKind::Depth))
    );
}

#[test]
fn what_is_written_reads_back_under_the_same_limits() {
    let null = || Value::Null;
    let defaults = Limits::new();
    // The outermost tag is free; 64 more fill the default depth.
    assert_same_boundary(
        &defaults,
        &tags_around(65, null()),
        &tags_around(66, null()),
    );
    assert_same_boundary(
        &Limits::new().with_max_depth(0),
        &tags_around(1, null()),
        &tags_around(2, null()),
    );
    // Tags and sequences share the depth, in either order.
    assert_same_boundary(
        &defaults,
        &lists_around(32, tags_around(33, null())),
        &lists_around(32, tags_around(34, null())),
    );
    assert_same_boundary(
        &defaults,
        &tags_around(33, lists_around(32, null())),
        &tags_around(33, lists_around(33, null())),
    );
    // A nested tag in a key counts from the level of its mapping.
    let keyed = |links| {
        let mut map = Mapping::new();
        map.insert(tags_around(links, Value::Null), tags_around(1, Value::Null));
        Value::Mapping(map)
    };
    assert_same_boundary(&Limits::new().with_max_depth(2), &keyed(2), &keyed(3));
    // Siblings do not accumulate.
    let siblings = Value::Sequence(vec![tags_around(2, null()); 8]);
    assert_same_boundary(
        &Limits::new().with_max_depth(2),
        &siblings,
        &Value::Sequence(vec![siblings.clone()]),
    );
}

#[test]
fn what_is_written_reads_back_at_the_ceiling() {
    on_big_stack(|| {
        let limits = Limits::new().with_max_depth(1_000_000);
        assert_same_boundary(
            &limits,
            &tags_around(257, Value::Null),
            &tags_around(258, Value::Null),
        );
        let tagged = tags_around(257, Value::Null);
        assert!(from_value_with::<Tagged>(&tagged, &limits).is_ok());
    });
}

#[test]
fn the_node_budget_of_a_write_is_enough_to_read_back() {
    // `to_value_with` counts three values for this and `from_value_with` two.
    let value = tags_around(1, Value::from("a"));
    let limits = Limits::new().with_max_nodes(3);
    let written = to_value_with(&value, &limits).expect("writes");
    assert!(from_value_with::<Value>(&written, &limits).is_ok());
}

// ---- wrappers on read ----

/// A target that reads the same node again without end.
#[derive(Debug, Deserialize)]
#[allow(dead_code)] // The field is only a type to read into.
struct Endless(Option<Box<Endless>>);

#[test]
fn a_self_wrapping_target_is_a_depth_error() {
    on_big_stack(|| {
        let depth = Some(DataKind::Limit(LimitKind::Depth));
        assert_eq!(data_kind(from_str::<Endless>("x\n")), depth);
        assert_eq!(data_kind(from_value::<Endless>(&Value::from("x"))), depth);
        // A null ends the chain at once.
        assert!(from_str::<Endless>("~\n").is_ok());
    });
}

#[test]
fn the_wrappers_of_siblings_do_not_add_up_on_read() {
    let text = "- 1\n".repeat(2000);
    let items: Vec<Option<Option<u8>>> = from_str(&text).expect("reads");
    assert_eq!(items.len(), 2000);
}

/// More wrappers than the ceiling of 1024, yet a bounded number.
const LINKS: usize = 2000;

/// A target that reads the same node as an `Option` [`LINKS`] times and then
/// ignores it, so it ends even where no wrapper is counted.
struct Links;

impl<'de> Deserialize<'de> for Links {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Link(LINKS).deserialize(deserializer)
    }
}

/// The number of wrappers still to read.
struct Link(usize);

impl<'de> DeserializeSeed<'de> for Link {
    type Value = Links;

    fn deserialize<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Links, D::Error> {
        if self.0 == 0 {
            IgnoredAny::deserialize(deserializer)?;
            return Ok(Links);
        }
        deserializer.deserialize_option(self)
    }
}

impl<'de> Visitor<'de> for Link {
    type Value = Links;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a chain of options")
    }

    fn visit_some<D: serde::Deserializer<'de>>(self, deserializer: D) -> Result<Links, D::Error> {
        Link(self.0 - 1).deserialize(deserializer)
    }
}

#[derive(Deserialize)]
#[serde(tag = "t", content = "c")]
enum Adjacent {
    A(#[allow(dead_code)] Links), // Only a type to read into.
}

/// Pins the limitation of R315: serde buffers content that precedes its tag.
#[test]
fn adjacently_tagged_content_before_the_tag_is_not_counted() {
    on_big_stack(|| {
        let counted = from_str::<Adjacent>("t: A\nc: x\n").map(drop);
        assert_eq!(data_kind(counted), Some(DataKind::Limit(LimitKind::Depth)));
        assert!(from_str::<Adjacent>("c: x\nt: A\n").is_ok());
    });
}

// ---- nodes and scalar bytes ----

#[test]
fn from_value_node_boundary() {
    // A sequence of three values is four nodes.
    let value = Value::Sequence(vec![Value::Null, Value::Null, Value::Null]);
    assert!(from_value_with::<IgnoredAny>(&value, &Limits::new().with_max_nodes(4)).is_ok());
    assert_eq!(
        data_kind(from_value_with::<IgnoredAny>(
            &value,
            &Limits::new().with_max_nodes(3)
        )),
        Some(DataKind::Limit(LimitKind::Nodes))
    );
}

#[test]
fn to_value_node_boundary() {
    let items = vec![1_u8, 2, 3];
    assert!(to_value_with(&items, &Limits::new().with_max_nodes(4)).is_ok());
    assert_eq!(
        to_value_with(&items, &Limits::new().with_max_nodes(3)),
        Err(SerError::Serialize {
            kind: SerKind::Limit(LimitKind::Nodes)
        })
    );
}

#[test]
fn scalar_byte_boundary_for_values() {
    let limits = Limits::new().with_max_scalar_bytes(3);
    assert!(from_value_with::<String>(&Value::from("abc"), &limits).is_ok());
    assert_eq!(
        data_kind(from_value_with::<String>(&Value::from("abcd"), &limits)),
        Some(DataKind::Limit(LimitKind::ScalarBytes))
    );
    assert!(to_value_with("abc", &limits).is_ok());
    assert_eq!(
        to_value_with("abcd", &limits),
        Err(SerError::Serialize {
            kind: SerKind::Limit(LimitKind::ScalarBytes)
        })
    );
}

#[test]
fn text_origin_limits_are_the_composers() {
    let options = limits_options(Limits::new().with_max_scalar_bytes(3));
    assert_eq!(
        from_str_with::<String>("abc\n", &options).as_deref(),
        Ok("abc")
    );
    assert_eq!(
        yaml_limit(from_str_with::<String>("abcd\n", &options)),
        LimitKind::ScalarBytes
    );
    let options = limits_options(Limits::new().with_max_nodes(3));
    assert!(from_str_with::<IgnoredAny>("[1, 2]\n", &options).is_ok());
    assert_eq!(
        yaml_limit(from_str_with::<IgnoredAny>("[1, 2, 3]\n", &options)),
        LimitKind::Nodes
    );
    let options = limits_options(Limits::new().with_max_bytes(4));
    assert_eq!(
        yaml_limit(from_str_with::<IgnoredAny>("a: 1234567\n", &options)),
        LimitKind::Bytes
    );
}

#[test]
fn alias_bomb_hits_the_node_limit_at_the_default() {
    // Each level holds ten references to the level before: 10^8 nodes if expanded.
    let mut text = String::from("l0: &l0 [x, x, x, x, x, x, x, x, x, x]\n");
    for level in 1..8 {
        let refs = vec![format!("*l{}", level - 1); 10].join(", ");
        text.push_str(&format!("l{level}: &l{level} [{refs}]\n"));
    }
    assert_eq!(yaml_limit(from_str::<IgnoredAny>(&text)), LimitKind::Nodes);
}

#[test]
fn tag_bytes_behind_aliases_count_against_the_copy_budget() {
    // Each alias copies a 100-byte tag and the scalar `x`: 99 copies fit
    // into 10 000 bytes, 100 do not.
    let tag = "t".repeat(100);
    let options = limits_options(Limits::new().with_max_bytes(99 * 101 + 1));
    for head in [
        format!(
            "- &a !<{tag}> x
"
        ),
        format!(
            "- &a !<{tag}> [x]
"
        ),
    ] {
        let fits = format!(
            "{head}{}",
            "- *a
"
            .repeat(99)
        );
        let over = format!(
            "{head}{}",
            "- *a
"
            .repeat(100)
        );
        let value = from_str_with::<Value>(&fits, &options).expect("99 copies fit");
        assert_eq!(value.as_sequence().map(<[Value]>::len), Some(100));
        assert_eq!(
            yaml_limit(from_str_with::<Value>(&over, &options)),
            LimitKind::ScalarBytes
        );
        assert_eq!(
            yaml_limit(from_str_with::<Vec<String>>(&over, &options)),
            LimitKind::ScalarBytes
        );
        assert_eq!(
            yaml_limit(from_str_all::<Vec<IgnoredAny>>(&over, &options)),
            LimitKind::ScalarBytes
        );
    }
}

/// A doubling alias bomb of `levels` levels: `2^(levels + 2) - 3` nodes.
fn doubling_bomb(levels: usize) -> String {
    let mut text = String::from(
        "a0: &a0 [x, x]
",
    );
    for i in 1..levels {
        let prev = i - 1;
        text.push_str(&format!(
            "a{i}: &a{i} [*a{prev}, *a{prev}]
"
        ));
    }
    text
}

#[test]
fn the_node_budget_spans_the_documents_of_from_str_all() {
    // 524 285 nodes per document: one fits the default 1 000 000, two do not.
    let one = doubling_bomb(17);
    assert!(from_str::<IgnoredAny>(&one).is_ok());
    let two = format!(
        "{one}---
{one}"
    );
    assert_eq!(
        yaml_limit(from_str_all::<Value>(&two, &Options::new())),
        LimitKind::Nodes
    );
    assert_eq!(
        yaml_limit(from_str_all::<IgnoredAny>(&two, &Options::new())),
        LimitKind::Nodes
    );
}

#[test]
fn document_deserializers_share_the_node_budget() {
    // Three documents of three nodes each.
    let text = "[1, 2]
---
[3, 4]
---
[5, 6]
";
    let fits = limits_options(Limits::new().with_max_nodes(9));
    let all: Vec<Vec<u8>> = from_str_all(text, &fits).expect("nine nodes fit");
    assert_eq!(all, [[1, 2], [3, 4], [5, 6]]);
    let over = limits_options(Limits::new().with_max_nodes(8));
    assert_eq!(
        yaml_limit(from_str_all::<Vec<u8>>(text, &over)),
        LimitKind::Nodes
    );
    let stream = Stream::parse(text, &over).expect("parses");
    let mut documents = DocumentDeserializers::new(&stream);
    for _ in 0..2 {
        let document = documents.next().expect("document");
        assert!(Vec::<u8>::deserialize(document).is_ok());
    }
    let third = documents.next().expect("third");
    assert_eq!(yaml_limit(Vec::<u8>::deserialize(third)), LimitKind::Nodes);
    // A fresh iterator has a fresh budget.
    let first = DocumentDeserializers::new(&stream).next().expect("first");
    assert!(Vec::<u8>::deserialize(first).is_ok());
}

#[test]
fn composing_caps_the_depth_whatever_max_depth_says() {
    let options = limits_options(Limits::new().with_max_depth(usize::MAX));
    let over = flow_nest(Limits::MAX_COMPOSE_DEPTH + 1);
    assert_eq!(
        yaml_limit(from_str_with::<IgnoredAny>(&over, &options)),
        LimitKind::Depth
    );
}

// ---- multi-document ----

#[test]
fn zero_documents() {
    for text in ["", "# nothing\n", "\n\n"] {
        match from_str::<IgnoredAny>(text).expect_err("no document") {
            DeError::Yaml(YamlError::Semantic { kind, .. }) => {
                assert_eq!(kind, SemanticKind::ExpectedOneDocument);
            }
            other => panic!("unexpected error: {other}"),
        }
        let all = from_str_all::<IgnoredAny>(text, &Options::new()).expect("reads");
        assert!(all.is_empty());
    }
}

#[test]
fn several_documents_in_order() {
    let all: Vec<u32> = from_str_all("1\n---\n2\n---\n3\n", &Options::new()).expect("reads");
    assert_eq!(all, [1, 2, 3]);
    assert!(from_str::<u32>("1\n---\n2\n").is_err());
}

#[test]
fn error_in_document_two_leaves_document_one_readable() {
    let stream = Stream::parse("1\n---\nnot a number\n---\n3\n", &Options::new()).expect("parses");
    let mut documents = DocumentDeserializers::new(&stream);
    let first = documents.next().expect("first");
    assert_eq!(u32::deserialize(first).expect("first reads"), 1);
    let second = documents.next().expect("second");
    let error = u32::deserialize(second).expect_err("second fails");
    assert!(error.kind().is_some());
    assert_eq!(error.location().expect("located").position.line, 3);
    let third = documents.next().expect("third");
    assert_eq!(u32::deserialize(third).expect("third reads"), 3);
}

#[test]
fn from_str_all_stops_at_the_first_error() {
    let error = from_str_all::<u32>("1\n---\nx\n---\n[\n", &Options::new()).expect_err("fails");
    // The parser rejects the whole text before any typed read.
    assert!(matches!(error, DeError::Yaml(YamlError::Syntax { .. })));
    let error = from_str_all::<u32>("1\n---\nx\n---\ny\n", &Options::new()).expect_err("fails");
    assert!(error.kind().is_some());
    assert_eq!(error.location().expect("located").position.line, 3);
}

#[test]
fn a_document_is_composed_only_when_used() {
    let options = limits_options(Limits::new().with_max_nodes(2));
    let stream = Stream::parse("1\n---\n[1, 2, 3, 4]\n", &options).expect("parses");
    let mut documents = DocumentDeserializers::new(&stream);
    let first = documents.next().expect("first");
    assert_eq!(u32::deserialize(first).expect("first reads"), 1);
    let second = documents.next().expect("second");
    assert_eq!(
        yaml_limit(IgnoredAny::deserialize(second)),
        LimitKind::Nodes
    );
}

#[test]
fn max_documents_limit() {
    let options = limits_options(Limits::new().with_max_documents(2));
    let two: Vec<u8> = from_str_all("1\n---\n2\n", &options).expect("two fit");
    assert_eq!(two, [1, 2]);
    assert_eq!(
        yaml_limit(from_str_all::<u8>("1\n---\n2\n---\n3\n", &options)),
        LimitKind::Documents
    );
}

// ---- options through typed reads ----

#[derive(Debug, Deserialize, PartialEq)]
struct Pair {
    a: u32,
}

#[test]
fn duplicate_key_policy() {
    let text = "a: 1\na: 2\n";
    match from_str::<Pair>(text).expect_err("duplicate") {
        DeError::Yaml(YamlError::Semantic { kind, .. }) => {
            assert_eq!(kind, SemanticKind::DuplicateKey);
        }
        other => panic!("unexpected error: {other}"),
    }
    let options = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
    assert_eq!(from_str_with::<Pair>(text, &options), Ok(Pair { a: 2 }));
    let map: BTreeMap<String, u32> = from_str_with(text, &options).expect("reads");
    assert_eq!(map.len(), 1);
    assert_eq!(map.get("a"), Some(&2));
}

#[derive(Debug, Deserialize, PartialEq)]
struct Merged {
    x: u32,
    y: u32,
}

#[test]
fn merge_keys_apply_by_default_and_can_be_turned_off() {
    let text = "base: &b {x: 1}\nm:\n  <<: *b\n  y: 2\n";
    #[derive(Debug, Deserialize, PartialEq)]
    struct Doc {
        m: Merged,
    }
    #[derive(Debug, Deserialize)]
    struct Free {
        m: BTreeMap<String, Value>,
    }
    #[derive(Debug, Deserialize)]
    #[allow(dead_code)]
    struct Loose {
        base: Value,
        m: BTreeMap<String, Value>,
    }
    let doc: Doc = from_str(text).expect("merged");
    assert_eq!(doc.m, Merged { x: 1, y: 2 });

    let off = Options::new().with_merge_keys(false);
    let error = from_str_with::<Doc>(text, &off).expect_err("x is missing without merging");
    assert_eq!(error.kind(), Some(DataKind::MissingField { field: "x" }));
    let loose: Loose = from_str_with(text, &off).expect("reads");
    let keys: Vec<&str> = loose.m.keys().map(String::as_str).collect();
    assert_eq!(keys, ["<<", "y"]);
    let merged: Free = from_str(text).expect("reads");
    let keys: Vec<&str> = merged.m.keys().map(String::as_str).collect();
    assert_eq!(keys, ["x", "y"]);
}
