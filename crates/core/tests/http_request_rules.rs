//! The `Host` rule, per-response request methods and upgrade flags, the `Method`
//! representation, encoder output digits and head buffering.
#![cfg(feature = "http")]

mod http_support;

use http_support::run_requests;
use pawells_core::http::{
    ChunkedEncoder, Error, Event, HeaderMap, Limits, Method, RequestDecoder, RequestHead,
    ResponseDecoder, ResponseHead, Version,
};

fn lim() -> Limits {
    Limits::default()
}

fn parse(wire: &[u8]) -> Result<(), Error> {
    RequestHead::parse(wire, &lim()).map(|r| assert!(r.is_some(), "complete head"))
}

/// Host cases: (wire, expected result).
fn host_cases() -> Vec<(&'static [u8], Result<(), Error>)> {
    vec![
        (b"GET / HTTP/1.1\r\n\r\n", Err(Error::InvalidHost)),
        (
            b"GET / HTTP/1.1\r\nAccept: x\r\n\r\n",
            Err(Error::InvalidHost),
        ),
        (
            b"GET / HTTP/1.1\r\nHost: a\r\nHost: a\r\n\r\n",
            Err(Error::InvalidHost),
        ),
        (
            b"GET / HTTP/1.1\r\nHost: a\r\nhost: b\r\n\r\n",
            Err(Error::InvalidHost),
        ),
        (
            b"GET / HTTP/1.1\r\nHOST: a\r\nX: 1\r\nhOsT: a\r\n\r\n",
            Err(Error::InvalidHost),
        ),
        (b"GET / HTTP/1.0\r\n\r\n", Ok(())),
        (
            b"GET / HTTP/1.0\r\nHost: a\r\nHost: b\r\n\r\n",
            Err(Error::InvalidHost),
        ),
        (b"GET / HTTP/1.0\r\nHost: a\r\n\r\n", Ok(())),
        (b"GET / HTTP/1.1\r\nHost: a\r\n\r\n", Ok(())),
        (b"GET / HTTP/1.1\r\nhost: a\r\n\r\n", Ok(())),
        // An empty value is still one field (RFC 9112 section 3.2).
        (b"GET / HTTP/1.1\r\nHost:\r\n\r\n", Ok(())),
    ]
}

#[test]
fn host_rule_on_parse() {
    for (wire, expected) in host_cases() {
        assert_eq!(parse(wire), expected, "{:?}", String::from_utf8_lossy(wire));
    }
}

#[test]
fn host_rule_on_the_decoder_for_every_split() {
    for (wire, expected) in host_cases() {
        let whole = run_requests(&[wire], lim());
        assert_eq!(
            whole.1,
            expected.err(),
            "{:?}",
            String::from_utf8_lossy(wire)
        );
        if expected.is_ok() {
            assert_eq!(whole.0.last().map(String::as_str), Some("END"));
        } else {
            assert!(whole.0.is_empty(), "no event before the error");
        }
        for at in 0..=wire.len() {
            let (a, b) = wire.split_at(at);
            assert_eq!(run_requests(&[a, b], lim()), whole);
        }
    }
}

#[test]
fn host_error_is_sticky_and_value_free() {
    let mut dec = RequestDecoder::new(lim());
    let e = dec
        .decode(b"GET / HTTP/1.1\r\nHost: SECRET\r\nHost: SECRET\r\n\r\n")
        .unwrap_err();
    assert_eq!(e, Error::InvalidHost);
    assert!(!e.to_string().contains("SECRET"));
    assert_eq!(
        dec.decode(b"GET / HTTP/1.1\r\nHost: a\r\n\r\n")
            .unwrap_err(),
        e
    );
    assert_eq!(dec.finish(), Err(e));
}

#[test]
fn constructed_heads_are_encoded_without_a_host_check() {
    let head = RequestHead::new(
        Method::new("GET").unwrap(),
        "/",
        Version::Http11,
        HeaderMap::new(),
    )
    .unwrap();
    let mut out = Vec::new();
    head.try_encode(&mut out).unwrap();
    assert_eq!(out, b"GET / HTTP/1.1\r\n\r\n");
}

/// Decodes `wire` with one response decoder, calling `methods[i]` before the `i`-th response
/// (index 0 is the decoder's own method). Returns the events as text and the error.
fn run_methods(wire: &[u8], methods: &[&str]) -> (Vec<String>, Option<Error>, ResponseDecoder) {
    let mut dec = ResponseDecoder::new(lim(), Method::new(methods[0]).unwrap());
    let mut events = Vec::new();
    let mut pos = 0;
    let mut next = 1;
    loop {
        let (used, event) = match dec.decode(&wire[pos..]) {
            Ok(v) => v,
            Err(e) => return (events, Some(e), dec),
        };
        pos += used;
        match event {
            Event::Head(h) => events.push(format!("HEAD {}", h.status())),
            Event::Data(d) => events.push(format!("DATA {}", String::from_utf8_lossy(d))),
            Event::End => {
                events.push("END".to_owned());
                if let Some(m) = methods.get(next) {
                    dec.set_request_method(Method::new(m).unwrap()).unwrap();
                    next += 1;
                }
            }
            Event::NeedMore => break,
            _ => {}
        }
    }
    let err = dec.finish().err();
    (events, err, dec)
}

#[test]
fn pipelined_get_then_head_with_the_setter() {
    let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok\
HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n\
HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc";
    let (events, err, _) = run_methods(wire, &["GET", "HEAD", "GET"]);
    assert_eq!(err, None);
    assert_eq!(
        events,
        [
            "HEAD 200", "DATA ok", "END", "HEAD 200", "END", "HEAD 200", "DATA abc", "END"
        ]
    );
    // Without the setter the HEAD response's declared length swallows the next response.
    let (events, _, _) = run_methods(wire, &["GET"]);
    assert_ne!(events.get(4).map(String::as_str), Some("END"));
}

#[test]
fn get_then_connect_upgrades() {
    let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n\
HTTP/1.1 200 Connection Established\r\n\r\nRAW";
    let (events, err, dec) = run_methods(wire, &["GET", "CONNECT"]);
    assert_eq!(err, None);
    assert_eq!(events, ["HEAD 200", "END", "HEAD 200", "END"]);
    assert!(dec.is_upgraded());
}

#[test]
fn setter_is_only_allowed_between_messages() {
    let get = || Method::new("GET").unwrap();
    // A new decoder and after `End` are between messages.
    let mut dec = ResponseDecoder::new(lim(), get());
    dec.set_request_method(Method::new("HEAD").unwrap())
        .unwrap();

    // A head partly buffered.
    let mut dec = ResponseDecoder::new(lim(), get());
    dec.decode(b"HTTP/1.1 2").unwrap();
    assert_eq!(dec.set_request_method(get()), Err(Error::InvalidState));
    // Unchanged: the head still completes with the GET framing.
    let (_, event) = dec.decode(b"00 OK\r\nContent-Length: 1\r\n\r\nx").unwrap();
    assert!(matches!(event, Event::Head(_)));

    // During the body.
    assert_eq!(
        dec.set_request_method(Method::new("HEAD").unwrap()),
        Err(Error::InvalidState)
    );
    assert_eq!(dec.decode(b"x").unwrap(), (1, Event::Data(b"x")));
    assert_eq!(dec.decode(b"").unwrap(), (0, Event::End));
    dec.set_request_method(Method::new("HEAD").unwrap())
        .unwrap();

    // Upgraded.
    let mut dec = ResponseDecoder::new(lim(), Method::new("CONNECT").unwrap());
    let wire = b"HTTP/1.1 200 OK\r\n\r\n";
    let (used, _) = dec.decode(wire).unwrap();
    dec.decode(&wire[used..]).unwrap();
    assert!(dec.is_upgraded());
    assert_eq!(dec.set_request_method(get()), Err(Error::InvalidState));

    // Failed: the held error.
    let mut dec = ResponseDecoder::new(lim(), get());
    assert_eq!(
        dec.decode(b"HTTP/9.9 200 OK\r\n\r\n").unwrap_err(),
        Error::MalformedHead
    );
    assert_eq!(dec.set_request_method(get()), Err(Error::MalformedHead));
}

/// Decodes `wire` with one `GET` response decoder, calling `set_upgrade_requested(flags[i])`
/// before the `i`-th response (index 0 before the first). Returns the events, the error and
/// the decoder.
fn run_upgrade_flags(wire: &[u8], flags: &[bool]) -> (Vec<String>, Option<Error>, ResponseDecoder) {
    let mut dec = ResponseDecoder::new(lim(), Method::new("GET").unwrap());
    if let Some(&f) = flags.first() {
        dec.set_upgrade_requested(f).unwrap();
    }
    let mut events = Vec::new();
    let mut pos = 0;
    let mut next = 1;
    loop {
        let (used, event) = match dec.decode(&wire[pos..]) {
            Ok(v) => v,
            Err(e) => return (events, Some(e), dec),
        };
        pos += used;
        match event {
            Event::Head(h) => events.push(format!("HEAD {}", h.status())),
            Event::Data(d) => events.push(format!("DATA {}", String::from_utf8_lossy(d))),
            Event::End => {
                events.push("END".to_owned());
                if dec.is_upgraded() {
                    break;
                }
                if let Some(&f) = flags.get(next) {
                    dec.set_upgrade_requested(f).unwrap();
                    next += 1;
                }
            }
            Event::NeedMore => break,
            _ => {}
        }
    }
    (events, None, dec)
}

#[test]
fn pipelined_get_then_upgrade_with_the_setter() {
    // A 101 answering the plain GET is unsolicited, even though a later request asks for one.
    let to_get = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\nRAW";
    let (events, err, dec) = run_upgrade_flags(to_get, &[false, true]);
    assert!(events.is_empty());
    assert_eq!(err, Some(Error::UnsolicitedUpgrade));
    assert!(!dec.is_upgraded());

    // A 200 to the GET, then the 101 to the upgrade request.
    let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok\
HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\nRAW";
    let (events, err, dec) = run_upgrade_flags(wire, &[false, true]);
    assert_eq!(err, None);
    assert_eq!(events, ["HEAD 200", "DATA ok", "END", "HEAD 101", "END"]);
    assert!(dec.is_upgraded());

    // The flag set for the first request only does not carry a 101 for the second once cleared.
    let (events, err, _) = run_upgrade_flags(
        b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n\
HTTP/1.1 101 Switching Protocols\r\n\r\n",
        &[true, false],
    );
    assert_eq!(events, ["HEAD 200", "END"]);
    assert_eq!(err, Some(Error::UnsolicitedUpgrade));
}

#[test]
fn upgrade_setter_is_only_allowed_between_messages() {
    let get = || Method::new("GET").unwrap();
    // A head partly buffered: rejected and unchanged, so the 101 stays unsolicited.
    let mut dec = ResponseDecoder::new(lim(), get());
    dec.decode(b"HTTP/1.1 1").unwrap();
    assert_eq!(dec.set_upgrade_requested(true), Err(Error::InvalidState));
    assert_eq!(
        dec.decode(b"01 Switching Protocols\r\n\r\n").unwrap_err(),
        Error::UnsolicitedUpgrade
    );
    // Failed: the held error.
    assert_eq!(
        dec.set_upgrade_requested(true),
        Err(Error::UnsolicitedUpgrade)
    );

    // During the body.
    let mut dec = ResponseDecoder::new(lim(), get());
    let (_, event) = dec
        .decode(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n")
        .unwrap();
    assert!(matches!(event, Event::Head(_)));
    assert_eq!(dec.set_upgrade_requested(true), Err(Error::InvalidState));

    // Upgraded.
    let mut dec = ResponseDecoder::new(lim(), get()).with_upgrade_requested(true);
    let wire = b"HTTP/1.1 101 Switching Protocols\r\n\r\n";
    let (used, _) = dec.decode(wire).unwrap();
    dec.decode(&wire[used..]).unwrap();
    assert!(dec.is_upgraded());
    assert_eq!(dec.set_upgrade_requested(false), Err(Error::InvalidState));
}

#[test]
fn interim_responses_keep_the_method() {
    // A 100 Continue, then the final response to the same HEAD request: no body.
    let wire = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n";
    let (events, err, _) = run_methods(wire, &["HEAD"]);
    assert_eq!(err, None);
    assert_eq!(events, ["HEAD 100", "END", "HEAD 200", "END"]);
}

#[test]
fn methods_are_held_by_text() {
    for m in [
        "GET", "HEAD", "POST", "PUT", "DELETE", "CONNECT", "OPTIONS", "TRACE", "PATCH", "PURGE",
        "get", "M-SEARCH",
    ] {
        let method = Method::new(m).unwrap();
        assert_eq!(method.as_str(), m);
        assert_eq!(method, Method::new(m).unwrap());
    }
    assert_ne!(Method::new("head").unwrap(), Method::new("HEAD").unwrap());
    // A lowercase `head` is an extension method: its response has a body.
    let (events, err, _) = run_methods(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx", &["head"]);
    assert_eq!(err, None);
    assert_eq!(events, ["HEAD 200", "DATA x", "END"]);
    // Parsed heads keep the method text.
    let wire = b"PURGE /x HTTP/1.1\r\nHost: h\r\n\r\n";
    let (head, _) = RequestHead::parse(wire, &lim()).unwrap().unwrap();
    assert_eq!(head.method().as_str(), "PURGE");
    let mut out = Vec::new();
    head.encode(&mut out);
    assert_eq!(out, wire);
}

#[test]
fn chunk_sizes_are_lowercase_hex_without_leading_zeros() {
    for len in [
        1usize,
        9,
        10,
        15,
        16,
        17,
        255,
        256,
        4095,
        4096,
        65535,
        65536,
        1 << 20,
    ] {
        let data = vec![b'x'; len];
        let mut out = b"PREFIX".to_vec();
        ChunkedEncoder::new().encode_chunk(&data, &mut out).unwrap();
        let mut expected = b"PREFIX".to_vec();
        expected.extend_from_slice(format!("{len:x}\r\n").as_bytes());
        expected.extend_from_slice(&data);
        expected.extend_from_slice(b"\r\n");
        assert_eq!(out, expected, "{len}");
    }
}

#[test]
fn status_codes_are_three_digits() {
    for status in [100u16, 101, 200, 204, 304, 404, 500, 599] {
        let head = ResponseHead::new(Version::Http11, status, "R", HeaderMap::new()).unwrap();
        let mut out = b"X".to_vec();
        head.encode(&mut out);
        assert_eq!(out, format!("XHTTP/1.1 {status} R\r\n\r\n").as_bytes());
    }
}

#[test]
fn a_spanning_head_consumes_only_head_bytes() {
    let mut dec = RequestDecoder::new(lim());
    assert_eq!(
        dec.decode(b"POST / HTTP/1.1\r\nHo").unwrap(),
        (19, Event::NeedMore)
    );
    let rest = b"st: h\r\nContent-Length: 4\r\n\r\nbody";
    let (used, event) = dec.decode(rest).unwrap();
    assert!(matches!(event, Event::Head(_)));
    assert_eq!(&rest[used..], b"body");
    assert_eq!(
        dec.decode(&rest[used..]).unwrap(),
        (4, Event::Data(b"body"))
    );
}

#[test]
fn a_complete_head_in_the_input_is_parsed_in_place() {
    let wire = b"GET /a HTTP/1.1\r\nHost: h\r\n\r\nGET /b HTTP/1.1\r\nHost: h\r\n\r\n";
    let mut dec = RequestDecoder::new(lim());
    let (used, event) = dec.decode(wire).unwrap();
    assert!(matches!(event, Event::Head(_)));
    assert_eq!(used, wire.len() / 2);
    // Nothing is buffered after an in-place head, so the decoder is between messages after
    // `End` and `finish` succeeds.
    assert_eq!(dec.decode(&wire[used..]).unwrap(), (0, Event::End));
    assert!(dec.finish().is_ok());
    assert!(!format!("{dec:?}").contains("Host"));
}

#[test]
fn keep_alive_heads_reuse_the_buffer_across_messages() {
    // Many messages, each head split across two calls, decode the same as the whole stream.
    let one = b"GET /k HTTP/1.1\r\nHost: h\r\nX: 1\r\n\r\n";
    let wire: Vec<u8> = one.iter().copied().cycle().take(one.len() * 50).collect();
    let whole = run_requests(&[&wire], lim());
    assert_eq!(whole.1, None);
    let pieces: Vec<&[u8]> = wire.chunks(7).collect();
    assert_eq!(run_requests(&pieces, lim()), whole);
    let pieces: Vec<&[u8]> = wire.chunks(one.len() + 3).collect();
    assert_eq!(run_requests(&pieces, lim()), whole);
}
