//! Stored golden vectors for encoders and decoder transcripts.

#![cfg(feature = "http")]

mod http_support;

use http_support::{run_requests, run_responses};
use pawells_core::http::{
    ChunkedEncoder, HeaderMap, Limits, Method, RequestHead, ResponseHead, Version, upgrade,
};

#[test]
fn request_encoding() {
    let mut headers = HeaderMap::new();
    headers.append("Host", "example.test").unwrap();
    headers.append("Accept", "text/plain").unwrap();
    headers.append("accept", "application/json").unwrap();
    let head = RequestHead::new(
        Method::new("POST").unwrap(),
        "/v1/items?id=7",
        Version::Http11,
        headers,
    )
    .unwrap();
    let mut out = Vec::new();
    head.encode(&mut out);
    assert_eq!(
        out,
        b"POST /v1/items?id=7 HTTP/1.1\r\n\
Host: example.test\r\n\
Accept: text/plain\r\n\
accept: application/json\r\n\
\r\n"
    );
}

#[test]
fn response_encoding() {
    let mut headers = HeaderMap::new();
    headers.append("Content-Type", "text/plain").unwrap();
    headers.append("Transfer-Encoding", "chunked").unwrap();
    let head = ResponseHead::new(Version::Http11, 200, "OK", headers).unwrap();
    let mut out = Vec::new();
    head.encode(&mut out);
    let mut enc = ChunkedEncoder::new();
    enc.encode_chunk(b"hello ", &mut out).unwrap();
    enc.encode_chunk(b"world, this is a longer chunk", &mut out)
        .unwrap();
    let mut trailers = HeaderMap::new();
    trailers.append("X-Checksum", "abc").unwrap();
    enc.finish(Some(&trailers), &mut out).unwrap();
    assert_eq!(
        out,
        b"HTTP/1.1 200 OK\r\n\
Content-Type: text/plain\r\n\
Transfer-Encoding: chunked\r\n\
\r\n\
6\r\n\
hello \r\n\
1d\r\n\
world, this is a longer chunk\r\n\
0\r\n\
X-Checksum: abc\r\n\
\r\n"
    );
}

#[test]
fn upgrade_response_encoding() {
    let mut out = Vec::new();
    upgrade::accept_response("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", Some("chat"))
        .unwrap()
        .encode(&mut out);
    assert_eq!(
        out,
        b"HTTP/1.1 101 Switching Protocols\r\n\
Upgrade: websocket\r\n\
Connection: Upgrade\r\n\
Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\
Sec-WebSocket-Protocol: chat\r\n\
\r\n"
    );
}

#[test]
fn request_stream_transcript() {
    let wire: &[u8] = b"GET /a HTTP/1.1\r\nHost: h\r\n\r\n\
POST /b HTTP/1.1\r\nHost: h\r\nContent-Length: 5\r\n\r\nhello\
POST /c HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n0\r\nX-T: 1\r\n\r\n";
    let (events, err) = run_requests(&[wire], Limits::default());
    assert_eq!(err, None);
    assert_eq!(
        events.join("\n") + "\n",
        r#"HEAD GET /a HTTP/1.1\r\nHost: h\r\n\r\n
END
HEAD POST /b HTTP/1.1\r\nHost: h\r\nContent-Length: 5\r\n\r\n
DATA hello
END
HEAD POST /c HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n
DATA abcdef
TRAILERS [("X-T", "1")]
END
"#
    );
}

#[test]
fn response_stream_transcript() {
    let wire: &[u8] = b"HTTP/1.1 100 Continue\r\n\r\n\
HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\ndata\
HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n";
    let (events, err) = run_responses("GET", &[wire], Limits::default());
    assert_eq!(err, None);
    assert_eq!(
        events.join("\n") + "\n",
        r#"HEAD HTTP/1.1 100 Continue\r\n\r\n
END
HEAD HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n
DATA data
END
HEAD HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n
DATA hi
END
"#
    );
}
