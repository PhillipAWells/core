//! Emitter conformance over real sources (R361 of `docs/spec-emit.md`): for
//! every valid case of the vendored yaml-test-suite and every file of the
//! configuration corpus, `parse_all(emit_all(values))` equals `values`, where
//! `values` is the composed source. Failure output carries case ids and error
//! messages only.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "yaml/mod.rs"]
mod common;

use std::fs;
use std::path::PathBuf;

use common::gen_value::normalised;
use pawells_core::yaml::{
    DuplicateKeys, EmitOptions, Options, Value, emit, emit_all, parse, parse_all,
};

/// The suite cases that repeat a mapping key and compose only with
/// `DuplicateKeys::LastWins`; `tests/yaml_suite_values.rs` pins the list.
const DUPLICATE_KEY_CASES: [&str; 2] = ["2JQS", "X38W"];

/// What is wrong when `values` are emitted under `options` and read back.
fn round_trip(values: &[Value], options: &EmitOptions) -> Result<(), String> {
    let text = emit_all(values, options).map_err(|e| format!("emit_all: {e}"))?;
    if emit_all(values, options).as_ref() != Ok(&text) {
        return Err("emit_all is not deterministic".to_owned());
    }
    // The emitted text, of every case, reads under the default options.
    let back = parse_all(&text, &Options::new()).map_err(|e| format!("parse_all: {e}"))?;
    let wanted: Vec<Value> = values.iter().map(normalised).collect();
    if back != wanted {
        return Err("parse_all(emit_all(values)) differs from values".to_owned());
    }
    if emit_all(&back, options).as_ref() != Ok(&text) {
        return Err("emitting the parsed result gives other bytes".to_owned());
    }
    for (n, (value, wanted)) in values.iter().zip(&wanted).enumerate() {
        let text = emit(value, options).map_err(|e| format!("document {n}: emit: {e}"))?;
        let back =
            parse(&text, &Options::new()).map_err(|e| format!("document {n}: parse: {e}"))?;
        if back != *wanted {
            return Err(format!("document {n}: parse(emit(v)) differs from v"));
        }
    }
    Ok(())
}

/// The faults of `values` under `EmitOptions::new()`, which R361 names, and
/// under the other layouts.
fn faults(id: &str, values: &[Value]) -> Option<String> {
    let layouts = [
        EmitOptions::new(),
        EmitOptions::new().with_block_scalars(false),
        EmitOptions::new().with_indent(8),
        EmitOptions::new().with_indent(8).with_block_scalars(false),
    ];
    layouts.iter().find_map(|options| {
        round_trip(values, options).err().map(|why| {
            format!(
                "{id} (indent {}, blocks {}): {why}",
                options.indent(),
                options.block_scalars()
            )
        })
    })
}

#[test]
fn every_valid_suite_case_round_trips() {
    let valid: Vec<common::Case> = common::cases()
        .into_iter()
        .filter(|case| !case.is_error())
        .collect();
    assert!(valid.len() > 300, "only {} valid cases", valid.len());
    let mut failures = Vec::new();
    let mut documents = 0;
    for case in &valid {
        let Some(source) = case.read_text("in.yaml") else {
            failures.push(format!("{}: in.yaml unreadable", case.id));
            continue;
        };
        let options = if DUPLICATE_KEY_CASES.contains(&case.id.as_str()) {
            Options::new().with_duplicate_keys(DuplicateKeys::LastWins)
        } else {
            Options::new()
        };
        match parse_all(&source, &options) {
            Ok(values) => {
                documents += values.len();
                failures.extend(faults(&case.id, &values));
            }
            Err(error) => failures.push(format!("{}: source: {error}", case.id)),
        }
    }
    assert!(documents > 300, "only {documents} documents");
    assert!(
        failures.is_empty(),
        "{} of {} cases fail:\n{}",
        failures.len(),
        valid.len(),
        failures.join("\n")
    );
}

fn corpus_files() -> Vec<(String, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("gitlab");
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(root)
        .expect("the corpus directory")
        .map(|entry| entry.expect("an entry").path())
        .filter(|path| path.is_dir())
        .map(|dir| {
            let name = dir.file_name().and_then(|n| n.to_str());
            (name.expect("a UTF-8 name").to_owned(), dir.join("in.yml"))
        })
        .collect();
    files.sort();
    files
}

#[test]
fn every_corpus_file_round_trips() {
    let files = corpus_files();
    assert!(files.len() >= 16, "only {} corpus files", files.len());
    let failures: Vec<String> = files
        .iter()
        .filter_map(|(name, path)| {
            let source = fs::read_to_string(path).expect("in.yml");
            match parse_all(&source, &Options::new()) {
                Ok(values) => faults(name, &values),
                Err(error) => Some(format!("{name}: source: {error}")),
            }
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// All corpus documents as one stream, so every kind of root follows a
/// document marker.
#[test]
fn the_corpus_round_trips_as_one_stream() {
    let values: Vec<Value> = corpus_files()
        .iter()
        .flat_map(|(name, path)| {
            let source = fs::read_to_string(path).expect("in.yml");
            parse_all(&source, &Options::new()).expect(name)
        })
        .collect();
    assert!(values.len() >= 16, "only {} documents", values.len());
    assert_eq!(faults("corpus", &values), None);
}
