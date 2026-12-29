//! The process-wide decode counters of `pawells_core::http::stats`.
//!
//! One test function reads and checks the counters, so no other test of this binary changes
//! them between the snapshots.
#![cfg(feature = "http")]

use pawells_core::http::{Error, Limits, Method, RequestDecoder, ResponseDecoder};

#[test]
fn counters_follow_decoded_heads_and_failures_once() {
    let before = pawells_core::http::stats();

    let mut request = RequestDecoder::new(Limits::default());
    request
        .decode(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n")
        .unwrap();

    let mut response = ResponseDecoder::new(Limits::default(), Method::new("GET").unwrap());
    response.decode(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();

    // A bare LF is a malformed head; the sticky error replayed on the next call is not counted
    // again.
    let mut bad = RequestDecoder::new(Limits::default());
    assert_eq!(
        bad.decode(b"GET / HTTP/1.1\nHost: a\n\n").unwrap_err(),
        Error::MalformedHead
    );
    assert_eq!(bad.decode(b"x").unwrap_err(), Error::MalformedHead);

    let after = pawells_core::http::stats();
    assert_eq!(after.heads() - before.heads(), 2);
    assert_eq!(
        after.error_count("malformed_head") - before.error_count("malformed_head"),
        1
    );
    assert_eq!(after.errors_total() - before.errors_total(), 1);
}

#[test]
fn every_kind_has_a_distinct_snake_case_name() {
    let stats = pawells_core::http::stats();
    let mut names: Vec<&str> = stats.errors().iter().map(|(name, _)| *name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), stats.errors().len());
    assert!(
        names
            .iter()
            .all(|n| n.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
    );
    assert_eq!(Error::InvalidHost.kind(), "invalid_host");
    assert_eq!(stats.error_count("no_such_kind"), 0);
}
