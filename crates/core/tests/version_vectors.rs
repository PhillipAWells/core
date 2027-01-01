#![cfg(feature = "version")]
// Test code may use files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod vectors;

use pawells_core::version::{compare, parse};
use vectors::{list, text};

#[test]
fn shared_versions() {
    for case in list("semver.json", "versions") {
        let input = text(&case, "version");
        let parts = parse(input).unwrap_or_else(|error| panic!("{input}: {error}"));
        assert_eq!(Some(parts.major), case["major"].as_u64(), "{input}");
        assert_eq!(Some(parts.minor), case["minor"].as_u64(), "{input}");
        assert_eq!(Some(parts.patch), case["patch"].as_u64(), "{input}");
        assert_eq!(parts.pre, text(&case, "pre"), "{input}");
        assert_eq!(parts.build, text(&case, "build"), "{input}");
    }
}

#[test]
fn shared_invalid_versions() {
    for input in list("semver.json", "invalid") {
        let input = input.as_str().unwrap();
        assert!(parse(input).is_err(), "{input:?} was accepted");
    }
}

/// Every pair of the ascending groups, in both directions.
#[test]
fn shared_precedence() {
    let groups: Vec<Vec<String>> = list("semver.json", "precedence")
        .into_iter()
        .map(|group| serde_json::from_value(group).unwrap())
        .collect();
    for (i, a) in groups.iter().enumerate() {
        for (j, b) in groups.iter().enumerate() {
            for (a, b) in a.iter().flat_map(|a| b.iter().map(move |b| (a, b))) {
                assert_eq!(compare(a, b), Ok(i.cmp(&j)), "{a} and {b}");
            }
        }
    }
}
