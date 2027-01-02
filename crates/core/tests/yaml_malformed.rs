//! Malformed and boundary inputs: the table `tests/data/yaml/malformed/cases.tsv`
//! plus generated cases for the limits.
//!
//! Table columns, tab separated: `name`, `mode`, `outcome`, `at`, `input`.
//!
//! - `mode`: `parse` (`Stream::parse` or `from_slice`, then compose every
//!   document, default options), `lastwins` (the same with
//!   `DuplicateKeys::LastWins`), `one` (`pawells_core::yaml::parse`, exactly one
//!   document), `bytes` (`Stream::from_slice`, then compose every document).
//! - `outcome`: `ok`, or `Variant:Kind` such as `Syntax:InvalidEscape`.
//! - `at`: `line:column` of the error (1-based, columns in characters), `-`
//!   for `ok` and for an encoding error.
//! - `input`: the bytes with the escapes `\n`, `\t`, `\r`, `\\`, `\xNN` (one
//!   raw byte) and `\u{HEX}` (the character in UTF-8).
//!
//! Lines starting with `#` and blank lines are skipped. Failure output names
//! the case and the difference, never the input.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::fmt::Debug;
use std::fs;
use std::path::PathBuf;

use pawells_core::yaml::{DuplicateKeys, Limits, Options, Stream, YamlError};

#[path = "yaml/mod.rs"]
mod common;
use common::unescape_bytes as unescape;

struct Row {
    name: String,
    mode: String,
    outcome: String,
    at: String,
    input: Vec<u8>,
}

fn rows() -> Vec<Row> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("malformed")
        .join("cases.tsv");
    let text = fs::read_to_string(path).expect("cases.tsv");
    let mut rows = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, mode, outcome, at, input] = fields.as_slice() else {
            panic!("cases.tsv line {}: expected 5 fields", n + 1);
        };
        rows.push(Row {
            name: (*name).to_string(),
            mode: (*mode).to_string(),
            outcome: (*outcome).to_string(),
            at: (*at).to_string(),
            input: unescape(input).unwrap_or_else(|e| panic!("line {}: {e}", n + 1)),
        });
    }
    rows
}

fn kind_name<K: Debug>(kind: &K) -> String {
    format!("{kind:?}")
}

fn describe(error: &YamlError) -> (String, String) {
    let (outcome, at) = match error {
        YamlError::Syntax { kind, at } => (format!("Syntax:{}", kind_name(kind)), Some(*at)),
        YamlError::Limit { limit, at } => (format!("Limit:{}", kind_name(limit)), Some(*at)),
        YamlError::Semantic { kind, at } => (format!("Semantic:{}", kind_name(kind)), Some(*at)),
        YamlError::Encoding { kind } => (format!("Encoding:{}", kind_name(kind)), None),
        other => (format!("Other:{other}"), None),
    };
    let at = at.map_or_else(
        || "-".to_string(),
        |l| format!("{}:{}", l.position.line, l.position.column),
    );
    (outcome, at)
}

/// Parses and composes; `Ok` carries the number of documents.
fn run(mode: &str, input: &[u8], options: &Options) -> Result<usize, YamlError> {
    match mode {
        "one" => {
            let text = std::str::from_utf8(input).expect("UTF-8 input for mode one");
            pawells_core::yaml::parse(text, options).map(|_| 1)
        }
        _ => {
            let stream = Stream::from_slice(input, options)?;
            let mut count = 0;
            for document in stream.documents() {
                document.value()?;
                count += 1;
            }
            Ok(count)
        }
    }
}

fn options_for(mode: &str) -> Options {
    match mode {
        "lastwins" => Options::new().with_duplicate_keys(DuplicateKeys::LastWins),
        _ => Options::new(),
    }
}

fn check(row: &Row) -> Result<(), String> {
    let result = run(&row.mode, &row.input, &options_for(&row.mode));
    match (row.outcome.as_str(), result) {
        ("ok", Ok(_)) => Ok(()),
        ("ok", Err(e)) => {
            let (outcome, at) = describe(&e);
            Err(format!("{}: expected ok, got {outcome} at {at}", row.name))
        }
        (want, Ok(_)) => Err(format!("{}: expected {want}, got ok", row.name)),
        (want, Err(e)) => {
            let (outcome, at) = describe(&e);
            if outcome == want && at == row.at {
                Ok(())
            } else {
                Err(format!(
                    "{}: expected {want} at {}, got {outcome} at {at}",
                    row.name, row.at
                ))
            }
        }
    }
}

#[test]
fn the_table_has_the_required_breadth() {
    let rows = rows();
    assert!(rows.len() >= 80, "only {} rows", rows.len());
    let mut names: Vec<&str> = rows.iter().map(|r| r.name.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), rows.len(), "duplicate case names");
    for row in &rows {
        assert!(
            matches!(row.mode.as_str(), "parse" | "lastwins" | "one" | "bytes"),
            "{}: unknown mode",
            row.name
        );
    }
}

#[test]
fn every_row_gives_its_outcome_at_its_position() {
    let failures: Vec<String> = rows().iter().filter_map(|r| check(r).err()).collect();
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Prints the actual outcome of every row. Run with
/// `cargo test -p pawells-core --features yaml --test yaml_malformed print_actual -- --ignored --nocapture`.
#[test]
#[ignore = "prints actual outcomes; writes nothing"]
fn print_actual() {
    for row in rows() {
        let result = run(&row.mode, &row.input, &options_for(&row.mode));
        let (outcome, at) = match result {
            Ok(_) => ("ok".to_string(), "-".to_string()),
            Err(e) => describe(&e),
        };
        println!("{}\t{}\t{}\t{}", row.name, row.mode, outcome, at);
    }
}

// ---- generated cases: limits and long inputs ------------------------------

fn expect_err(input: &str, options: &Options) -> YamlError {
    let stream = match Stream::parse(input, options) {
        Ok(stream) => stream,
        Err(e) => return e,
    };
    for document in stream.documents() {
        if let Err(e) = document.value() {
            return e;
        }
    }
    panic!("expected an error");
}

fn is_depth(error: &YamlError) -> bool {
    matches!(error, YamlError::Limit { limit, .. } if kind_name(limit) == "Depth")
}

#[test]
fn block_nesting_stops_at_the_depth_limit() {
    let limits = Limits::new();
    let depth = limits.max_depth();
    let nest = |n: usize| {
        let mut text = String::new();
        for level in 0..n {
            text.push_str(&" ".repeat(level));
            text.push_str("a:\n");
        }
        text.push_str(&" ".repeat(n));
        text.push_str("x\n");
        text
    };
    let options = Options::new();
    let at_limit = nest(depth);
    assert!(Stream::parse(&at_limit, &options).is_ok());
    let over = nest(depth + 1);
    assert!(is_depth(&expect_err(&over, &options)));
}

#[test]
fn flow_nesting_stops_at_the_depth_limit() {
    let depth = Limits::new().max_depth();
    let nest = |n: usize| format!("{}x{}\n", "[".repeat(n), "]".repeat(n));
    let options = Options::new();
    assert!(Stream::parse(&nest(depth), &options).is_ok());
    assert!(is_depth(&expect_err(&nest(depth + 1), &options)));
}

#[test]
fn the_depth_limit_is_adjustable() {
    let options = Options::new().with_limits(Limits::new().with_max_depth(2));
    assert!(Stream::parse("[[x]]\n", &options).is_ok());
    assert!(is_depth(&expect_err("[[[x]]]\n", &options)));
}

#[test]
fn an_alias_bomb_hits_the_node_budget() {
    let mut text = String::from("a0: &a0 [x, x]\n");
    for i in 1..30 {
        text.push_str(&format!("a{i}: &a{i} [*a{}, *a{}]\n", i - 1, i - 1));
    }
    let error = expect_err(&text, &Options::new());
    assert!(
        matches!(&error, YamlError::Limit { limit, .. } if kind_name(limit) == "Nodes"),
        "{error}"
    );
}

#[test]
fn implicit_keys_stop_at_1024_characters() {
    let key = |n: usize| format!("{}: v\n", "k".repeat(n));
    let options = Options::new();
    assert!(Stream::parse(&key(1024), &options).is_ok());
    let error = expect_err(&key(1025), &options);
    assert!(
        matches!(&error, YamlError::Syntax { kind, .. } if kind_name(kind) == "ImplicitKeyTooLong"),
        "{error}"
    );
}

#[test]
fn oversized_input_is_a_bytes_limit() {
    let options = Options::new().with_limits(Limits::new().with_max_bytes(16));
    assert!(Stream::parse("a: 1\n", &options).is_ok());
    let error = expect_err("a: 1\nb: 2\nc: 3\nd: 4\n", &options);
    assert!(matches!(&error, YamlError::Limit { limit, .. } if kind_name(limit) == "Bytes"));
}

#[test]
fn oversized_scalars_are_a_scalar_limit() {
    let options = Options::new().with_limits(Limits::new().with_max_scalar_bytes(8));
    assert!(Stream::parse("a: 12345678\n", &options).is_ok());
    let error = expect_err("a: 123456789\n", &options);
    assert!(matches!(&error, YamlError::Limit { limit, .. } if kind_name(limit) == "ScalarBytes"));
}

#[test]
fn errors_never_contain_the_input() {
    let secret = "s3cr3t-sentinel";
    let inputs = [
        format!("{secret}: [1\n"),
        format!("a: \"{secret}\\q\"\n"),
        format!("{secret}: 1\n{secret}: 2\n"),
        format!("a: *{secret}\n"),
        format!("!{secret}!x y\n"),
        format!("%YAML {secret}\n---\na\n"),
        format!("a:\n\t{secret}: 1\n"),
        format!("a: !!int {secret}\n"),
    ];
    for input in &inputs {
        let error = expect_err(input, &Options::new());
        assert!(!format!("{error}").contains(secret));
        assert!(!format!("{error:?}").contains(secret));
    }
}

#[test]
fn every_error_location_lies_inside_the_input() {
    for row in rows() {
        if let Err(error) = run(&row.mode, &row.input, &options_for(&row.mode))
            && let Some(at) = error.location()
        {
            assert!(
                at.span.start <= row.input.len(),
                "{}: location past the end",
                row.name
            );
        }
    }
}
