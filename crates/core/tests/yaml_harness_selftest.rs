//! Self-test of the conformance test support: the vendored suite data, the
//! `test.event` notation, the minimal JSON reader, the generator and the dump.
//! Failures report case ids and reasons, never values through `Debug`.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

#[path = "yaml/mod.rs"]
mod common;

use std::collections::BTreeSet;

use common::events::{parse_events, render_events};
use common::json_min::{Json, parse_all};
use common::splitmix::Rng;
use pawells_core::yaml::{Mapping, Tag, Tagged, Value};

const EXPECTED_CASES: usize = 402;
const MAX_REL_PATH: usize = 150;

#[test]
fn suite_has_the_recorded_case_count() {
    let cases = common::cases();
    assert_eq!(cases.len(), EXPECTED_CASES);
    let readme = std::fs::read_to_string(common::suite_dir().join("README.txt")).unwrap();
    assert!(readme.contains("data-2022-01-17"));
    assert!(readme.contains(&format!("{EXPECTED_CASES} cases")));
    assert!(common::suite_dir().join("LICENSE").is_file());
}

#[test]
fn every_case_has_its_files() {
    for case in common::cases() {
        assert!(case.dir.join("===").is_file(), "{}: no title", case.id);
        assert!(case.read("in.yaml").is_some(), "{}: no in.yaml", case.id);
        assert!(
            case.read("test.event").is_some(),
            "{}: no test.event",
            case.id
        );
        assert!(
            case.read_text("test.event").is_some(),
            "{}: test.event not UTF-8",
            case.id
        );
    }
}

#[test]
fn data_files_are_byte_exact_not_converted() {
    // The tag holds no CR byte (the suite writes control characters as visible
    // symbols), so a CR anywhere means a checkout rewrote line endings. Tabs,
    // trailing spaces and a missing final newline must survive as well.
    let (mut tabs, mut trailing, mut no_final_lf) = (0, 0, 0);
    for case in common::cases() {
        for name in ["in.yaml", "test.event"] {
            let bytes = case.read(name).unwrap_or_default();
            assert!(!bytes.contains(&b'\r'), "{}: CR in {name}", case.id);
            if name == "in.yaml" {
                tabs += usize::from(bytes.contains(&b'\t'));
                trailing += usize::from(bytes.windows(2).any(|w| w == b" \n"));
                no_final_lf += usize::from(bytes.last().is_some_and(|b| *b != b'\n'));
            }
        }
    }
    assert!(
        tabs > 0 && trailing > 0 && no_final_lf > 0,
        "whitespace was normalised"
    );
}

#[test]
fn path_lengths_stay_short() {
    let root = common::suite_dir();
    let mut longest = 0;
    for case in common::cases() {
        let Ok(entries) = std::fs::read_dir(&case.dir) else {
            panic!("{}: unreadable", case.id);
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let rel = path.strip_prefix(env!("CARGO_MANIFEST_DIR")).unwrap();
            longest = longest.max(rel.to_string_lossy().len());
            assert!(path.starts_with(&root));
        }
    }
    assert!(longest < MAX_REL_PATH, "longest relative path is {longest}");
}

#[test]
fn test_events_round_trip() {
    for case in common::cases() {
        let text = case.read_text("test.event").unwrap_or_default();
        let events = match parse_events(&text) {
            Ok(events) => events,
            Err(e) => panic!("{}: {e}", case.id),
        };
        assert_eq!(
            render_events(&events),
            text,
            "{}: round trip differs",
            case.id
        );
    }
}

#[test]
fn in_json_files_parse() {
    let mut read = 0;
    for case in common::cases() {
        let Some(bytes) = case.read("in.json") else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            panic!("{}: in.json not UTF-8", case.id);
        };
        if let Err(e) = parse_all(&text) {
            panic!("{}: {e}", case.id);
        }
        read += 1;
    }
    assert!(read > 250, "only {read} in.json files read");
}

#[test]
fn known_failures_list_is_valid() {
    let ids: BTreeSet<String> = common::cases().into_iter().map(|c| c.id).collect();
    let list = common::known_failures().unwrap();
    let mut seen = BTreeSet::new();
    for entry in &list {
        assert!(ids.contains(&entry.id), "{}: unknown case id", entry.id);
        assert!(seen.insert(entry.id.clone()), "{}: listed twice", entry.id);
        assert!(!entry.reason.is_empty() && !entry.follow_up.is_empty());
    }
}

#[test]
fn event_notation_cases() {
    let text = "+STR\n+DOC ---\n+MAP {} &a <tag:yaml.org,2002:map>\n=VAL &b <!x> \"a b\\n\\t\\\\\"\n=ALI *b\n+SEQ []\n=VAL :\n-SEQ\n-MAP\n-DOC ...\n-STR\n";
    let events = parse_events(text).unwrap();
    assert_eq!(events.len(), 11);
    assert_eq!(render_events(&events), text);
    assert!(parse_events("+BOGUS\n").is_err());
    assert!(parse_events("=VAL x\n").is_err());
    assert!(parse_events("=VAL :\\q\n").is_err());
    assert!(parse_events("+MAP junk\n").is_err());
    assert_eq!(parse_events("").unwrap().len(), 0);
}

fn num(text: &str) -> Json {
    Json::Number(text.to_string())
}

#[test]
fn json_reader_cases() {
    assert_eq!(parse_all("").unwrap(), Vec::new());
    assert_eq!(
        parse_all("null true false 12 -1.5e3 \"x\"").unwrap(),
        vec![
            Json::Null,
            Json::Bool(true),
            Json::Bool(false),
            num("12"),
            num("-1.5e3"),
            Json::String("x".to_string())
        ]
    );
    assert_eq!(
        parse_all("{\"a\": [1, {\"b\": null}], \"a\": {}}[]").unwrap(),
        vec![
            Json::Object(vec![
                (
                    "a".to_string(),
                    Json::Array(vec![
                        num("1"),
                        Json::Object(vec![("b".to_string(), Json::Null)])
                    ])
                ),
                ("a".to_string(), Json::Object(Vec::new())),
            ]),
            Json::Array(Vec::new()),
        ]
    );
    assert_eq!(
        parse_all(r#""a\n\t\"\\\/\b\f\r \u00e9 \ud834\udd1e""#).unwrap(),
        vec![Json::String(
            "a\n\t\"\\/\u{8}\u{c}\r \u{e9} \u{1d11e}".to_string()
        )]
    );
    for bad in [
        "[1,",
        "{\"a\" 1}",
        "\"abc",
        "\"\\q\"",
        "\"\\ud800\"",
        "tru",
        "-",
        "[1 2]",
        "{1: 2}",
        "\"\\u12\"",
        "\"a\u{1}\"",
    ] {
        assert!(parse_all(bad).is_err(), "accepted {bad:?}");
    }
    let deep = format!("{}{}", "[".repeat(1000), "]".repeat(1000));
    assert!(parse_all(&deep).is_err());
}

#[test]
fn splitmix_is_deterministic() {
    let mut a = Rng::new(42);
    let mut b = Rng::new(42);
    let first: Vec<u64> = (0..8).map(|_| a.next_u64()).collect();
    let second: Vec<u64> = (0..8).map(|_| b.next_u64()).collect();
    assert_eq!(first, second);
    // Published SplitMix64 output for seed 0.
    assert_eq!(Rng::new(0).next_u64(), 0xE220_A839_7B1D_CDAF);
    let mut rng = Rng::new(7);
    assert_eq!(rng.below(0), 0);
    for _ in 0..1000 {
        assert!(rng.below(10) < 10);
    }
}

#[test]
fn dump_renders_content_deterministically() {
    assert_eq!(common::dump::dump(&Value::Null), "null");
    assert_eq!(common::dump::dump(&Value::Bool(true)), "true");
    assert_eq!(common::dump::dump(&Value::from(-5_i64)), "-5");
    assert_eq!(
        common::dump::dump(&Value::from(u64::MAX)),
        "18446744073709551615"
    );
    assert_eq!(common::dump::dump(&Value::from(5.0_f64)), "5.0");
    assert_eq!(
        common::dump::dump(&Value::from(f64::INFINITY)),
        "{\"$float\": \"inf\"}"
    );
    assert_eq!(
        common::dump::dump(&Value::from(f64::NEG_INFINITY)),
        "{\"$float\": \"-inf\"}"
    );
    assert_eq!(
        common::dump::dump(&Value::from(f64::NAN)),
        "{\"$float\": \"nan\"}"
    );
    assert_eq!(
        common::dump::dump(&Value::from("a\"b\\\n\u{1}")),
        "\"a\\\"b\\\\\\n\\u0001\""
    );
    let mut map = Mapping::new();
    map.insert(
        Value::from("k"),
        Value::Sequence(vec![Value::from(1_i64), Value::Null]),
    );
    map.insert(
        Value::Sequence(vec![Value::from("c")]),
        Value::Tagged(Box::new(Tagged::new(Tag::new("!t"), Value::from("v")))),
    );
    let value = Value::Mapping(map);
    let expected = "{\"k\": [1, null], [\"c\"]: {\"$tag\": \"!t\", \"$value\": \"v\"}}";
    assert_eq!(common::dump::dump(&value), expected);
    assert_eq!(common::dump::dump(&value), expected);
    assert_eq!(common::dump::dump(&Value::Sequence(Vec::new())), "[]");
    assert_eq!(common::dump::dump(&Value::Mapping(Mapping::new())), "{}");
}

#[test]
fn dump_handles_deep_values() {
    let mut value = Value::Null;
    for _ in 0..20_000 {
        value = Value::Sequence(vec![value]);
    }
    let text = common::dump::dump(&value);
    assert_eq!(text.len(), 40_004);
    // Dropping a 20 000 deep value recurses; keep the stack bounded by leaking none of it.
    std::mem::forget(value);
}
