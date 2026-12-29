//! WebSocket upgrade validation and the 101 response.
#![cfg(feature = "http")]

use pawells_core::http::{Error, HeaderMap, Limits, Method, RequestHead, Version, upgrade};

const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
// The RFC 6455 section 1.3 accept value for the key above. The accept-key computation (SHA-1,
// then base64) is the caller's responsibility and is not tested here; the value is supplied as
// a caller would supply it.
const ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

fn head(wire: &str) -> RequestHead {
    RequestHead::parse(wire.as_bytes(), &Limits::default())
        .unwrap()
        .unwrap()
        .0
}

/// Builds the head of `wire` with `RequestHead::new`, which does not apply the parser's `Host`
/// rule, so `validate_request` is checked on its own (a constructed head may lack `Host`).
fn constructed(wire: &str) -> RequestHead {
    let mut lines = wire.split("\r\n");
    let start = lines.next().unwrap();
    let mut parts = start.split(' ');
    let method = Method::new(parts.next().unwrap()).unwrap();
    let target = parts.next().unwrap();
    let version = match parts.next().unwrap() {
        "HTTP/1.0" => Version::Http10,
        _ => Version::Http11,
    };
    let mut headers = HeaderMap::new();
    for line in lines.take_while(|l| !l.is_empty()) {
        let (name, value) = line.split_once(':').unwrap();
        headers.append(name, value).unwrap();
    }
    RequestHead::new(method, target, version, headers).unwrap()
}

fn request(extra: &str) -> String {
    format!(
        "GET /chat HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {KEY}\r\nSec-WebSocket-Version: 13\r\n{extra}\r\n"
    )
}

fn validate(wire: &str) -> Result<(), Error> {
    upgrade::validate_request(&constructed(wire)).map(|_| ())
}

#[test]
fn valid_request() {
    let h = head(&request(""));
    let r = upgrade::validate_request(&h).unwrap();
    assert_eq!(r.key(), KEY);
    assert_eq!(r.subprotocols().count(), 0);
    assert_eq!(r.origin(), None);
}

#[test]
fn token_lists_and_case() {
    let wire = format!(
        "GET / HTTP/1.1\r\nhost: h\r\nUPGRADE: h2c, WebSocket\r\nconnection: keep-alive, upgrade\r\nsec-websocket-key: {KEY}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: a, b\r\nSec-WebSocket-Protocol: c\r\n\r\n"
    );
    let h = head(&wire);
    let r = upgrade::validate_request(&h).unwrap();
    assert_eq!(r.subprotocols().collect::<Vec<_>>(), ["a", "b", "c"]);
}

#[test]
fn acceptance_table() {
    // Rows that are accepted, pinning the intended leniency.
    let good = request("");
    let cases = [
        // Token lists are case-insensitive and may span repeated fields.
        good.replace("Connection: Upgrade", "Connection: keep-alive, UPGRADE"),
        good.replace(
            "Connection: Upgrade",
            "Connection: keep-alive\r\nConnection: upgrade",
        ),
        good.replace("Upgrade: websocket", "Upgrade: h2c, WEBSOCKET"),
        good.replace("Upgrade: websocket", "Upgrade: h2c\r\nUpgrade: websocket"),
        // Field values are trimmed of surrounding space.
        good.replace("Version: 13", "Version:   13  "),
        // Every key with the shape of 16 base64 bytes (last character A, Q, g or w).
        good.replace(KEY, "AAAAAAAAAAAAAAAAAAAAAA=="),
        good.replace(KEY, "+/+/+/+/+/+/+/+/+/+/+w=="),
    ];
    for wire in &cases {
        assert_eq!(validate(wire), Ok(()), "{wire:?}");
    }
}

#[test]
fn rejection_table() {
    let good = request("");
    let invalid = Err(Error::InvalidUpgrade);
    let cases: Vec<(String, Result<(), Error>)> = vec![
        // Method: only GET (methods are case-sensitive).
        (good.replace("GET /chat", "POST /chat"), invalid),
        (good.replace("GET /chat", "get /chat"), invalid),
        (good.replace("GET /chat", "HEAD /chat"), invalid),
        // Version: only HTTP/1.1.
        (good.replace("HTTP/1.1", "HTTP/1.0"), invalid),
        // Upgrade token list.
        (good.replace("Upgrade: websocket", "Upgrade: h2c"), invalid),
        (good.replace("Upgrade: websocket\r\n", ""), invalid),
        (
            good.replace("Upgrade: websocket", "Upgrade: websocket/13"),
            invalid,
        ),
        (
            good.replace("Upgrade: websocket", "Upgrade: websockets"),
            invalid,
        ),
        (
            good.replace("Upgrade: websocket", "Upgrade: web socket"),
            invalid,
        ),
        // Connection token list.
        (
            good.replace("Connection: Upgrade", "Connection: close"),
            invalid,
        ),
        (
            good.replace("Connection: Upgrade", "Connection: keep-alive"),
            invalid,
        ),
        (
            good.replace("Connection: Upgrade", "Connection: upgrade-insecure"),
            invalid,
        ),
        (
            good.replace("Connection: Upgrade", "Connection: keep-alive upgrade"),
            invalid,
        ),
        (good.replace("Connection: Upgrade\r\n", ""), invalid),
        // Sec-WebSocket-Version: exactly one, equal to 13.
        (good.replace("Version: 13", "Version: 8"), invalid),
        (good.replace("Version: 13", "Version: 013"), invalid),
        (good.replace("Version: 13", "Version: 13, 13"), invalid),
        (good.replace("Version: 13", "Version: "), invalid),
        (good.replace("Sec-WebSocket-Version: 13\r\n", ""), invalid),
        (request("Sec-WebSocket-Version: 13\r\n"), invalid),
        (request("sec-websocket-version: 8\r\n"), invalid),
        // Sec-WebSocket-Key: exactly one, the shape of 16 base64 bytes.
        (good.replace(KEY, "dGhlIHNhbXBsZSBub25jZQ="), invalid),
        (good.replace(KEY, "dGhlIHNhbXBsZSBub25jZR=="), invalid), // low bits not zero
        (good.replace(KEY, "dGhlIHNhbXBsZSBub25j!Q=="), invalid),
        (good.replace(KEY, "dGhlIHNhbXBsZSBub25j-Q=="), invalid), // URL-safe alphabet
        (good.replace(KEY, "dGhlIHNhbXBsZSBub25jZQAA"), invalid), // no padding
        (good.replace(KEY, "dGhlIHNhbXBsZSBub25jZQ=x"), invalid),
        (good.replace(KEY, "AAAAAAAAAAAAAAAAAAAAAAAAAAA="), invalid), // 20 bytes
        (
            good.replace(KEY, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=="),
            invalid,
        ), // 32 bytes
        (good.replace(KEY, "AAAA"), invalid),
        (good.replace(KEY, ""), invalid),
        (good.replace("Sec-WebSocket-Key", "X-Key"), invalid),
        (request(&format!("Sec-WebSocket-Key: {KEY}\r\n")), invalid),
        (request(&format!("sec-websocket-key: {KEY}\r\n")), invalid),
        // Host: exactly one; checked after the upgrade fields.
        (good.replace("Host: h\r\n", ""), Err(Error::InvalidHost)),
        (request("Host: h\r\n"), Err(Error::InvalidHost)),
        (request("host: other\r\n"), Err(Error::InvalidHost)),
        (
            good.replace("Host: h\r\n", "").replace("GET", "POST"),
            invalid,
        ),
    ];
    for (wire, expected) in &cases {
        assert_eq!(&validate(wire), expected, "{wire:?}");
    }
    // The parser already rejects a missing or repeated `Host` on HTTP/1.1.
    for wire in [good.replace("Host: h\r\n", ""), request("host: other\r\n")] {
        assert_eq!(
            RequestHead::parse(wire.as_bytes(), &Limits::default()).map(|_| ()),
            Err(Error::InvalidHost)
        );
    }
}

#[test]
fn subprotocols_skip_non_tokens() {
    let wire = request(
        "Sec-WebSocket-Protocol: chat, , super chat, \"q\", v2.json\r\nSec-WebSocket-Protocol: a/b, x\r\n",
    );
    let h = head(&wire);
    let r = upgrade::validate_request(&h).unwrap();
    assert_eq!(
        r.subprotocols().collect::<Vec<_>>(),
        ["chat", "v2.json", "x"]
    );
    for p in r.subprotocols() {
        assert!(upgrade::accept_response(ACCEPT, Some(p)).is_ok(), "{p}");
    }
}

#[test]
fn origin_is_exposed_for_the_caller_to_check() {
    let h = head(&request("Origin: https://app.example\r\n"));
    let r = upgrade::validate_request(&h).unwrap();
    assert_eq!(r.origin(), Some("https://app.example"));
    // A repeated Origin is ambiguous and reported as absent.
    let h = head(&request(
        "Origin: https://a.example\r\norigin: https://b.example\r\n",
    ));
    let r = upgrade::validate_request(&h).unwrap();
    assert_eq!(r.origin(), None);
}

#[test]
fn accept_response_wire_and_validation() {
    let mut out = Vec::new();
    upgrade::accept_response(ACCEPT, Some("chat"))
        .unwrap()
        .encode(&mut out);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nSec-WebSocket-Protocol: chat\r\n\r\n"
    );
    for bad in [
        "",
        "short",
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo",
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOp=", // low bits not zero
        "s3pPLMBiTxaQ9kYGzzhZRbK+xO!=",
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\nX: y",
    ] {
        assert_eq!(
            upgrade::accept_response(bad, None).unwrap_err(),
            Error::InvalidUpgrade,
            "{bad:?}"
        );
    }
    assert!(upgrade::accept_response(ACCEPT, Some("a b")).is_err());
    assert!(upgrade::accept_response(ACCEPT, Some("")).is_err());
    assert!(upgrade::accept_response(ACCEPT, Some("a\r\nb")).is_err());
}

#[test]
fn has_list_token_matches_items_across_fields() {
    let mut h = pawells_core::http::HeaderMap::new();
    h.append("Connection", "keep-alive").unwrap();
    h.append("connection", " \tUPGRADE\t,x").unwrap();
    assert!(h.has_list_token("CONNECTION", "upgrade"));
    assert!(h.has_list_token("connection", "keep-alive"));
    assert!(h.has_list_token("connection", "X"));
    assert!(!h.has_list_token("connection", "upgrad"));
    assert!(!h.has_list_token("connection", "up"));
    assert!(!h.has_list_token("upgrade", "upgrade"));
}
