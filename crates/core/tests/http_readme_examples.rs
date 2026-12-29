//! Mirrors of the README examples, so they compile and pass.
#![cfg(feature = "http")]

use pawells_core::http::{
    ChunkedEncoder, Event, HeaderMap, Limits, RequestDecoder, RequestHead, ResponseHead, Version,
    upgrade,
};

#[test]
fn decode_a_request() -> Result<(), pawells_core::http::Error> {
    let wire = b"POST /items HTTP/1.1\r\nHost: h\r\nContent-Length: 5\r\n\r\nhello";
    let mut decoder = RequestDecoder::new(Limits::default());
    let (mut pos, mut body) = (0, Vec::new());
    loop {
        let (used, event) = decoder.decode(&wire[pos..])?;
        pos += used;
        match event {
            Event::Head(head) => assert_eq!(head.target(), "/items"),
            Event::Data(chunk) => body.extend_from_slice(chunk),
            Event::End => break,
            Event::NeedMore => break, // read more bytes from the socket here
            _ => {}
        }
    }
    assert_eq!(body, b"hello");
    Ok(())
}

#[test]
fn write_a_response() -> Result<(), pawells_core::http::Error> {
    let mut headers = HeaderMap::new();
    headers.append("Transfer-Encoding", "chunked")?;
    let head = ResponseHead::new(Version::Http11, 200, "OK", headers)?;

    let mut out = Vec::new();
    head.encode(&mut out);
    let mut body = ChunkedEncoder::new();
    body.encode_chunk(b"hello", &mut out)?;
    body.finish(None, &mut out)?;
    assert!(out.ends_with(b"5\r\nhello\r\n0\r\n\r\n"));
    Ok(())
}

#[test]
fn websocket_upgrade() -> Result<(), pawells_core::http::Error> {
    let wire = b"GET /ws HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
    let (head, _) = RequestHead::parse(wire, &Limits::default())?.expect("complete head");
    let request = upgrade::validate_request(&head)?;
    let key = request.key(); // hash this with SHA-1 + base64 in the caller
    let _ = key;
    let accept = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="; // the caller's result
    let response = upgrade::accept_response(accept, None)?;
    let mut out = Vec::new();
    response.encode(&mut out);
    assert!(out.starts_with(b"HTTP/1.1 101 Switching Protocols\r\n"));
    Ok(())
}
