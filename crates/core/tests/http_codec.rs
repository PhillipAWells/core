//! Rejection tables, request-smuggling guards, limits and encoders.
#![cfg(feature = "http")]

mod http_support;

use http_support::{run_requests, run_responses};
use pawells_core::http::{
    BodyDecoder, BodyEvent, BodyKind, ChunkedEncoder, Error, HeaderMap, LengthEncoder, Limits,
    Method, RequestHead, ResponseHead, Version,
};

fn lim() -> Limits {
    Limits::default()
}

fn parse_req(wire: &[u8]) -> Result<Option<(RequestHead, usize)>, Error> {
    RequestHead::parse(wire, &lim())
}

#[test]
fn parses_a_request_and_reports_used_bytes() {
    let (head, used) = parse_req(b"GET /p?q=1 HTTP/1.1\r\nHost: a\r\nX: 1\r\nx: 2\r\n\r\nrest")
        .unwrap()
        .unwrap();
    assert_eq!(head.method().as_str(), "GET");
    assert_eq!(head.target(), "/p?q=1");
    assert_eq!(head.version(), Version::Http11);
    assert_eq!(head.headers().get_all("X").collect::<Vec<_>>(), ["1", "2"]);
    assert_eq!(used, 44);
}

#[test]
fn partial_heads_need_more() {
    let wire = b"GET / HTTP/1.1\r\nHost: a\r\n\r\n";
    for n in 0..wire.len() {
        assert_eq!(parse_req(&wire[..n]).unwrap().map(|_| ()), None, "{n}");
    }
}

#[test]
fn malformed_head_table() {
    let cases: &[(&[u8], Error)] = &[
        (b"GET / HTTP/1.1\nHost: a\n\n", Error::MalformedHead),
        (b"GET / HTTP/1.1\r\nHost: a\n\r\n", Error::MalformedHead),
        (b"GET / HTTP/1.1\rHost: a\r\n\r\n", Error::MalformedHead),
        (b"\r\nGET / HTTP/1.1\r\n\r\n", Error::MalformedHead),
        (b"\nGET / HTTP/1.1\r\n\r\n", Error::MalformedHead),
        (b"GET / HTTP/2.0\r\n\r\n", Error::MalformedHead),
        (b"GET / HTTP/1.2\r\n\r\n", Error::MalformedHead),
        (b"GET /\r\n\r\n", Error::MalformedHead),
        (b"G(T / HTTP/1.1\r\nHost: h\r\n\r\n", Error::MalformedHead),
        (b"GET  / HTTP/1.1\r\n\r\n", Error::MalformedHead),
        (b"GET /a\x00b HTTP/1.1\r\n\r\n", Error::MalformedHead),
        (
            b"GET / HTTP/1.1\r\nHost: h\r\nHost : a\r\n\r\n",
            Error::MalformedHeader,
        ),
        (
            b"GET / HTTP/1.1\r\nHost: h\r\n: a\r\n\r\n",
            Error::MalformedHeader,
        ),
        (
            b"GET / HTTP/1.1\r\nHost: h\r\nHost\r\n\r\n",
            Error::MalformedHeader,
        ),
        (
            b"GET / HTTP/1.1\r\nHost: h\r\nA: b\x00c\r\n\r\n",
            Error::MalformedHeader,
        ),
        (
            b"GET / HTTP/1.1\r\nHost: h\r\nA: \xff\xfe\r\n\r\n",
            Error::MalformedHeader,
        ),
    ];
    for (wire, expected) in cases {
        assert_eq!(
            parse_req(wire).map(|_| ()),
            Err(*expected),
            "{:?}",
            String::from_utf8_lossy(wire)
        );
    }
}

#[test]
fn obsolete_line_fold_is_rejected() {
    for wire in [
        &b"GET / HTTP/1.1\r\nHost: h\r\nA: b\r\n c\r\n\r\n"[..],
        b"GET / HTTP/1.1\r\nHost: h\r\nA: b\r\n\tc\r\n\r\n",
        b"GET / HTTP/1.1\r\nHost: h\r\n A: b\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nA: b\r\n c\r\n\r\n",
    ] {
        let r = if wire.starts_with(b"HTTP") {
            ResponseHead::parse(wire, &lim()).map(|_| ())
        } else {
            parse_req(wire).map(|_| ())
        };
        assert_eq!(r, Err(Error::MalformedHeader));
    }
}

#[test]
fn head_size_limit_is_exact() {
    let wire = b"GET / HTTP/1.1\r\nHost: h\r\nA: b\r\n\r\n";
    let exact = lim().with_max_head_bytes(wire.len());
    assert!(RequestHead::parse(wire, &exact).unwrap().is_some());
    let small = lim().with_max_head_bytes(wire.len() - 1);
    assert_eq!(
        RequestHead::parse(wire, &small).map(|_| ()),
        Err(Error::HeadTooLarge)
    );
    // Without a terminator the limit still triggers once the buffer is full.
    let partial = &wire[..10];
    let tiny = lim().with_max_head_bytes(10);
    assert_eq!(
        RequestHead::parse(partial, &tiny).map(|_| ()),
        Err(Error::HeadTooLarge)
    );
    assert!(RequestHead::parse(&partial[..9], &tiny).unwrap().is_none());
}

#[test]
fn header_count_limit_is_exact() {
    let mut wire = b"GET / HTTP/1.1\r\nHost: h\r\n".to_vec();
    for i in 0..3 {
        wire.extend_from_slice(format!("H{i}: v\r\n").as_bytes());
    }
    wire.extend_from_slice(b"\r\n");
    let ok = lim().with_max_headers(4);
    assert_eq!(
        RequestHead::parse(&wire, &ok)
            .unwrap()
            .unwrap()
            .0
            .headers()
            .len(),
        4
    );
    let less = lim().with_max_headers(3);
    assert_eq!(
        RequestHead::parse(&wire, &less).map(|_| ()),
        Err(Error::TooManyHeaders)
    );
    let zero = lim().with_max_headers(0);
    assert!(
        RequestHead::parse(b"GET / HTTP/1.0\r\n\r\n", &zero)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        ResponseHead::parse(b"HTTP/1.1 200 OK\r\nA: b\r\n\r\n", &zero).map(|_| ()),
        Err(Error::TooManyHeaders)
    );
}

#[test]
fn response_parsing() {
    let (head, used) = ResponseHead::parse(b"HTTP/1.0 200 \r\nA: b\r\n\r\n", &lim())
        .unwrap()
        .unwrap();
    assert_eq!(
        (head.version(), head.status(), head.reason()),
        (Version::Http10, 200, "")
    );
    assert_eq!(used, 23);
    let cases: &[(&[u8], Error)] = &[
        (b"HTTP/1.1 99 X\r\n\r\n", Error::MalformedHead),
        (b"HTTP/1.1 600 X\r\n\r\n", Error::MalformedHead),
        (b"HTTP/1.1 2000 X\r\n\r\n", Error::MalformedHead),
        (b"HTTP/1.1 abc X\r\n\r\n", Error::MalformedHead),
        (b"HTTP/1.1 200 X\nA: b\n\n", Error::MalformedHead),
        (b"HTTP/3 200 X\r\n\r\n", Error::MalformedHead),
    ];
    for (bad, expected) in cases {
        assert_eq!(
            ResponseHead::parse(bad, &lim()).map(|_| ()),
            Err(*expected),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
    }
}

#[test]
fn errors_never_echo_input() {
    let secret = b"GET /SECRET-TARGET HTTP/1.1\r\nHost: h\r\nX-Token: SECRET-VALUE\x00\r\n\r\n";
    let err = parse_req(secret).unwrap_err();
    assert!(!err.to_string().contains("SECRET"));
    assert!(!format!("{err:?}").contains("SECRET"));
}

fn framing_of(wire: &[u8]) -> Result<BodyKind, Error> {
    let (head, _) = parse_req(wire).unwrap().unwrap();
    BodyKind::for_request(&head, &lim())
}

#[test]
fn request_smuggling_table() {
    let cases: &[(&[u8], Result<BodyKind, Error>)] = &[
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 3\r\nContent-Length: 3\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 3\r\ncontent-length: 4\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 3, 3\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: +3\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: -3\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 0x3\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length:\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\nContent-Length: 3\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: gzip, chunked\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked, gzip\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: identity\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.0\r\nTransfer-Encoding: chunked\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 99999999999999999999999\r\n\r\n",
            Err(Error::BodyTooLarge),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1048577\r\n\r\n",
            Err(Error::BodyTooLarge),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1048576\r\n\r\n",
            Ok(BodyKind::Length(1_048_576)),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 0\r\n\r\n",
            Ok(BodyKind::None),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 007\r\n\r\n",
            Ok(BodyKind::Length(7)),
        ),
        (
            b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: Chunked\r\n\r\n",
            Ok(BodyKind::Chunked),
        ),
        (b"GET / HTTP/1.1\r\nHost: h\r\n\r\n", Ok(BodyKind::None)),
    ];
    for (wire, expected) in cases {
        assert_eq!(
            &framing_of(wire),
            expected,
            "{:?}",
            String::from_utf8_lossy(wire)
        );
    }
}

#[test]
fn decoder_applies_smuggling_guards_before_any_body_byte() {
    let wire =
        b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\nabc";
    let (events, err) = run_requests(&[wire], lim());
    assert!(events.is_empty());
    assert_eq!(err, Some(Error::SmugglingConflict));
}

#[test]
fn response_framing() {
    let l = lim();
    let resp = |w: &[u8]| ResponseHead::parse(w, &l).unwrap().unwrap().0;
    let get = Method::new("GET").unwrap();
    let head = Method::new("HEAD").unwrap();
    let connect = Method::new("CONNECT").unwrap();
    let ok = resp(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n");
    assert_eq!(
        BodyKind::for_response(&get, &ok, &l),
        Ok(BodyKind::Length(4))
    );
    assert_eq!(BodyKind::for_response(&head, &ok, &l), Ok(BodyKind::None));
    for status in [
        "100 Continue",
        "101 Switching",
        "204 No Content",
        "304 Not Modified",
    ] {
        let r = resp(format!("HTTP/1.1 {status}\r\nContent-Length: 4\r\n\r\n").as_bytes());
        assert_eq!(
            BodyKind::for_response(&get, &r, &l),
            Ok(BodyKind::None),
            "{status}"
        );
    }
    let tunnel = resp(b"HTTP/1.1 200 OK\r\n\r\n");
    assert_eq!(
        BodyKind::for_response(&connect, &tunnel, &l),
        Ok(BodyKind::None)
    );
    assert_eq!(
        BodyKind::for_response(&get, &tunnel, &l),
        Ok(BodyKind::UntilClose)
    );
    let both = resp(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n");
    assert_eq!(
        BodyKind::for_response(&get, &both, &l),
        Err(Error::SmugglingConflict)
    );
}

#[test]
fn response_framing_edge_cases() {
    // Tight limits: a declared length of 1000 is over the body limit.
    let tight = Limits::new().with_max_body_bytes(4);
    let resp = |w: &[u8]| ResponseHead::parse(w, &lim()).unwrap().unwrap().0;
    let cases: &[(&str, &[u8], Result<BodyKind, Error>)] = &[
        // A response with a body is still held against the limit.
        (
            "GET",
            b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n",
            Err(Error::BodyTooLarge),
        ),
        // Responses without a body ignore the limit: the length describes the representation.
        (
            "HEAD",
            b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n",
            Ok(BodyKind::None),
        ),
        (
            "GET",
            b"HTTP/1.1 304 Not Modified\r\nContent-Length: 1000\r\n\r\n",
            Ok(BodyKind::None),
        ),
        (
            "GET",
            b"HTTP/1.1 100 Continue\r\nContent-Length: 1000\r\n\r\n",
            Ok(BodyKind::None),
        ),
        (
            "GET",
            b"HTTP/1.1 101 Switching Protocols\r\nContent-Length: 1000\r\n\r\n",
            Ok(BodyKind::None),
        ),
        (
            "GET",
            b"HTTP/1.1 204 No Content\r\nContent-Length: 1000\r\n\r\n",
            Ok(BodyKind::None),
        ),
        (
            "CONNECT",
            b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n",
            Ok(BodyKind::None),
        ),
        // A 2xx to CONNECT has no body whatever its framing fields say.
        (
            "CONNECT",
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n",
            Ok(BodyKind::None),
        ),
        (
            "CONNECT",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            Ok(BodyKind::None),
        ),
        // The smuggling guards still apply to responses without a body.
        (
            "HEAD",
            b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            "GET",
            b"HTTP/1.1 304 Not Modified\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            "CONNECT",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            "HEAD",
            b"HTTP/1.1 200 OK\r\nContent-Length: +5\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        // A length too large for u64 is rejected for every response.
        (
            "HEAD",
            b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999999999999999\r\n\r\n",
            Err(Error::BodyTooLarge),
        ),
        // Transfer-Encoding on HTTP/1.0.
        (
            "GET",
            b"HTTP/1.0 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        (
            "HEAD",
            b"HTTP/1.0 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            Err(Error::SmugglingConflict),
        ),
        // A non-2xx response to CONNECT has a body as usual.
        (
            "CONNECT",
            b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 4\r\n\r\n",
            Ok(BodyKind::Length(4)),
        ),
        (
            "CONNECT",
            b"HTTP/1.1 502 Bad Gateway\r\nTransfer-Encoding: chunked\r\n\r\n",
            Ok(BodyKind::Chunked),
        ),
        (
            "CONNECT",
            b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n",
            Ok(BodyKind::UntilClose),
        ),
        (
            "CONNECT",
            b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 1000\r\n\r\n",
            Err(Error::BodyTooLarge),
        ),
    ];
    for (method, wire, expected) in cases {
        let method = Method::new(method).unwrap();
        assert_eq!(
            &BodyKind::for_response(&method, &resp(wire), &tight),
            expected,
            "{method:?} {:?}",
            String::from_utf8_lossy(wire)
        );
    }
}

#[test]
fn response_decoder_ignores_the_body_limit_without_a_body() {
    use pawells_core::http::{Event, ResponseDecoder};
    let tight = Limits::new().with_max_body_bytes(4);
    // A HEAD response with a large length, then the next response on the connection.
    let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
    let mut dec = ResponseDecoder::new(tight, Method::new("HEAD").unwrap());
    let (mut pos, event) = dec.decode(wire).unwrap();
    assert!(matches!(event, Event::Head(ref h) if h.status() == 200));
    assert_eq!(dec.decode(&wire[pos..]).unwrap(), (0, Event::End));
    dec.set_request_method(Method::new("GET").unwrap()).unwrap();
    let (used, event) = dec.decode(&wire[pos..]).unwrap();
    assert!(matches!(event, Event::Head(_)));
    pos += used;
    let (used, event) = dec.decode(&wire[pos..]).unwrap();
    assert_eq!(event, Event::Data(b"ok"));
    pos += used;
    assert_eq!(dec.decode(&wire[pos..]).unwrap(), (0, Event::End));
    assert_eq!(pos, wire.len());
    assert_eq!(dec.finish(), Ok(()));

    // The same through the transcript helper, for a 304 to GET.
    let wire = b"HTTP/1.1 304 Not Modified\r\nContent-Length: 1000\r\n\r\n";
    let (events, err) = run_responses("GET", &[wire], tight);
    assert_eq!(err, None);
    assert_eq!(events.len(), 2); // HEAD END

    // A non-2xx response to CONNECT is a normal response, not a tunnel.
    let wire = b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 2\r\n\r\nnoNEXT";
    let mut dec = ResponseDecoder::new(lim(), Method::new("CONNECT").unwrap());
    let (mut pos, _) = dec.decode(wire).unwrap();
    let (used, event) = dec.decode(&wire[pos..]).unwrap();
    assert_eq!(event, Event::Data(b"no"));
    pos += used;
    assert_eq!(dec.decode(&wire[pos..]).unwrap(), (0, Event::End));
    assert!(!dec.is_upgraded());
}

#[test]
fn content_length_body_stops_at_its_length() {
    let wire = b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 4\r\n\r\nabcdNEXT";
    let (events, err) = run_requests(&[wire], lim());
    // "NEXT" starts a following message that never completes.
    assert_eq!(err, Some(Error::Incomplete));
    assert_eq!(events.last().unwrap(), "END");
}

#[test]
fn trailing_partial_message_is_incomplete_on_finish() {
    let (events, err) = run_requests(
        &[b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 4\r\n\r\nab"],
        lim(),
    );
    assert_eq!(err, Some(Error::Incomplete));
    assert_eq!(events.last().unwrap(), "DATA ab");
    let (events, err) = run_requests(&[b"GET / HTTP/1.1\r\nHost: h\r\n\r\nGET / HT"], lim());
    assert_eq!(err, Some(Error::Incomplete));
    assert_eq!(events.last().unwrap(), "END");
    let (_, err) = run_requests(&[b"GET / HTTP/1.1\r\nHost: h\r\n\r\n"], lim());
    assert_eq!(err, None);
}

#[test]
fn body_limit_negative_tests() {
    let l = lim().with_max_body_bytes(4);
    // Declared length over the limit: rejected at the head, no body byte is read.
    let (events, err) = run_requests(
        &[b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 5\r\n\r\nabcde"],
        l,
    );
    assert!(events.is_empty());
    assert_eq!(err, Some(Error::BodyTooLarge));
    // Exactly at the limit is fine.
    let (_, err) = run_requests(
        &[b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 4\r\n\r\nabcd"],
        l,
    );
    assert_eq!(err, None);
    // Chunk size over the limit is rejected before its data is yielded.
    let (events, err) = run_requests(
        &[b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nabcde\r\n0\r\n\r\n"],
        l,
    );
    assert_eq!(events.len(), 1);
    assert_eq!(err, Some(Error::BodyTooLarge));
    // The total across chunks counts.
    let (_, err) = run_requests(
        &[b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n"],
        l,
    );
    assert_eq!(err, Some(Error::BodyTooLarge));
    // A chunk size that overflows u64 is invalid, not a panic.
    let (_, err) = run_requests(
        &[b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\nFFFFFFFFFFFFFFFFF\r\n"],
        l,
    );
    assert_eq!(err, Some(Error::InvalidChunk));
    let (_, err) = run_requests(
        &[b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\nFFFFFFFFFFFFFFFF\r\n"],
        l,
    );
    assert_eq!(err, Some(Error::BodyTooLarge));
    // Until-close bodies obey the limit: the bytes that fit are data, then the error, for the
    // whole input and for a split before the excess alike.
    let wire: &[u8] = b"HTTP/1.1 200 OK\r\n\r\nabcde";
    let whole = run_responses("GET", &[wire], l);
    assert_eq!(whole.0.get(1).map(String::as_str), Some("DATA abcd"));
    assert_eq!(whole.0.len(), 2);
    assert_eq!(whole.1, Some(Error::BodyTooLarge));
    let (a, b) = wire.split_at(wire.len() - 3);
    assert_eq!(run_responses("GET", &[a, b], l), whole);
    let (events, err) = run_responses("GET", &[b"HTTP/1.1 200 OK\r\n\r\nabcd"], l);
    assert_eq!(err, None);
    assert_eq!(events.get(1).map(String::as_str), Some("DATA abcd"));
}

#[test]
fn until_close_body_yields_what_fits_then_fails() {
    let l = lim().with_max_body_bytes(4);
    let mut dec = BodyDecoder::new(BodyKind::UntilClose, &l).unwrap();
    assert_eq!(dec.decode(b"abcde").unwrap(), (4, BodyEvent::Data(b"abcd")));
    assert_eq!(dec.decode(b"e").unwrap_err(), Error::BodyTooLarge);
    // The error is held.
    assert_eq!(dec.decode(b"").unwrap_err(), Error::BodyTooLarge);
    assert_eq!(dec.finish(), Err(Error::BodyTooLarge));

    // Exactly at the limit: no error until a byte past it arrives.
    let mut dec = BodyDecoder::new(BodyKind::UntilClose, &l).unwrap();
    assert_eq!(dec.decode(b"ab").unwrap(), (2, BodyEvent::Data(b"ab")));
    assert_eq!(dec.decode(b"cd").unwrap(), (2, BodyEvent::Data(b"cd")));
    assert_eq!(dec.decode(b"").unwrap(), (0, BodyEvent::NeedMore));
    assert_eq!(dec.finish(), Ok(()));
    assert_eq!(dec.decode(b"x").unwrap_err(), Error::BodyTooLarge);
}

#[test]
fn chunk_framing_rejection_table() {
    let head = b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n";
    let cases: &[(&[u8], Error)] = &[
        (b"\r\n", Error::InvalidChunk),
        (b"g\r\n", Error::InvalidChunk),
        (b"-1\r\n", Error::InvalidChunk),
        (b" 1\r\n", Error::InvalidChunk),
        (b"1 \r\n", Error::InvalidChunk),
        (b"1;ext=1\r\na\r\n0\r\n\r\n", Error::InvalidChunk),
        (b"1\na\r\n", Error::InvalidChunk),
        (b"1\r\nab\r\n", Error::InvalidChunk),
        (b"1\r\na\n", Error::InvalidChunk),
        (b"1\r\na\rX", Error::InvalidChunk),
        (b"1\r\na\r\n0\r\nX-A: b\n\r\n", Error::InvalidChunk),
        (b"0\r\nContent-Length: 1\r\n\r\n", Error::SmugglingConflict),
        (
            b"0\r\ntransfer-encoding: x\r\n\r\n",
            Error::SmugglingConflict,
        ),
        (b"0\r\nA: b\r\n c\r\n\r\n", Error::MalformedHeader),
        (b"0\r\nA B: c\r\n\r\n", Error::MalformedHeader),
        (b"0\r\nA\r\n\r\n", Error::MalformedHeader),
    ];
    for (body, expected) in cases {
        let mut wire = head.to_vec();
        wire.extend_from_slice(body);
        let (_, err) = run_requests(&[&wire], lim());
        assert_eq!(err, Some(*expected), "{:?}", String::from_utf8_lossy(body));
    }
}

#[test]
fn trailers_are_decoded_and_limited() {
    let head = b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n";
    let mut wire = head.to_vec();
    wire.extend_from_slice(b"1\r\na\r\n0\r\nX-A: b\r\nX-C: d\r\nX-E: f\r\n\r\n");
    let (events, err) = run_requests(&[&wire], lim());
    assert_eq!(err, None);
    assert_eq!(
        events[events.len() - 2],
        "TRAILERS [(\"X-A\", \"b\"), (\"X-C\", \"d\"), (\"X-E\", \"f\")]"
    );

    // Trailer count: three fields fit a limit of three; with two (enough for the head's two
    // fields), the head and the data were already reported, so the error comes from the
    // trailer section.
    let (_, err) = run_requests(&[&wire], lim().with_max_headers(3));
    assert_eq!(err, None);
    let (events, err) = run_requests(&[&wire], lim().with_max_headers(2));
    assert_eq!(err, Some(Error::TooManyHeaders));
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(events[0].starts_with("HEAD POST / HTTP/1.1"), "{events:?}");
    assert_eq!(events[1], "DATA a");

    // Trailer bytes: a section of exactly `max_head_bytes` fits, one byte more does not. The
    // head is shorter than the limit, so the HEAD event comes first.
    let section = format!("X-A: {}\r\n\r\n", "a".repeat(60));
    let mut big = head.to_vec();
    big.extend_from_slice(b"0\r\n");
    big.extend_from_slice(section.as_bytes());
    assert!(head.len() < section.len());
    let exact = lim().with_max_head_bytes(section.len());
    let (events, err) = run_requests(&[&big], exact);
    assert_eq!(err, None);
    assert_eq!(events.len(), 3, "{events:?}"); // HEAD TRAILERS END
    let (events, err) = run_requests(&[&big], exact.with_max_head_bytes(section.len() - 1));
    assert_eq!(err, Some(Error::HeadTooLarge));
    assert_eq!(events.len(), 1, "{events:?}");
    assert!(events[0].starts_with("HEAD POST / HTTP/1.1"), "{events:?}");
}

#[test]
fn forbidden_trailers_are_rejected() {
    let head = b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n";
    for name in [
        "Host",
        "authorization",
        "Proxy-Authorization",
        "Cookie",
        "Set-Cookie",
        "Content-Type",
        "Content-Encoding",
        "Content-Range",
        "Trailer",
        "TE",
        "Connection",
        "Upgrade",
        "Cache-Control",
        "Expect",
        "Max-Forwards",
        "Pragma",
        "Range",
        "Age",
        "Expires",
        "Date",
        "Location",
        "Retry-After",
        "Vary",
        "Warning",
        "WWW-Authenticate",
        "Proxy-Authenticate",
    ] {
        let mut wire = head.to_vec();
        wire.extend_from_slice(format!("0\r\nX-Ok: 1\r\n{name}: v\r\n\r\n").as_bytes());
        let (events, err) = run_requests(&[&wire], lim());
        assert_eq!(err, Some(Error::ForbiddenTrailer), "{name}");
        assert_eq!(events.len(), 1, "{name}");

        let mut t = HeaderMap::new();
        t.append(name, "v").unwrap();
        let mut out = Vec::new();
        let mut enc = ChunkedEncoder::new();
        assert_eq!(
            enc.finish(Some(&t), &mut out),
            Err(Error::ForbiddenTrailer),
            "{name}"
        );
        assert!(out.is_empty());
    }
    // Framing fields are smuggling conflicts even after a forbidden field.
    let mut wire = head.to_vec();
    wire.extend_from_slice(b"0\r\nHost: h\r\nContent-Length: 1\r\n\r\n");
    let (_, err) = run_requests(&[&wire], lim());
    assert_eq!(err, Some(Error::SmugglingConflict));
    // Ordinary trailers still pass.
    let mut wire = head.to_vec();
    wire.extend_from_slice(b"0\r\nServer-Timing: x\r\nX-Checksum: 1\r\n\r\n");
    let (_, err) = run_requests(&[&wire], lim());
    assert_eq!(err, None);
}

#[test]
fn decoder_errors_are_sticky() {
    use pawells_core::http::{RequestDecoder, ResponseDecoder};
    let mut req = RequestDecoder::new(lim());
    let e = req
        .decode(b"GET / HTTP/1.1\r\nHost: h\r\nA B: c\r\n\r\n")
        .unwrap_err();
    assert_eq!(e, Error::MalformedHeader);
    assert_eq!(
        req.decode(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n")
            .unwrap_err(),
        e
    );
    assert_eq!(req.decode(b"").unwrap_err(), e);
    assert_eq!(req.finish(), Err(e));
    assert_eq!(req.mark_upgraded(), Err(e));

    let mut resp = ResponseDecoder::new(lim(), Method::new("GET").unwrap());
    let e = resp.decode(b"HTTP/1.1 99 X\r\n\r\n").unwrap_err();
    assert_eq!(e, Error::MalformedHead);
    assert_eq!(
        resp.decode(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .unwrap_err(),
        e
    );
    assert_eq!(resp.finish(), Err(e));
    assert!(!resp.is_upgraded());
}

#[test]
fn tiny_limits_behave_as_documented() {
    // The smallest head is an HTTP/1.0 request, which needs no `Host` field.
    let get = b"GET / HTTP/1.0\r\n\r\n";
    assert_eq!(get.len(), 18);
    // max_head_bytes 0: every call fails, even with empty input.
    let zero = lim().with_max_head_bytes(0);
    let mut dec = pawells_core::http::RequestDecoder::new(zero);
    assert_eq!(dec.decode(b"").unwrap_err(), Error::HeadTooLarge);
    assert_eq!(
        RequestHead::parse(b"", &zero).map(|_| ()),
        Err(Error::HeadTooLarge)
    );
    // Below the smallest head every message is rejected; at it the smallest head fits.
    assert_eq!(
        run_requests(&[get], lim().with_max_head_bytes(17)).1,
        Some(Error::HeadTooLarge)
    );
    assert_eq!(run_requests(&[get], lim().with_max_head_bytes(18)).1, None);
    // max_headers 0: no field at all.
    let none = lim().with_max_headers(0);
    assert_eq!(run_requests(&[get], none).1, None);
    assert_eq!(
        run_requests(&[b"GET / HTTP/1.0\r\nA: b\r\n\r\n"], none).1,
        Some(Error::TooManyHeaders)
    );
    // max_body_bytes 0: only empty bodies.
    let empty = lim().with_max_body_bytes(0);
    for ok in [
        &b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 0\r\n\r\n"[..],
        b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
    ] {
        assert_eq!(run_requests(&[ok], empty).1, None);
    }
    for bad in [
        &b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\n\r\na"[..],
        b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n1\r\na\r\n0\r\n\r\n",
    ] {
        assert_eq!(run_requests(&[bad], empty).1, Some(Error::BodyTooLarge));
    }
    assert_eq!(
        run_responses("GET", &[b"HTTP/1.1 200 OK\r\n\r\na"], empty).1,
        Some(Error::BodyTooLarge)
    );
}

#[test]
fn body_decoder_direct_use() {
    let mut dec = BodyDecoder::new(BodyKind::Chunked, &lim()).unwrap();
    assert_eq!(dec.finish(), Err(Error::Incomplete));
    let (used, ev) = dec.decode(b"1\r\nx\r\n0\r\n\r\nEXTRA").unwrap();
    assert_eq!((used, ev), (4, BodyEvent::Data(b"x")));
    let (used, ev) = dec.decode(b"\r\n0\r\n\r\nEXTRA").unwrap();
    assert_eq!((used, ev), (7, BodyEvent::End));
    assert!(dec.is_done());
    assert_eq!(dec.decode(b"EXTRA").unwrap(), (0, BodyEvent::End));
    // A failed decoder stays failed.
    let mut bad = BodyDecoder::new(BodyKind::Chunked, &lim()).unwrap();
    assert_eq!(bad.decode(b"x").unwrap_err(), Error::InvalidChunk);
    assert_eq!(bad.decode(b"1").unwrap_err(), Error::InvalidChunk);
    assert_eq!(bad.finish(), Err(Error::InvalidChunk));
}

#[test]
fn encoders() {
    let mut out = Vec::new();
    let mut enc = ChunkedEncoder::new();
    enc.encode_chunk(b"", &mut out).unwrap();
    assert!(out.is_empty());
    enc.encode_chunk(&[b'a'; 26], &mut out).unwrap();
    assert!(out.starts_with(b"1a\r\n"));
    let mut t = HeaderMap::new();
    t.append("Content-Length", "1").unwrap();
    assert_eq!(
        enc.finish(Some(&t), &mut out),
        Err(Error::SmugglingConflict)
    );
    enc.finish(None, &mut out).unwrap();
    let written = out.len();
    // Misuse after finish is an encoder state error, not a framing error.
    assert_eq!(enc.finish(None, &mut out), Err(Error::InvalidState));
    assert_eq!(enc.encode_chunk(b"a", &mut out), Err(Error::InvalidState));
    assert_eq!(enc.encode_chunk(b"", &mut out), Err(Error::InvalidState));
    assert_eq!(out.len(), written);

    let mut le = LengthEncoder::new(2);
    let mut out = Vec::new();
    le.encode(b"a", &mut out).unwrap();
    assert_eq!(le.finish(), Err(Error::Incomplete));
    assert_eq!(le.encode(b"bc", &mut out), Err(Error::InvalidState));
    assert_eq!(out, b"a");
    le.encode(b"b", &mut out).unwrap();
    le.finish().unwrap();
    assert_eq!(le.encode(b"x", &mut out), Err(Error::InvalidState));
    le.encode(b"", &mut out).unwrap();
    assert_eq!(out, b"ab");
}

#[test]
fn try_encode_applies_the_framing_guards() {
    let req = |fields: &[(&str, &str)], version| {
        let mut h = HeaderMap::new();
        for (n, v) in fields {
            h.append(n, v).unwrap();
        }
        RequestHead::new(Method::new("POST").unwrap(), "/", version, h).unwrap()
    };
    let v11 = Version::Http11;
    type Case<'a> = (&'a [(&'a str, &'a str)], Version, Result<(), Error>);
    let cases: &[Case] = &[
        (&[("Content-Length", "3")], v11, Ok(())),
        (&[("Transfer-Encoding", "chunked")], v11, Ok(())),
        (&[], v11, Ok(())),
        (
            &[("Content-Length", "3"), ("Transfer-Encoding", "chunked")],
            v11,
            Err(Error::SmugglingConflict),
        ),
        (
            &[("Content-Length", "3"), ("content-length", "3")],
            v11,
            Err(Error::SmugglingConflict),
        ),
        (
            &[
                ("Transfer-Encoding", "chunked"),
                ("Transfer-Encoding", "chunked"),
            ],
            v11,
            Err(Error::SmugglingConflict),
        ),
        (
            &[("Transfer-Encoding", "chunked, gzip")],
            v11,
            Err(Error::SmugglingConflict),
        ),
        (
            &[("Transfer-Encoding", "gzip")],
            v11,
            Err(Error::SmugglingConflict),
        ),
        (
            &[("Content-Length", "+3")],
            v11,
            Err(Error::SmugglingConflict),
        ),
        (
            &[("Transfer-Encoding", "chunked")],
            Version::Http10,
            Err(Error::SmugglingConflict),
        ),
        (
            &[("Content-Length", "99999999999999999999999")],
            v11,
            Err(Error::BodyTooLarge),
        ),
        // No body limit applies to outgoing heads.
        (&[("Content-Length", "18446744073709551615")], v11, Ok(())),
    ];
    for (fields, version, expected) in cases {
        let head = req(fields, *version);
        let mut out = Vec::new();
        assert_eq!(&head.try_encode(&mut out), expected, "{fields:?}");
        if expected.is_ok() {
            let mut plain = Vec::new();
            head.encode(&mut plain);
            assert_eq!(out, plain);
        } else {
            assert!(out.is_empty());
        }
        let mut h = HeaderMap::new();
        for (n, v) in *fields {
            h.append(n, v).unwrap();
        }
        let resp = ResponseHead::new(*version, 200, "OK", h).unwrap();
        let mut out = Vec::new();
        assert_eq!(&resp.try_encode(&mut out), expected, "{fields:?}");
        assert_eq!(out.is_empty(), expected.is_err());
    }
}

#[test]
fn non_ascii_targets_are_rejected() {
    let m = Method::new("GET").unwrap();
    for target in ["/caf\u{e9}", "/\u{7f}", "/a\tb", "/\u{1F600}"] {
        assert_eq!(
            RequestHead::new(m.clone(), target, Version::Http11, HeaderMap::new()),
            Err(Error::MalformedHead),
            "{target:?}"
        );
    }
    assert!(RequestHead::new(m, "/~!*'();:@&=+$,/?#[]", Version::Http11, HeaderMap::new()).is_ok());
    for wire in [
        "GET /caf\u{e9} HTTP/1.1\r\n\r\n".as_bytes(),
        b"GET /\x80 HTTP/1.1\r\n\r\n",
        b"GET /\xff HTTP/1.1\r\n\r\n",
    ] {
        assert_eq!(
            parse_req(wire).map(|_| ()),
            Err(Error::MalformedHead),
            "{wire:?}"
        );
    }
}

#[test]
fn request_head_debug_hides_the_query() {
    let wire = b"GET /cb?token=SECRET-Q&a=1 HTTP/1.1\r\nHost: h\r\n\r\n";
    let (head, _) = parse_req(wire).unwrap().unwrap();
    let shown = format!("{head:?}");
    assert!(!shown.contains("SECRET-Q"), "{shown}");
    assert!(shown.contains("/cb?<redacted>"), "{shown}");
    assert_eq!(head.target(), "/cb?token=SECRET-Q&a=1");
    let mut dec = pawells_core::http::RequestDecoder::new(lim());
    let (_, event) = dec.decode(wire).unwrap();
    assert!(!format!("{event:?}").contains("SECRET-Q"));
    let plain = parse_req(b"GET /p HTTP/1.1\r\nHost: h\r\n\r\n")
        .unwrap()
        .unwrap()
        .0;
    assert!(format!("{plain:?}").contains("/p"));
    assert!(!format!("{plain:?}").contains("redacted>\""));
}

#[test]
fn header_map_debug_redacts_credentials() {
    let mut h = HeaderMap::new();
    for (n, v) in [
        ("Authorization", "Bearer SECRET-1"),
        ("proxy-authorization", "Basic SECRET-2"),
        ("Cookie", "sid=SECRET-3"),
        ("SET-COOKIE", "sid=SECRET-4"),
        ("X-Api-Key", "SECRET-5"),
        ("X-Auth-Token", "SECRET-6"),
        ("Host", "visible.example"),
    ] {
        h.append(n, v).unwrap();
    }
    let shown = format!("{h:?}");
    assert!(!shown.contains("SECRET"), "{shown}");
    assert!(shown.contains("visible.example"), "{shown}");
    assert!(shown.contains("<redacted>"), "{shown}");
    assert_eq!(h.get("authorization"), Some("Bearer SECRET-1"));

    // Containing types inherit the redaction.
    let wire = b"GET / HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer SECRET-1\r\n\r\n";
    let (head, _) = parse_req(wire).unwrap().unwrap();
    assert!(!format!("{head:?}").contains("SECRET"));
    let mut dec = pawells_core::http::RequestDecoder::new(lim());
    let (_, event) = dec.decode(wire).unwrap();
    assert!(!format!("{event:?}").contains("SECRET"));
    // A partly buffered head is not printed either.
    let mut dec = pawells_core::http::RequestDecoder::new(lim());
    dec.decode(b"GET / HTTP/1.1\r\nHost: h\r\nAuthorization: Bearer SECRET-1\r\n")
        .unwrap();
    assert!(!format!("{dec:?}").contains("SECRET"), "{dec:?}");
    // Trailers, and a partly buffered trailer section.
    let mut body = BodyDecoder::new(BodyKind::Chunked, &lim()).unwrap();
    body.decode(b"0\r\nX-Sig: SECRET-7\r\n").unwrap();
    assert!(!format!("{body:?}").contains("SECRET"), "{body:?}");
    let mut t = HeaderMap::new();
    t.append("Authorization", "SECRET-8").unwrap();
    assert!(!format!("{:?}", BodyEvent::Trailers(t)).contains("SECRET"));
}

#[test]
fn header_map_equality_is_bytewise_and_ordered() {
    let map = |fields: &[(&str, &str)]| {
        let mut h = HeaderMap::new();
        for (n, v) in fields {
            h.append(n, v).unwrap();
        }
        h
    };
    assert_eq!(
        map(&[("A", "1"), ("B", "2")]),
        map(&[("A", "1"), ("B", "2")])
    );
    assert_ne!(map(&[("A", "1")]), map(&[("a", "1")]));
    assert_ne!(
        map(&[("A", "1"), ("B", "2")]),
        map(&[("B", "2"), ("A", "1")])
    );
    assert_ne!(map(&[("A", "x")]), map(&[("A", "X")]));
    // Lookups ignore case although equality does not.
    assert_eq!(map(&[("A", "1")]).get("a"), map(&[("a", "1")]).get("A"));
}

#[test]
fn get_all_values_outlive_the_name() {
    let mut h = HeaderMap::new();
    h.append("Accept", "a").unwrap();
    h.append("accept", "b").unwrap();
    let values: Vec<&str> = {
        let name = String::from("ACCEPT");
        h.get_all(&name).collect()
    };
    assert_eq!(values, ["a", "b"]);
}

#[test]
fn unsolicited_upgrade_is_rejected() {
    use pawells_core::http::{Event, ResponseDecoder};
    let wire = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\nFRAME";
    let get = || Method::new("GET").unwrap();

    let mut plain = ResponseDecoder::new(lim(), get());
    assert_eq!(plain.decode(wire).unwrap_err(), Error::UnsolicitedUpgrade);
    assert!(!plain.is_upgraded());
    let (events, err) = run_responses("GET", &[wire], lim());
    assert!(events.is_empty());
    assert_eq!(err, Some(Error::UnsolicitedUpgrade));
    // Declared and then withdrawn.
    let mut off = ResponseDecoder::new(lim(), get())
        .with_upgrade_requested(true)
        .with_upgrade_requested(false);
    assert_eq!(off.decode(wire).unwrap_err(), Error::UnsolicitedUpgrade);

    let mut dec = ResponseDecoder::new(lim(), get()).with_upgrade_requested(true);
    let (used, event) = dec.decode(wire).unwrap();
    assert!(matches!(event, Event::Head(ref h) if h.status() == 101));
    assert_eq!(dec.decode(&wire[used..]).unwrap(), (0, Event::End));
    assert!(dec.is_upgraded());
    assert_eq!(dec.decode(&wire[used..]).unwrap(), (0, Event::NeedMore));
    assert_eq!(&wire[used..], b"FRAME");
    assert_eq!(dec.finish(), Ok(()));

    // An interim 100 before a requested 101 is fine.
    let mut dec = ResponseDecoder::new(lim(), get()).with_upgrade_requested(true);
    let wire = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 101 Switching Protocols\r\n\r\n";
    let mut pos = 0;
    while !dec.is_upgraded() {
        let (used, _) = dec.decode(&wire[pos..]).unwrap();
        pos += used;
    }
    assert_eq!(pos, wire.len());

    // A 2xx to CONNECT is solicited by the method and needs no declaration.
    let mut tunnel = ResponseDecoder::new(lim(), Method::new("CONNECT").unwrap());
    let wire = b"HTTP/1.1 200 OK\r\n\r\nRAW";
    let (used, _) = tunnel.decode(wire).unwrap();
    assert_eq!(tunnel.decode(&wire[used..]).unwrap(), (0, Event::End));
    assert!(tunnel.is_upgraded());
}

#[test]
fn request_decoder_hand_over() {
    use pawells_core::http::{Event, RequestDecoder};
    // The upgrade request is reported, then the decoder stops parsing HTTP.
    let wire =
        b"GET /ws HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\n\r\nGET /not-http HTTP/1.1\r\n\r\n";
    let mut dec = RequestDecoder::new(lim());
    let (used, event) = dec.decode(wire).unwrap();
    assert!(matches!(event, Event::Head(_)));
    assert!(!dec.is_upgraded());
    dec.mark_upgraded().unwrap();
    assert!(!dec.is_upgraded());
    assert_eq!(dec.decode(&wire[used..]).unwrap(), (0, Event::End));
    assert!(dec.is_upgraded());
    assert_eq!(dec.decode(&wire[used..]).unwrap(), (0, Event::NeedMore));
    dec.mark_upgraded().unwrap();
    assert_eq!(dec.finish(), Ok(()));

    // A body of the upgrade request (such as a CONNECT with a length) is still reported.
    let wire = b"POST /t HTTP/1.1\r\nHost: h\r\nContent-Length: 2\r\n\r\nokRAW";
    let mut dec = RequestDecoder::new(lim());
    let (mut pos, _) = dec.decode(wire).unwrap();
    dec.mark_upgraded().unwrap();
    let (used, event) = dec.decode(&wire[pos..]).unwrap();
    assert_eq!(event, Event::Data(b"ok"));
    pos += used;
    assert_eq!(dec.decode(&wire[pos..]).unwrap(), (0, Event::End));
    assert_eq!(dec.decode(&wire[pos..]).unwrap(), (0, Event::NeedMore));
    assert_eq!(&wire[pos..], b"RAW");

    // Between messages it takes effect at once.
    let mut dec = RequestDecoder::new(lim());
    dec.mark_upgraded().unwrap();
    assert!(dec.is_upgraded());
    assert_eq!(
        dec.decode(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n").unwrap(),
        (0, Event::NeedMore)
    );

    // With part of a head buffered the bytes were already consumed as HTTP.
    let mut dec = RequestDecoder::new(lim());
    dec.decode(b"GET / HT").unwrap();
    assert_eq!(dec.mark_upgraded(), Err(Error::InvalidState));
    assert!(!dec.is_upgraded());
    let (_, event) = dec.decode(b"TP/1.1\r\nHost: h\r\n\r\n").unwrap();
    assert!(matches!(event, Event::Head(_)));
}

#[test]
fn constructors_validate() {
    assert!(Method::new("").is_err());
    assert!(Method::new("GE T").is_err());
    assert!(Method::new("GET\r\n").is_err());
    let m = Method::new("GET").unwrap();
    assert!(RequestHead::new(m.clone(), "", Version::Http11, HeaderMap::new()).is_err());
    assert!(RequestHead::new(m.clone(), "/a\r\nb", Version::Http11, HeaderMap::new()).is_err());
    assert!(RequestHead::new(m, "/a b", Version::Http11, HeaderMap::new()).is_err());
    assert!(ResponseHead::new(Version::Http11, 200, "O\r\nK", HeaderMap::new()).is_err());
    let mut h = HeaderMap::new();
    for (n, v) in [
        ("", "a"),
        ("a b", "c"),
        ("a:", "c"),
        ("a", "b\r\nc: d"),
        ("a", "b\0"),
    ] {
        assert_eq!(h.append(n, v), Err(Error::MalformedHeader), "{n:?} {v:?}");
    }
    assert!(h.is_empty());
}

#[test]
fn response_decoder_interim_then_final() {
    let wire = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
    let (events, err) = run_responses("POST", &[wire], lim());
    assert_eq!(err, None);
    assert_eq!(events.len(), 5); // HEAD END HEAD DATA END
    assert_eq!(events[4], "END");
}

/// Decodes `wire` until the decoder is upgraded or reports `NeedMore`; returns the offset and
/// the statuses of the heads seen, checking that no interim head upgrades the decoder.
fn decode_to_hand_over(
    dec: &mut pawells_core::http::ResponseDecoder,
    wire: &[u8],
) -> (usize, Vec<u16>) {
    use pawells_core::http::Event;
    let (mut pos, mut statuses) = (0, Vec::new());
    loop {
        let (used, event) = dec.decode(&wire[pos..]).unwrap();
        pos += used;
        match event {
            Event::Head(h) => statuses.push(h.status()),
            Event::End if dec.is_upgraded() => return (pos, statuses),
            Event::End => assert!(statuses.last().is_some_and(|s| *s < 200)),
            Event::NeedMore => return (pos, statuses),
            _ => {}
        }
    }
}

/// After the hand-over the decoder consumes nothing, reports `NeedMore` and finishes cleanly.
fn assert_handed_over(dec: &mut pawells_core::http::ResponseDecoder, rest: &[u8], expected: &[u8]) {
    use pawells_core::http::Event;
    assert!(dec.is_upgraded());
    assert_eq!(rest, expected);
    assert_eq!(dec.decode(rest).unwrap(), (0, Event::NeedMore));
    assert_eq!(dec.decode(rest).unwrap(), (0, Event::NeedMore));
    assert_eq!(dec.finish(), Ok(()));
}

#[test]
fn response_decoder_hands_over_after_a_requested_101() {
    use pawells_core::http::ResponseDecoder;
    let wire = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n\x81\x02hi";
    let mut dec =
        ResponseDecoder::new(lim(), Method::new("GET").unwrap()).with_upgrade_requested(true);
    let (pos, statuses) = decode_to_hand_over(&mut dec, wire);
    assert_eq!(statuses, [101]);
    assert_handed_over(&mut dec, &wire[pos..], b"\x81\x02hi");
}

#[test]
fn response_decoder_hands_over_after_a_2xx_to_connect() {
    use pawells_core::http::ResponseDecoder;
    let wire = b"HTTP/1.1 200 OK\r\n\r\n\x16\x03\x01tunnel bytes";
    let mut dec = ResponseDecoder::new(lim(), Method::new("CONNECT").unwrap());
    let (pos, statuses) = decode_to_hand_over(&mut dec, wire);
    assert_eq!(statuses, [200]);
    assert_handed_over(&mut dec, &wire[pos..], b"\x16\x03\x01tunnel bytes");
}

#[test]
fn response_decoder_without_upgrade_decodes_the_body() {
    use pawells_core::http::{Event, ResponseDecoder};
    let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello";
    let mut dec =
        ResponseDecoder::new(lim(), Method::new("GET").unwrap()).with_upgrade_requested(true);
    let (mut pos, event) = dec.decode(wire).unwrap();
    assert!(matches!(event, Event::Head(ref h) if h.status() == 200));
    assert!(!dec.is_upgraded());
    let (used, event) = dec.decode(&wire[pos..]).unwrap();
    assert_eq!(event, Event::Data(b"hello"));
    pos += used;
    assert_eq!(dec.decode(&wire[pos..]).unwrap(), (0, Event::End));
    assert!(!dec.is_upgraded());
    assert_eq!(pos, wire.len());
    assert_eq!(dec.finish(), Ok(()));
}

#[test]
fn response_decoder_interim_responses_do_not_hand_over() {
    use pawells_core::http::{Event, ResponseDecoder};
    for interim in [
        &b"HTTP/1.1 100 Continue\r\n\r\n"[..],
        b"HTTP/1.1 103 Early Hints\r\nLink: </s.css>; rel=preload\r\n\r\n",
    ] {
        let mut wire = interim.to_vec();
        wire.extend_from_slice(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n\x81\x02hi");
        let mut dec =
            ResponseDecoder::new(lim(), Method::new("GET").unwrap()).with_upgrade_requested(true);
        // The interim head and its end leave the decoder in HTTP mode.
        let (pos, event) = dec.decode(&wire).unwrap();
        assert!(matches!(event, Event::Head(ref h) if h.status() < 200));
        assert_eq!(pos, interim.len());
        assert!(!dec.is_upgraded());
        assert_eq!(dec.decode(&wire[pos..]).unwrap(), (0, Event::End));
        assert!(!dec.is_upgraded());

        let mut dec =
            ResponseDecoder::new(lim(), Method::new("GET").unwrap()).with_upgrade_requested(true);
        let (pos, statuses) = decode_to_hand_over(&mut dec, &wire);
        assert_eq!(statuses.len(), 2);
        assert_eq!(statuses[1], 101);
        assert_handed_over(&mut dec, &wire[pos..], b"\x81\x02hi");
    }
}
