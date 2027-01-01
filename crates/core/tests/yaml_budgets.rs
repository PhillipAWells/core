//! Composition budgets through the public entry points: tag bytes charged to
//! alias copies (R204), node and copy budgets that span a stream (R204), and
//! the composition depth cap that bounds the recursion of `Value`'s drop,
//! clone and comparisons (R213).
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use pawells_core::yaml::{
    DuplicateKeys, LimitKind, Limits, Options, SemanticKind, Stream, Value, YamlError, parse,
    parse_all,
};

fn options(limits: Limits) -> Options {
    Options::new().with_limits(limits)
}

fn limit_of<T>(result: Result<T, YamlError>) -> Option<LimitKind> {
    match result {
        Err(YamlError::Limit { limit, .. }) => Some(limit),
        _ => None,
    }
}

/// Composes the only document of `text` through `Stream` and `Document::value`.
fn document_value(text: &str, options: &Options) -> Result<Value, YamlError> {
    let stream = Stream::parse(text, options)?;
    let document = stream
        .documents()
        .next()
        .ok_or_else(|| parse("", options).expect_err("an empty text is not one document"))?;
    document.value()
}

// ---- tag bytes behind aliases (R204) ----

/// A tag of `TAG_LEN` bytes on the anchored node, which holds one more byte
/// (the scalar `x`): every alias copies 101 bytes.
const TAG_LEN: usize = 100;
/// The copy budget: 99 aliases fit, 100 do not.
const COPY_BUDGET: usize = 99 * (TAG_LEN + 1) + 1;

fn tagged_aliases(collection: bool, aliases: usize) -> String {
    let tag = "t".repeat(TAG_LEN);
    let mut text = if collection {
        format!("- &a !<{tag}> [x]\n")
    } else {
        format!("- &a !<{tag}> x\n")
    };
    for _ in 0..aliases {
        text.push_str("- *a\n");
    }
    text
}

#[test]
fn tag_bytes_count_against_the_copy_budget() {
    let options = options(Limits::new().with_max_bytes(COPY_BUDGET));
    for collection in [false, true] {
        let fits = tagged_aliases(collection, 99);
        let over = tagged_aliases(collection, 100);
        assert!(fits.len() < COPY_BUDGET && over.len() < COPY_BUDGET);
        let value = parse(&fits, &options).expect("99 copies fit");
        assert_eq!(value.as_sequence().map(<[Value]>::len), Some(100));
        assert!(document_value(&fits, &options).is_ok());
        assert!(parse_all(&fits, &options).is_ok());
        for (name, result) in [
            ("parse", parse(&over, &options)),
            ("document value", document_value(&over, &options)),
            (
                "parse_all",
                parse_all(&over, &options).map(|mut all| all.remove(0)),
            ),
        ] {
            assert_eq!(
                limit_of(result),
                Some(LimitKind::ScalarBytes),
                "{name}, collection {collection}"
            );
        }
    }
}

#[test]
fn a_long_tag_behind_many_aliases_hits_the_default_budget() {
    // 4 KiB of tag copied 3000 times is about 12 MiB, over the default 8 MiB.
    let tag = "t".repeat(4096);
    let mut text = format!("- &a !<{tag}> x\n");
    for _ in 0..3000 {
        text.push_str("- *a\n");
    }
    assert_eq!(
        limit_of(parse(&text, &Options::new())),
        Some(LimitKind::ScalarBytes)
    );
}

#[test]
fn short_tags_behind_aliases_still_compose() {
    let text = "- &a !local [x]\n- *a\n- *a\n- &b !!str y\n- *b\n";
    let value = parse(text, &Options::new()).expect("composes");
    assert_eq!(value.as_sequence().map(<[Value]>::len), Some(5));
}

// ---- stream-wide node and copy budgets (R204) ----

/// A doubling alias bomb of `levels` levels: `2^(levels + 2) - 3` nodes.
fn bomb(levels: usize) -> String {
    let mut text = String::from("a0: &a0 [x, x]\n");
    for i in 1..levels {
        let prev = i - 1;
        text.push_str(&format!("a{i}: &a{i} [*a{prev}, *a{prev}]\n"));
    }
    text
}

#[test]
fn the_node_budget_spans_the_documents_of_a_stream() {
    // One document expands to 524 285 nodes, under the default 1 000 000;
    // two of them are over it.
    let one = bomb(17);
    assert!(parse(&one, &Options::new()).is_ok());
    let stream = format!("{one}---\n{one}");
    assert_eq!(
        limit_of(parse_all(&stream, &Options::new())),
        Some(LimitKind::Nodes)
    );
    // Each document alone still composes through `Document::value`.
    let parsed = Stream::parse(&stream, &Options::new()).expect("parses");
    for document in parsed.documents() {
        assert!(document.value().is_ok());
    }
}

#[test]
fn the_copy_budget_spans_the_documents_of_a_stream() {
    // One document copies 2000 bytes; two copy 4000, over the budget of 3000,
    // while their text stays under it.
    let big = "x".repeat(1000);
    let document = format!(
        "[&a \"{big}\", *a, *a]
"
    );
    let options = options(Limits::new().with_max_bytes(3000));
    assert!(parse(&document, &options).is_ok());
    let two = format!(
        "{document}---
{document}"
    );
    assert!(two.len() < 3000);
    assert_eq!(
        limit_of(parse_all(&two, &options)),
        Some(LimitKind::ScalarBytes)
    );
}

#[test]
fn ordinary_streams_compose_up_to_the_stream_node_budget() {
    // Three documents of three nodes each.
    let text = "[1, 2]\n---\n[3, 4]\n---\n[5, 6]\n";
    let fits = options(Limits::new().with_max_nodes(9));
    let values = parse_all(text, &fits).expect("nine nodes fit");
    assert_eq!(values.len(), 3);
    let over = options(Limits::new().with_max_nodes(8));
    assert_eq!(limit_of(parse_all(text, &over)), Some(LimitKind::Nodes));
    // The per-document entry points keep a budget per document.
    let small = options(Limits::new().with_max_nodes(3));
    let stream = Stream::parse(text, &small).expect("parses");
    assert_eq!(stream.documents().filter(|d| d.value().is_ok()).count(), 3);
    let defaults = parse_all("a: 1\n---\nb: [1, 2]\n---\n", &Options::new()).expect("composes");
    assert_eq!(defaults.len(), 3);
}

// ---- the composition depth cap (R213) ----

/// `levels` nested flow collections around `x`, alternating a tagged sequence
/// and a mapping, so `Value::Tagged`, sequences and mappings all nest.
fn nest(levels: usize) -> String {
    let mut open = String::new();
    let mut close = String::new();
    for level in 0..levels {
        if level % 2 == 0 {
            open.push_str("!t [");
            close.insert(0, ']');
        } else {
            open.push_str("{k: ");
            close.insert(0, '}');
        }
    }
    format!("{open}x{close}")
}

fn raised_depth() -> Limits {
    Limits::new().with_max_depth(usize::MAX)
}

#[test]
fn depth_over_the_cap_is_rejected_whatever_max_depth_says() {
    let cap = Limits::MAX_COMPOSE_DEPTH;
    assert_eq!(cap, 256);
    let options = options(raised_depth());
    let fits = format!("{}\n", nest(cap));
    let over = format!("{}\n", nest(cap + 1));
    let value = parse(&fits, &options).expect("the cap composes");
    // Unwrap one level by hand only to check the shape; the drop is safe.
    assert!(value.as_tagged().is_some());
    assert_eq!(limit_of(parse(&over, &options)), Some(LimitKind::Depth));
    assert_eq!(limit_of(parse_all(&over, &options)), Some(LimitKind::Depth));
    // Parsing to a stream is not capped; composing its document is.
    let deeper = format!("{}\n", nest(1000));
    let stream = Stream::parse(&deeper, &options).expect("the parser is iterative");
    let document = stream.documents().next().expect("one document");
    assert_eq!(limit_of(document.value()), Some(LimitKind::Depth));
    // A lower max_depth still applies.
    let lower = self::options(Limits::new().with_max_depth(10));
    assert_eq!(
        limit_of(parse(&format!("{}\n", nest(11)), &lower)),
        Some(LimitKind::Depth)
    );
}

/// A stack far below the 2 MiB of a spawned thread's default, yet enough for
/// every operation on a value at the cap.
const SMALL_STACK: usize = 512 * 1024;

fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(SMALL_STACK)
        .spawn(f)
        .expect("spawns")
        .join()
        .expect("joins")
}

fn hash_of(value: &Value) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn a_value_at_the_cap_composes_compares_clones_and_drops_on_a_small_stack() {
    on_small_stack(|| {
        // The mapping is one level, each key the other 255.
        let key = nest(Limits::MAX_COMPOSE_DEPTH - 1);
        let text = format!("? {key}\n: 1\n? {key}\n: 2\n");
        let strict = options(raised_depth());
        match parse(&text, &strict) {
            Err(YamlError::Semantic { kind, .. }) => {
                assert_eq!(kind, SemanticKind::DuplicateKey);
            }
            _ => panic!("expected a duplicate key"),
        }
        let last_wins = options(raised_depth()).with_duplicate_keys(DuplicateKeys::LastWins);
        let value = parse(&text, &last_wins).expect("composes");
        let map = value.as_mapping().expect("a mapping");
        assert_eq!(map.len(), 1);
        let copy = value.clone();
        assert!(copy == value);
        assert_eq!(copy.cmp(&value), std::cmp::Ordering::Equal);
        assert_eq!(hash_of(&copy), hash_of(&value));
        let other = parse(&text.replace(": 2", ": 3"), &last_wins).expect("composes");
        assert!(other != value);
        assert!(other > value);
        drop(copy);
        drop(other);
        drop(value);
    });
}
