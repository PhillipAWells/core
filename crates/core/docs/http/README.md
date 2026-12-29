# pawells-core: http module

Sans-io HTTP/1.1 codec and WebSocket upgrade helpers, in `pawells_core::http` behind the `http` feature. It parses and writes message heads, decodes and encodes bodies as incremental state machines, and enforces request-smuggling and size limits. It does no I/O: the caller owns the sockets and feeds bytes in. It builds for `wasm32-unknown-unknown`.

The contract is in [`SPEC.md`](./SPEC.md). Nothing from `httparse` or any other dependency is re-exported.

## Decode a request

```rust
use pawells_core::http::{Event, Limits, RequestDecoder};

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
# Ok::<(), pawells_core::http::Error>(())
```

In a real server, keep a read offset into the buffer: call `decode(&buf[pos..])`, add `used` to `pos` and repeat until `NeedMore`; then drop `buf[..pos]` once, reset `pos` and append the newly read bytes. Draining the front of the buffer after every event costs time quadratic in its size. Any split of the input gives the same result. Each HTTP/1.1 request needs exactly one `Host` field and an HTTP/1.0 request at most one; other requests are `InvalidHost`. `RequestHead::parse` rescans its buffer from the start on each call, so use it on a buffer that holds the whole head and the decoders for input that arrives in pieces.

## Write a response

```rust
use pawells_core::http::{ChunkedEncoder, HeaderMap, ResponseHead, Version};

let mut headers = HeaderMap::new();
headers.append("Transfer-Encoding", "chunked")?;
let head = ResponseHead::new(Version::Http11, 200, "OK", headers)?;

let mut out = Vec::new();
head.encode(&mut out);
let mut body = ChunkedEncoder::new();
body.encode_chunk(b"hello", &mut out)?;
body.finish(None, &mut out)?;
assert!(out.ends_with(b"5\r\nhello\r\n0\r\n\r\n"));
# Ok::<(), pawells_core::http::Error>(())
```

## Limits

`Limits` (`max_head_bytes`, `max_headers`, `max_body_bytes`; defaults 16 KiB, 64, 1 MiB) is passed to every parser and decoder and is the codec's denial-of-service bound. Build it with `Limits::new()` and the `const` setters, for example `Limits::new().with_max_body_bytes(4096)`; the struct is `#[non_exhaustive]`. An excess is rejected before it is buffered. Rejected outright: bare LF or CR, obsolete line folds, both `Content-Length` and `Transfer-Encoding`, a repeated or non-numeric `Content-Length`, any `Transfer-Encoding` other than `chunked`, chunk extensions, request targets outside visible ASCII, a missing (HTTP/1.1) or repeated `Host`, and trailer fields such as `Host`, `Authorization` or `Connection` (the deny-list is in `SPEC.md`). Errors are fixed reasons and never carry input bytes, and `Debug` of a header map redacts credential fields such as `Authorization` and `Cookie`.

`encode` writes a head as held; `try_encode` first applies the decoder's framing guards, so a head built from caller-supplied fields cannot go out with smuggling-prone framing.

## Decode counters

`pawells_core::http::stats()` returns a snapshot of process-wide counters: heads decoded and decode failures per closed kind (`Error::kind()`, such as `malformed_head`). A caller polls the snapshot and feeds it to whatever it records numbers with. The counters carry no input bytes or header values.

## WebSocket upgrade

The crate validates the upgrade request (including exactly one `Host`) and builds the `101` response from an accept key that the caller computes (`base64(SHA-1(key + GUID))`, RFC 6455); it contains no SHA-1 or base64 code. The codec does not check `Origin`: a server reachable from browsers compares `request.origin()` with its own allowlist before accepting. After accepting, the server calls `RequestDecoder::mark_upgraded()` so no byte of the new protocol is parsed as HTTP. A client that sends `Upgrade` declares it for the response to that request: `ResponseDecoder::with_upgrade_requested(true)` when the upgrade request is the first on the connection, or `set_upgrade_requested(true)` after the `End` of the response before it when plain requests come first. The flag covers every response until it is changed, so a client keeps it off for plain requests; a `101` to a response decoded with the flag off is rejected as `UnsolicitedUpgrade`.

A client that sends several requests on one connection decodes the responses with one `ResponseDecoder` and calls `set_request_method` after each `End` with the method of the next request, so a response to `HEAD` (no body) or a `2xx` to `CONNECT` (a tunnel) is framed correctly.

```rust
use pawells_core::http::{Limits, RequestHead, upgrade};

let wire = b"GET /ws HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
let (head, _) = RequestHead::parse(wire, &Limits::default())?.expect("complete head");
let request = upgrade::validate_request(&head)?;
let key = request.key(); // hash this with SHA-1 + base64 in the caller
# let _ = key;
let accept = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="; // the caller's result
let response = upgrade::accept_response(accept, None)?;
let mut out = Vec::new();
response.encode(&mut out);
assert!(out.starts_with(b"HTTP/1.1 101 Switching Protocols\r\n"));
# Ok::<(), pawells_core::http::Error>(())
```

## Commands

```bash
cargo test -p pawells-core --no-default-features --features http,testing
PAWELLS_HTTP_LONG_FUZZ=100000 cargo test -p pawells-core --release --features http,testing --test http_mutation   # long property run
PAWELLS_HTTP_BENCH=20000 cargo test -p pawells-core --release --features http --test http_throughput -- --nocapture   # decoder throughput
```
