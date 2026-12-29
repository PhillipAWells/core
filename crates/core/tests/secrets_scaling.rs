#![cfg(feature = "secrets")]
//! Relative-cost guards for the four public entry points: on crafted inputs of size N and kN, the
//! larger input must cost at most a generous multiple of k times the smaller one. A super-linear
//! (quadratic) regression costs k times more again and fails; ordinary noise does not.
//!
//! The comparison is a ratio of two timings taken in the same process, each the minimum of
//! several runs, so a slow or loaded machine scales both sides alike. No absolute budget is
//! asserted (the catastrophic-regression budgets live with the patterns).

// Test code may use threads, time and files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use pawells_core::secrets::{contains_secret, redact_object, redact_string, scan};
use serde_json::{Value, json};

/// Size step between the small and the large input.
const K: usize = 16;

/// Bytes of the small input.
const SMALL: usize = 16 * 1024;

/// Allowed multiple of `K` for the large/small cost ratio. Linear code stays near 1; a quadratic
/// regression is near `K` (16) times over.
const SLACK: u32 = 5;

/// Runs per measurement; the minimum is kept.
const RUNS: usize = 3;

/// Below this, the small timing is too short to compare; the large one is held to this floor
/// times the allowed ratio instead.
const FLOOR: Duration = Duration::from_millis(2);

/// Input shapes that exercise the keyword, URL, JWT, bearer, PEM and PII scanners with many
/// near-miss candidates and some real matches.
const UNITS: &[&str] = &[
    "password=hunter2 ",
    "token: abc ",
    "eyJa.eyJb ",
    "Bearer x ",
    "https://u:p@h/ ",
    "-----BEGIN ",
    "555-12-3456 ",
    "jane@example.com ",
    concat!("sk-a", "bcdefghijklmnopqrstuvwx "),
    "lorem ipsum dolor ",
];

/// Near misses only: every scanner gets candidates, none is reported.
const NEAR_MISSES: &[&str] = &[
    "password ",
    "token abc ",
    "eyJa.eyJb ",
    "Bearer x ",
    "https://h/ ",
    "-----BEGIN ",
    "auth ",
    "lorem ipsum dolor ",
];

fn repeated(units: &[&str], bytes: usize) -> String {
    let mut text = String::with_capacity(bytes + 64);
    let mut index = 0usize;
    while text.len() < bytes {
        text.push_str(units[index % units.len()]);
        index += 1;
    }
    text
}

fn crafted(bytes: usize) -> String {
    repeated(UNITS, bytes)
}

fn crafted_object(bytes: usize) -> Value {
    let text = crafted(bytes);
    let pieces: Vec<Value> = text
        .as_bytes()
        .chunks(256)
        .map(|chunk| json!({ "note": String::from_utf8_lossy(chunk), "n": 1 }))
        .collect();
    json!({ "items": pieces })
}

fn min_time(mut body: impl FnMut()) -> Duration {
    (0..RUNS)
        .map(|_| {
            let started = Instant::now();
            body();
            started.elapsed()
        })
        .min()
        .unwrap_or_default()
}

fn assert_near_linear(label: &str, small: impl FnMut(), large: impl FnMut()) {
    let small = min_time(small).max(FLOOR);
    let large = min_time(large);
    let k = u32::try_from(K).unwrap();
    let allowed = small * k * SLACK;
    assert!(
        large <= allowed,
        "{label}: {K}x the input cost {large:?}, more than {SLACK} x {K} x {small:?}: super-linear growth"
    );
}

#[test]
fn scan_grows_near_linearly() {
    let (small, large) = (crafted(SMALL), crafted(SMALL * K));
    assert!(scan(&small).found);
    assert_near_linear(
        "scan",
        || {
            black_box(scan(&small));
        },
        || {
            black_box(scan(&large));
        },
    );
}

#[test]
fn contains_secret_grows_near_linearly() {
    // No match anywhere, so `contains_secret` cannot stop early and scans the whole input.
    let (small, large) = (
        repeated(NEAR_MISSES, SMALL),
        repeated(NEAR_MISSES, SMALL * K),
    );
    assert!(!contains_secret(&small));
    assert_near_linear(
        "contains_secret",
        || {
            black_box(contains_secret(&small));
        },
        || {
            black_box(contains_secret(&large));
        },
    );
}

#[test]
fn redact_string_grows_near_linearly() {
    let (small, large) = (crafted(SMALL), crafted(SMALL * K));
    assert_ne!(redact_string(&small), small);
    assert_near_linear(
        "redact_string",
        || {
            black_box(redact_string(&small));
        },
        || {
            black_box(redact_string(&large));
        },
    );
}

#[test]
fn redact_object_grows_near_linearly() {
    let (small, large) = (crafted_object(SMALL), crafted_object(SMALL * K));
    assert_near_linear(
        "redact_object",
        || {
            black_box(redact_object(&small));
        },
        || {
            black_box(redact_object(&large));
        },
    );
}
