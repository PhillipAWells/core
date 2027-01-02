//! Allocation guards: the peak memory of `parse` and `Stream::parse` stays within a fixed multiple
//! of the input, an alias expansion is bounded, and input refused at a limit does not allocate in
//! proportion to what follows the limit. A failure means a real change in allocation behaviour, so
//! look at the counts before raising a bound.
//!
//! `allocation_counter` replaces the global allocator of this test binary and counts per thread.
//! It does not forward `realloc`: a growing buffer and its replacement are both live while copied.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use allocation_counter::AllocationInfo;
use pawells_core::yaml::{Options, Stream, parse, parse_all};

/// Runs `f` and returns its result with what it allocated.
fn measure<T>(f: impl FnOnce() -> T) -> (T, AllocationInfo) {
    let mut result = None;
    let counts = allocation_counter::measure(|| result = Some(f()));
    (result.unwrap(), counts)
}

/// A block mapping of 200 keys, each holding a sequence with a flow mapping and a flow sequence.
fn sample_text() -> String {
    let mut text = String::new();
    for i in 0..200 {
        text.push_str(&format!(
            "key{i}:\n  - a{i}\n  - {i}\n  - {{x: 1, y: [1, 2]}}\n"
        ));
    }
    text
}

fn len(text: &str) -> u64 {
    u64::try_from(text.len()).unwrap()
}

#[test]
fn parse_peak_is_a_bounded_multiple_of_the_input() {
    let text = sample_text();
    let options = Options::new();

    let (result, counts) = measure(|| parse(&text, &options).map(|_| ()));
    assert_eq!(result, Ok(()));
    assert_eq!(counts.count_current, 0);
    assert!(counts.bytes_max <= 256 * len(&text), "parse {counts:?}");

    let (result, counts) = measure(|| Stream::parse(&text, &options).map(|_| ()));
    assert_eq!(result, Ok(()));
    assert_eq!(counts.count_current, 0);
    assert!(counts.bytes_max <= 100 * len(&text), "stream {counts:?}");
}

#[test]
fn alias_expansion_is_bounded() {
    // 9 levels of 9 aliases each: a small text that expands to 9^4 leaves in the value tree.
    let bomb = "a: &a [x, x, x, x, x, x, x, x, x]\n\
        b: &b [*a, *a, *a, *a, *a, *a, *a, *a, *a]\n\
        c: &c [*b, *b, *b, *b, *b, *b, *b, *b, *b]\n\
        d: &d [*c, *c, *c, *c, *c, *c, *c, *c, *c]\n\
        e: [*d, *d, *d, *d, *d, *d, *d, *d, *d]\n";
    let (result, counts) = measure(|| parse_all(bomb, &Options::new()).map(|_| ()));
    assert_eq!(result, Ok(()));
    assert!(counts.bytes_max <= 8 * 1024 * 1024, "{counts:?}");
}

#[test]
fn refused_deep_input_does_not_allocate_per_trailing_byte() {
    let options = Options::new();
    for text in ["[".repeat(100_000), "- ".repeat(50_000)] {
        let (result, counts) = measure(|| parse(&text, &options).map(|_| ()));
        assert!(result.is_err());
        assert!(
            counts.bytes_max <= 4 * len(&text) + 64 * 1024,
            "{counts:?} for {} bytes",
            text.len()
        );
    }
}

#[test]
fn small_input_allocates_little() {
    let (result, counts) = measure(|| parse("a: 1\n", &Options::new()).map(|_| ()));
    assert_eq!(result, Ok(()));
    assert!(counts.count_total <= 64, "{counts:?}");
    assert!(counts.bytes_max <= 16 * 1024, "{counts:?}");
}
