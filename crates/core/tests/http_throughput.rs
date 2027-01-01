//! A std-only timing harness for the decoders.
//!
//! Without `PAWELLS_HTTP_BENCH` the test decodes the corpus once and checks the result, so it stays
//! cheap in a normal test run. With `PAWELLS_HTTP_BENCH=<iterations>` it also times that many
//! passes over the corpus and prints the throughput:
//!
//! ```text
//! PAWELLS_HTTP_BENCH=20000 cargo test -p pawells-core --features http,testing --release --test http_throughput -- --nocapture
//! ```
//!
//! The numbers are informational; nothing asserts on time or allocations. To count allocations, use
//! the `allocation-counter` dev-dependency in a test binary of its own, as
//! `tests/bson_allocations.rs` does: it replaces the global allocator without `unsafe` code here.
#![cfg(feature = "http")]
// Test code may use threads, time and files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::hint::black_box;
use std::time::Instant;

use pawells_core::http::{Event, Limits, Method, RequestDecoder, ResponseDecoder};

/// A representative mix: a small GET, a JSON POST, a chunked upload with trailers and a
/// pipelined pair.
const REQUESTS: &[&[u8]] = &[
    b"GET /api/v1/items?page=2&size=50 HTTP/1.1\r\nHost: service.example\r\nUser-Agent: bench/1.0\r\nAccept: application/json\r\nAccept-Encoding: gzip, deflate\r\nConnection: keep-alive\r\n\r\n",
    b"POST /api/v1/items HTTP/1.1\r\nHost: service.example\r\nContent-Type: application/json\r\nContent-Length: 45\r\n\r\n{\"name\":\"widget\",\"count\":12,\"tags\":[\"a\",\"b\"]}",
    b"PUT /upload HTTP/1.1\r\nHost: service.example\r\nTransfer-Encoding: chunked\r\n\r\n10\r\n0123456789abcdef\r\n10\r\n0123456789abcdef\r\n0\r\nX-Checksum: 1234\r\n\r\n",
    b"GET /a HTTP/1.1\r\nHost: h\r\n\r\nGET /b HTTP/1.1\r\nHost: h\r\n\r\n",
];

const RESPONSES: &[&[u8]] = &[
    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 27\r\nCache-Control: no-store\r\n\r\n{\"ok\":true,\"items\":[1,2,3]}",
    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n8\r\nabcdefgh\r\n8\r\nijklmnop\r\n0\r\n\r\n",
    b"HTTP/1.1 204 No Content\r\nDate: Thu, 03 Dec 2026 00:00:00 GMT\r\n\r\n",
];

/// Decodes `wire` with a fresh request decoder; returns (heads, body bytes).
fn decode_requests(wire: &[u8]) -> (usize, usize) {
    let mut dec = RequestDecoder::new(Limits::default());
    let (mut pos, mut heads, mut body) = (0, 0, 0);
    loop {
        let (used, event) = dec.decode(&wire[pos..]).expect("valid corpus");
        pos += used;
        match event {
            Event::Head(_) => heads += 1,
            Event::Data(d) => body += d.len(),
            Event::NeedMore => break,
            _ => {}
        }
    }
    dec.finish().expect("complete corpus");
    (heads, body)
}

/// Decodes `wire` with a fresh response decoder for `GET`; returns (heads, body bytes).
fn decode_response(wire: &[u8]) -> (usize, usize) {
    let mut dec = ResponseDecoder::new(Limits::default(), Method::new("GET").expect("token"));
    let (mut pos, mut heads, mut body) = (0, 0, 0);
    loop {
        let (used, event) = dec.decode(&wire[pos..]).expect("valid corpus");
        pos += used;
        match event {
            Event::Head(_) => heads += 1,
            Event::Data(d) => body += d.len(),
            Event::End | Event::NeedMore => break,
            _ => {}
        }
    }
    (heads, body)
}

fn one_pass() -> (usize, usize) {
    let mut totals = (0, 0);
    for wire in REQUESTS {
        let (h, b) = decode_requests(black_box(wire));
        totals = (totals.0 + h, totals.1 + b);
    }
    for wire in RESPONSES {
        let (h, b) = decode_response(black_box(wire));
        totals = (totals.0 + h, totals.1 + b);
    }
    totals
}

#[test]
fn decoder_throughput() {
    // 5 request heads and 3 response heads; 45 + 32 + 27 + 16 body bytes.
    assert_eq!(one_pass(), (8, 120));
    let Some(iterations) = std::env::var("PAWELLS_HTTP_BENCH")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
    else {
        return;
    };
    let corpus_bytes: usize = REQUESTS.iter().chain(RESPONSES).map(|w| w.len()).sum();
    let start = Instant::now();
    for _ in 0..iterations {
        black_box(one_pass());
    }
    let elapsed = start.elapsed().as_secs_f64();
    let total = corpus_bytes as f64 * f64::from(iterations);
    let messages = 8.0 * f64::from(iterations);
    println!(
        "http decode: {iterations} passes, {corpus_bytes} B/pass, {elapsed:.3} s, \
         {:.1} MiB/s, {:.0} messages/s",
        total / elapsed.max(f64::EPSILON) / (1024.0 * 1024.0),
        messages / elapsed.max(f64::EPSILON),
    );
}
