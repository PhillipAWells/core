//! The configuration corpus (`tests/data/yaml/gitlab/<case>/`, contract
//! `docs/spec-corpus.md`): every case composes to its `expected.json` and keeps
//! text identity. The CRLF and BOM variants of `anchors-merge` and
//! `script-blocks` are derived here from the LF files and must give the same
//! values.
//!
//! Comparison is strict: an integer literal needs an integer value, a literal
//! with `.` or an exponent a float; `{"$float": ...}` is a non-finite float;
//! `{"$tag", "$value"}` is a tagged value; mapping key order is ignored.
//! Failure output carries the case name and the first differing path.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "yaml/mod.rs"]
mod common;

use std::fs;
use std::path::PathBuf;

use common::json_min::{Json, parse_all as parse_json};
use pawells_core::yaml::{Options, Stream, Value};

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join("yaml")
        .join("gitlab")
}

struct CorpusCase {
    name: String,
    input: Vec<u8>,
    expected: Vec<Json>,
}

fn cases() -> Vec<CorpusCase> {
    let mut names: Vec<String> = fs::read_dir(corpus_dir())
        .expect("corpus directory")
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let dir = corpus_dir().join(&name);
            let input = fs::read(dir.join("in.yml")).expect("in.yml");
            let json = fs::read_to_string(dir.join("expected.json")).expect("expected.json");
            let expected = match parse_json(&json).expect("expected.json parses").as_slice() {
                [Json::Array(docs)] => docs.clone(),
                _ => panic!("{name}: expected.json is not one array"),
            };
            let status = fs::read_to_string(dir.join("status")).expect("status");
            assert_eq!(status, "ok\n", "{name}: status");
            CorpusCase {
                name,
                input,
                expected,
            }
        })
        .collect()
}

fn float_text(text: &str) -> bool {
    text.contains(['.', 'e', 'E'])
}

fn diff(json: &Json, value: &Value, path: &str) -> Option<String> {
    let bad = |what: &str| Some(format!("{path}: {what}"));
    match (json, value) {
        (Json::Null, Value::Null) => None,
        (Json::Bool(a), Value::Bool(b)) if a == b => None,
        (Json::String(a), Value::String(b)) if a == b => None,
        (Json::Number(text), Value::Number(n)) => {
            let same = if float_text(text) {
                matches!((text.parse::<f64>(), n.as_f64()), (Ok(a), Some(b)) if a == b)
            } else if let Ok(i) = text.parse::<i64>() {
                n.as_i64() == Some(i)
            } else {
                text.parse::<u64>().is_ok_and(|u| n.as_u64() == Some(u))
            };
            if same { None } else { bad("number differs") }
        }
        (Json::Array(items), Value::Sequence(values)) => {
            if items.len() != values.len() {
                return bad("sequence length differs");
            }
            items
                .iter()
                .zip(values)
                .enumerate()
                .find_map(|(i, (j, v))| diff(j, v, &format!("{path}/{i}")))
        }
        (Json::Object(entries), v) => {
            if let [(k, Json::String(kind))] = entries.as_slice()
                && k == "$float"
            {
                let Value::Number(n) = v else {
                    return bad("expected a float");
                };
                let ok = n.as_f64().is_some_and(|f| match kind.as_str() {
                    "inf" => f == f64::INFINITY,
                    "-inf" => f == f64::NEG_INFINITY,
                    "nan" => f.is_nan(),
                    _ => false,
                });
                return if ok {
                    None
                } else {
                    bad("non-finite float differs")
                };
            }
            if let [(k1, Json::String(tag)), (k2, inner)] = entries.as_slice()
                && k1 == "$tag"
                && k2 == "$value"
            {
                let Value::Tagged(t) = v else {
                    return bad("expected a tagged value");
                };
                if t.tag().as_str() != tag {
                    return bad("tag differs");
                }
                return diff(inner, t.value(), &format!("{path}/$value"));
            }
            let Value::Mapping(map) = v else {
                return bad("expected a mapping");
            };
            if entries.len() != map.len() {
                return bad("mapping length differs");
            }
            for (k, j) in entries {
                match map.get_str(k) {
                    Some(v) => {
                        if let Some(d) = diff(j, v, &format!("{path}/{k}")) {
                            return Some(d);
                        }
                    }
                    None => return bad(&format!("key missing: {k}")),
                }
            }
            None
        }
        _ => bad("kind or content differs"),
    }
}

fn check_bytes(label: &str, bytes: &[u8], expected: &[Json]) -> Result<(), String> {
    let stream = Stream::from_slice(bytes, &Options::new()).map_err(|e| format!("{label}: {e}"))?;
    if stream.text().as_bytes() != bytes {
        return Err(format!("{label}: identity broken"));
    }
    let values: Vec<Value> = stream
        .documents()
        .map(|d| d.value())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("{label}: {e}"))?;
    if values.len() != expected.len() {
        return Err(format!(
            "{label}: document count {} but expected {}",
            values.len(),
            expected.len()
        ));
    }
    for (i, (j, v)) in expected.iter().zip(&values).enumerate() {
        if let Some(d) = diff(j, v, &format!("doc{i}")) {
            return Err(format!("{label}: {d}"));
        }
    }
    Ok(())
}

fn crlf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 16);
    for &b in bytes {
        if b == b'\n' {
            out.push(b'\r');
        }
        out.push(b);
    }
    out
}

fn bom(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0xef, 0xbb, 0xbf];
    out.extend_from_slice(bytes);
    out
}

#[test]
fn the_corpus_is_present() {
    let names: Vec<String> = cases().into_iter().map(|c| c.name).collect();
    assert!(names.len() >= 16, "corpus has {} cases", names.len());
    for required in ["anchors-merge", "script-blocks", "empty", "comments-only"] {
        assert!(names.iter().any(|n| n == required), "{required} missing");
    }
}

#[test]
fn every_case_matches_its_expected_values() {
    let failures: Vec<String> = cases()
        .iter()
        .filter_map(|c| check_bytes(&c.name, &c.input, &c.expected).err())
        .collect();
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn corpus_inputs_are_lf_without_bom() {
    for c in cases() {
        assert!(!c.input.contains(&b'\r'), "{}: CR in stored input", c.name);
        assert!(!c.input.starts_with(&[0xef, 0xbb, 0xbf]), "{}: BOM", c.name);
    }
}

#[test]
fn crlf_and_bom_variants_give_the_same_values() {
    let mut checked = 0;
    for c in cases() {
        if c.name != "anchors-merge" && c.name != "script-blocks" {
            continue;
        }
        let variants = [
            ("crlf", crlf(&c.input)),
            ("bom", bom(&c.input)),
            ("bom+crlf", bom(&crlf(&c.input))),
        ];
        for (kind, bytes) in &variants {
            let label = format!("{} [{kind}]", c.name);
            if let Err(e) = check_bytes(&label, bytes, &c.expected) {
                panic!("{e}");
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 6);
}

#[test]
fn a_leading_byte_order_mark_is_zero_width() {
    let stream = Stream::parse("\u{feff}a: 1\n", &Options::new()).expect("parses");
    let at = stream.position(3);
    assert_eq!((at.line, at.column), (1, 1));
}
