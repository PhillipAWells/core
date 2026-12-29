//! Decoding is independent of how the input is split.
#![cfg(feature = "http")]

mod http_support;

use http_support::{run_requests, run_responses};
use pawells_core::http::{Error, Limits};

fn limits() -> Limits {
    Limits::default()
}

/// One corpus entry: the wire, the limits to decode it with and the expected final error.
type Case = (&'static [u8], Limits, Option<Error>);

fn requests() -> Vec<Case> {
    let tight_body = limits().with_max_body_bytes(4);
    vec![
        (
            b"GET /a HTTP/1.1\r\nHost: h\r\nAccept: x\r\n\r\n",
            limits(),
            None,
        ),
        (
            b"POST /b HTTP/1.1\r\nHost: h\r\nContent-Length: 11\r\n\r\nhello world",
            limits(),
            None,
        ),
        (
            b"POST /c HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
            limits(),
            None,
        ),
        (
            b"POST /d HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nX-T: 1\r\n\r\nGET /e HTTP/1.1\r\nHost: h\r\n\r\n",
            limits(),
            None,
        ),
        // Rejected inputs must be rejected the same way under every split.
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\na",
            limits(),
            Some(Error::SmugglingConflict),
        ),
        (
            b"GET /x HTTP/1.1\nHost: h\n\n",
            limits(),
            Some(Error::MalformedHead),
        ),
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
            limits(),
            Some(Error::InvalidChunk),
        ),
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nabc\r\n",
            limits(),
            Some(Error::InvalidChunk),
        ),
        (
            b"GET /x HTTP/1.1\r\nHost: h\r\nA: b\r\n c\r\n\r\n",
            limits(),
            Some(Error::MalformedHeader),
        ),
        // Oversize head.
        (
            b"GET /x HTTP/1.1\r\nHost: a-rather-long-host-name\r\n\r\n",
            limits().with_max_head_bytes(32),
            Some(Error::HeadTooLarge),
        ),
        // Too many headers.
        (
            b"GET /x HTTP/1.1\r\nHost: h\r\nA: 1\r\nB: 2\r\nC: 3\r\n\r\n",
            limits().with_max_headers(2),
            Some(Error::TooManyHeaders),
        ),
        // Chunk-size overflow (17 hex digits).
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\nFFFFFFFFFFFFFFFFF\r\n",
            limits(),
            Some(Error::InvalidChunk),
        ),
        // Conflicting Content-Length and Transfer-Encoding.
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\nabc",
            limits(),
            Some(Error::SmugglingConflict),
        ),
        // Invalid header bytes.
        (
            b"GET /x HTTP/1.1\r\nHost: h\r\nA: b\x00c\r\n\r\n",
            limits(),
            Some(Error::MalformedHeader),
        ),
        (
            b"GET /x HTTP/1.1\r\nHost: h\r\nA B: c\r\n\r\n",
            limits(),
            Some(Error::MalformedHeader),
        ),
        // Bad version.
        (
            b"GET /x HTTP/1.2\r\n\r\n",
            limits(),
            Some(Error::MalformedHead),
        ),
        // Oversize trailer section (the head itself fits).
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nX-A: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n\r\n",
            limits().with_max_head_bytes(56),
            Some(Error::HeadTooLarge),
        ),
        // Forbidden trailer.
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nHost: h\r\n\r\n",
            limits(),
            Some(Error::ForbiddenTrailer),
        ),
        // Body over its limit: declared, one chunk, and the total across chunks.
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nContent-Length: 5\r\n\r\nabcde",
            tight_body,
            Some(Error::BodyTooLarge),
        ),
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nabcde\r\n0\r\n\r\n",
            tight_body,
            Some(Error::BodyTooLarge),
        ),
        (
            b"POST /x HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
            tight_body,
            Some(Error::BodyTooLarge),
        ),
    ]
}

fn responses() -> Vec<Case> {
    vec![
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello",
            limits(),
            None,
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n",
            limits(),
            None,
        ),
        (b"HTTP/1.1 404 Not Found\r\n\r\nuntil close", limits(), None),
        (
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 204 No Content\r\n\r\n",
            limits(),
            None,
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\nx",
            limits(),
            Some(Error::SmugglingConflict),
        ),
        (
            b"HTTP/1.1 200 OK\r\nX-Long: aaaaaaaaaaaaaaaaaaaaaaaa\r\n\r\n",
            limits().with_max_head_bytes(32),
            Some(Error::HeadTooLarge),
        ),
        (
            b"HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\n\r\n",
            limits().with_max_headers(1),
            Some(Error::TooManyHeaders),
        ),
        (
            b"HTTP/1.1 200 OK\r\n\r\nabcde",
            limits().with_max_body_bytes(4),
            Some(Error::BodyTooLarge),
        ),
        // An until-close body that ends exactly at the limit is accepted at every split.
        (
            b"HTTP/1.1 200 OK\r\n\r\nabcd",
            limits().with_max_body_bytes(4),
            None,
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1x\r\n",
            limits(),
            Some(Error::InvalidChunk),
        ),
        (
            b"HTTP/1.2 200 OK\r\n\r\n",
            limits(),
            Some(Error::MalformedHead),
        ),
        (
            b"HTTP/1.1 101 Switching Protocols\r\n\r\n",
            limits(),
            Some(Error::UnsolicitedUpgrade),
        ),
    ]
}

#[test]
fn requests_every_two_way_split_and_byte_by_byte() {
    for (wire, lim, expected) in requests() {
        let whole = run_requests(&[wire], lim);
        assert_eq!(whole.1, expected, "{:?}", String::from_utf8_lossy(wire));
        for at in 0..=wire.len() {
            let (a, b) = wire.split_at(at);
            assert_eq!(
                run_requests(&[a, b], lim),
                whole,
                "split {at} of {:?}",
                String::from_utf8_lossy(wire)
            );
        }
        let bytes: Vec<&[u8]> = wire.chunks(1).collect();
        assert_eq!(run_requests(&bytes, lim), whole);
    }
}

#[test]
fn responses_every_two_way_split_and_byte_by_byte() {
    for (wire, lim, expected) in responses() {
        let whole = run_responses("GET", &[wire], lim);
        assert_eq!(whole.1, expected, "{:?}", String::from_utf8_lossy(wire));
        for at in 0..=wire.len() {
            let (a, b) = wire.split_at(at);
            assert_eq!(
                run_responses("GET", &[a, b], lim),
                whole,
                "split {at} of {:?}",
                String::from_utf8_lossy(wire)
            );
        }
        let bytes: Vec<&[u8]> = wire.chunks(1).collect();
        assert_eq!(run_responses("GET", &bytes, lim), whole);
    }
}

#[test]
fn heads_split_at_every_position_via_parse() {
    use pawells_core::http::RequestHead;
    let wire = b"GET /a HTTP/1.1\r\nHost: h\r\nAccept: x\r\n\r\n";
    let (whole, used) = RequestHead::parse(wire, &limits()).unwrap().unwrap();
    for at in 0..wire.len() {
        assert!(
            RequestHead::parse(&wire[..at], &limits())
                .unwrap()
                .is_none()
        );
    }
    assert_eq!(used, wire.len());
    assert_eq!(whole.headers().len(), 2);
}

#[test]
fn successful_runs_produce_expected_events() {
    let (events, err) = run_requests(&[requests()[2].0], limits());
    assert_eq!(err, None);
    assert_eq!(events.len(), 3);
    assert_eq!(events[1], "DATA hello world");
    assert_eq!(events[2], "END");
}

#[test]
fn trailer_sections_are_split_independent_at_every_pair_of_points() {
    // Trailer sections are scanned in runs; every two-point split of messages whose trailer
    // sections are valid, empty, oversize, folded or malformed gives the same transcript.
    let cases: &[(&[u8], Limits)] = &[
        (
            b"POST /t HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\nX-A: 1\r\nX-B: two\r\n\r\nGET /n HTTP/1.1\r\nHost: h\r\n\r\n",
            limits(),
        ),
        (
            b"POST /t HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\nGET /n HTTP/1.1\r\nHost: h\r\n\r\n",
            limits(),
        ),
        (
            b"POST /t HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nX-A: 1\r\nX-B: 2\r\n\r\n",
            limits().with_max_head_bytes(64),
        ),
        (
            b"POST /t HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nX-A: 1\r\n folded\r\n\r\n",
            limits(),
        ),
        (
            b"POST /t HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nX-A: 1\rX\r\n\r\n",
            limits(),
        ),
        (
            b"POST /t HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\nX\r\n\r\n",
            limits(),
        ),
    ];
    for (wire, lim) in cases {
        let whole = run_requests(&[wire], *lim);
        let body_start = wire.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        for a in body_start..=wire.len() {
            for b in a..=wire.len() {
                let pieces = [&wire[..a], &wire[a..b], &wire[b..]];
                assert_eq!(
                    run_requests(&pieces, *lim),
                    whole,
                    "split {a},{b} of {:?}",
                    String::from_utf8_lossy(wire)
                );
            }
        }
        let bytes: Vec<&[u8]> = wire.chunks(1).collect();
        assert_eq!(run_requests(&bytes, *lim), whole);
    }
}
