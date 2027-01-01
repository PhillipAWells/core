//! Value conformance over the vendored yaml-test-suite.
//!
//! For every case: a valid input must compose (default options) to the values
//! of `in.json` (one per document, concatenated), `out.yaml` and `emit.yaml`
//! must compose to the same values as `in.yaml`, and the parsed stream keeps
//! text identity; an invalid input (the case has an `error` marker) must be
//! rejected by parsing or composing; no case may panic.
//!
//! The values compare through the public API only. `in.json` is read by the
//! in-house reader of `tests/yaml`. JSON has no tags, so a tagged value
//! compares through its inner value; a non-string mapping key compares through
//! its rendering (`null`, `true`, the integer or float text, or the `dump` of a
//! collection key). A case that fails here must be listed in
//! `tests/data/yaml/yaml-test-suite/known-failures.txt`; the ratchet over the
//! listed-but-passing direction belongs to `tests/yaml_suite_events.rs`, which owns
//! the file's contract. Failure output carries case ids and the first
//! differing path, never `Debug` of a value.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "yaml/mod.rs"]
mod common;

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};

use common::dump::dump;
use common::json_min::{Json, parse_all as parse_json};
use pawells_core::yaml::{DuplicateKeys, Options, SemanticKind, Stream, Value, YamlError};

/// Valid suite cases that repeat a mapping key (YAML 1.2 requires unique keys, the
/// suite still lists the inputs as valid). The default `DuplicateKeys::Error`
/// rejects them by design (D-3); they are checked with `LastWins` instead and a
/// test pins this list to the cases the default really rejects. The deviation is
/// recorded in `SPEC.md`, "Deviations".
const DUPLICATE_KEY_CASES: [&str; 2] = ["2JQS", "X38W"];

fn parse_values(text: &str) -> Result<Vec<Value>, String> {
    parse_values_with(text, &Options::new())
}

fn parse_values_with(text: &str, options: &Options) -> Result<Vec<Value>, String> {
    let stream = Stream::parse(text, options).map_err(|e| format!("parse: {e}"))?;
    if stream.text() != text {
        return Err("identity broken".to_string());
    }
    let mut out = Vec::new();
    for document in stream.documents() {
        out.push(document.value().map_err(|e| format!("compose: {e}"))?);
    }
    Ok(out)
}

fn key_text(key: &Value) -> String {
    match key {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::String(s) => s.clone(),
        Value::Tagged(t) => key_text(t.value()),
        other => dump(other),
    }
}

fn number_matches(text: &str, value: &Value) -> bool {
    let Value::Number(n) = value else {
        return false;
    };
    // A JSON integer literal matches an integer; it also matches an integral
    // float, because the suite's JSON writer prints `450.00` as `450` (UGM3).
    // A literal with `.` or an exponent needs a float.
    if let Ok(i) = text.parse::<i64>() {
        return n.as_i64() == Some(i) || n.as_f64().is_some_and(|f| f == i as f64);
    }
    if let Ok(u) = text.parse::<u64>() {
        return n.as_u64() == Some(u) || n.as_f64().is_some_and(|f| f == u as f64);
    }
    matches!((text.parse::<f64>(), n.as_f64()), (Ok(want), Some(got)) if want == got)
}

/// The first difference between `json` and `value`, as a path; `None` when equal.
fn diff(json: &Json, value: &Value, path: &str) -> Option<String> {
    let value = match value {
        Value::Tagged(t) => t.value(),
        other => other,
    };
    let bad = |what: &str| Some(format!("{path}: {what}"));
    match (json, value) {
        (Json::Null, Value::Null) => None,
        (Json::Bool(a), Value::Bool(b)) if a == b => None,
        (Json::String(a), Value::String(b)) if a == b => None,
        (Json::Number(text), v) => {
            if number_matches(text, v) {
                None
            } else {
                bad("number differs")
            }
        }
        (Json::Array(items), Value::Sequence(values)) => {
            if items.len() != values.len() {
                return bad("sequence length differs");
            }
            for (i, (j, v)) in items.iter().zip(values).enumerate() {
                if let Some(d) = diff(j, v, &format!("{path}/{i}")) {
                    return Some(d);
                }
            }
            None
        }
        (Json::Object(entries), Value::Mapping(map)) => {
            if entries.len() != map.len() {
                return bad("mapping length differs");
            }
            for (k, j) in entries {
                let found = map.iter().find(|(key, _)| key_text(key) == *k);
                match found {
                    Some((_, v)) => {
                        if let Some(d) = diff(j, v, &format!("{path}/{k}")) {
                            return Some(d);
                        }
                    }
                    None => return bad("key missing"),
                }
            }
            None
        }
        _ => bad("kind or content differs"),
    }
}

/// `None` when the case conforms, else the reason.
fn judge(case: &common::Case) -> Option<String> {
    let text = case.read_text("in.yaml")?;
    if case.is_error() {
        return match parse_values(&text) {
            Ok(_) => Some("accepted invalid input".to_string()),
            Err(_) => None,
        };
    }
    let options = if DUPLICATE_KEY_CASES.contains(&case.id.as_str()) {
        Options::new().with_duplicate_keys(DuplicateKeys::LastWins)
    } else {
        Options::new()
    };
    let values = match parse_values_with(&text, &options) {
        Ok(v) => v,
        Err(e) => return Some(e),
    };
    if let Some(json_text) = case.read_text("in.json") {
        let json = match parse_json(&json_text) {
            Ok(j) => j,
            Err(_) => return Some("in.json unreadable".to_string()),
        };
        if json.len() != values.len() {
            return Some(format!(
                "document count differs: expected {}, got {}",
                json.len(),
                values.len()
            ));
        }
        for (i, (j, v)) in json.iter().zip(&values).enumerate() {
            if let Some(d) = diff(j, v, &format!("doc{i}")) {
                return Some(d);
            }
        }
    }
    for name in ["out.yaml", "emit.yaml"] {
        if let Some(other) = case.read_text(name) {
            match parse_values_with(&other, &options) {
                Ok(v) if v == values => {}
                Ok(_) => return Some(format!("{name} composes to different values")),
                Err(e) => return Some(format!("{name}: {e}")),
            }
        }
    }
    None
}

fn failing() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for case in common::cases() {
        let verdict = catch_unwind(AssertUnwindSafe(|| judge(&case)))
            .unwrap_or_else(|_| Some("panicked".to_string()));
        if let Some(reason) = verdict {
            out.push((case.id.clone(), reason));
        }
    }
    out
}

#[test]
fn every_case_composes_to_its_values_or_is_listed() {
    let listed: BTreeSet<String> = common::known_failures()
        .expect("known-failures.txt is well formed")
        .into_iter()
        .map(|k| k.id)
        .collect();
    let unlisted: Vec<String> = failing()
        .into_iter()
        .filter(|(id, _)| !listed.contains(id))
        .map(|(id, why)| format!("{id}: {why}"))
        .collect();
    assert!(
        unlisted.is_empty(),
        "failing but not listed ({}): {unlisted:?}",
        unlisted.len()
    );
}

#[test]
fn valid_cases_with_json_are_covered() {
    let with_json = common::cases()
        .iter()
        .filter(|c| !c.is_error() && c.dir.join("in.json").is_file())
        .count();
    assert!(
        with_json > 200,
        "only {with_json} valid cases carry in.json"
    );
}

/// Prints the failing set. Run with
/// `cargo test -p pawells-core --features yaml --test yaml_suite_values failing_set -- --ignored --nocapture`.
#[test]
#[ignore = "prints the failing set; writes nothing"]
fn failing_set() {
    let failing = failing();
    for (id, why) in &failing {
        println!("{id}\t{why}");
    }
    println!("failing: {}", failing.len());
}

#[test]
fn duplicate_key_cases_are_exactly_the_documented_ones() {
    let mut rejected = Vec::new();
    for case in common::cases() {
        if case.is_error() {
            continue;
        }
        let Some(text) = case.read_text("in.yaml") else {
            continue;
        };
        let Ok(stream) = Stream::parse(&text, &Options::new()) else {
            continue;
        };
        let duplicate = stream.documents().any(|d| {
            matches!(
                d.value(),
                Err(YamlError::Semantic {
                    kind: SemanticKind::DuplicateKey,
                    ..
                })
            )
        });
        if duplicate {
            rejected.push(case.id.clone());
        }
    }
    assert_eq!(rejected, DUPLICATE_KEY_CASES.to_vec());
}
