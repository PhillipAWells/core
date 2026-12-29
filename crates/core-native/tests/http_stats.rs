#![cfg(feature = "http-client")]

//! The process-wide counters of `pawells_core_native::http_client::http_stats`.
//!
//! One test function drives every request, so no other test of this binary changes the
//! counters between the snapshots. The server binds `127.0.0.1:0` only.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use pawells_core_native::http_client::{HttpClient, HttpError, HttpRequest};

#[test]
fn counters_follow_requests_connections_and_failures() {
    let before = pawells_core_native::http_client::http_stats();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut buf = [0u8; 1024];
        let _ = stream.read(&mut buf).unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .unwrap();
    });
    let client = HttpClient::new()
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(5))
        .write_timeout(Duration::from_secs(5));
    let ok = client
        .send(&HttpRequest::new(
            "GET",
            &format!("http://127.0.0.1:{port}/"),
        ))
        .unwrap();
    assert_eq!(ok.status(), 200);
    server.join().unwrap();

    let bad = client.send(&HttpRequest::new("GET", "not a url"));
    assert_eq!(bad.unwrap_err(), HttpError::InvalidUrl);

    let after = pawells_core_native::http_client::http_stats();
    assert_eq!(after.requests() - before.requests(), 2);
    assert_eq!(after.requests_ok() - before.requests_ok(), 1);
    assert_eq!(after.connections() - before.connections(), 1);
    assert_eq!(
        after.error_count("invalid_url") - before.error_count("invalid_url"),
        1
    );
    assert_eq!(after.errors_total() - before.errors_total(), 1);
    assert_eq!(after.tls_handshakes(), before.tls_handshakes());
}

#[test]
fn every_kind_has_a_distinct_snake_case_name() {
    let stats = pawells_core_native::http_client::http_stats();
    let mut names: Vec<&str> = stats.errors().iter().map(|(name, _)| *name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), stats.errors().len());
    assert!(
        names
            .iter()
            .all(|n| n.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'))
    );
    assert_eq!(HttpError::DeadlineExceeded.kind(), "deadline_exceeded");
    assert_eq!(stats.error_count("no_such_kind"), 0);
}
