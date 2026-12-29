# pawells-core: http module Specification

Public-API specification and invariants for `pawells_core::http`. See `README.md` for usage examples.

## Purpose

`pawells_core::http` is a sans-io HTTP/1.1 codec. It parses and writes message heads, decodes and encodes bodies as incremental state machines, enforces request-smuggling and size limits, and validates and answers WebSocket upgrade requests. It performs no I/O, owns no sockets, timers or threads, and has no async runtime.

## Contents

- [Feature and dependencies](#feature-and-dependencies)
- [Public API](#public-api)
- [Limits and invariants](#limits-and-invariants)
- [WebSocket upgrade helpers](#websocket-upgrade-helpers)
- [Errors](#errors)
- [Decode counters](#decode-counters)
- [Platforms](#platforms), [Tests](#tests)

## Feature and dependencies

- Feature `http`, not on by default. It turns on the `httparse` (the one head parser, no hand-written fallback) and `thiserror` dependencies and no other module.
- Builds and runs on `wasm32-unknown-unknown`.
- No `unsafe`; `clippy::unwrap_used`, `clippy::expect_used` and `clippy::indexing_slicing` are denied outside tests.
- The module exports only items it defines. It re-exports nothing from `httparse` or any other crate.
- No `tokio`, no sockets, no hashing or base64 crate.

## Public API

All items are exported from the module root, `pawells_core::http`, unless a submodule is named.

- `Method`: a validated token, case-sensitive. `Method::new(&str)`, `as_str()`. The standard methods (`GET`, `HEAD`, `POST`, `PUT`, `DELETE`, `CONNECT`, `OPTIONS`, `TRACE`, `PATCH`) are held without an allocation, any other token as owned text; equality compares the text.
- `Version`: `Http10`, `Http11` (`#[non_exhaustive]`); `as_str()`. Other versions are rejected.
- `RequestHead` / `ResponseHead`: `new(...)` validates; accessors `method`, `target`, `version` / `version`, `status`, `reason`, `headers`; `parse(&[u8], &Limits) -> Result<Option<(Head, usize)>, Error>` (`None` = need more input, `usize` = bytes used; each call scans the buffer from its first byte, so for input that arrives in pieces the decoders are the incremental API); `encode(&self, &mut Vec<u8>)` appends the wire form; `try_encode(&self, &mut Vec<u8>) -> Result<(), Error>` first applies the decoder's framing guards (the checks of `BodyKind::for_request`, without a body limit) and writes nothing on error. `encode` writes the head as held and never adds or checks `Host`, `Content-Length` or `Transfer-Encoding`; senders of caller-supplied fields use `try_encode`.
- Request target: visible ASCII only (`0x21..=0x7E`); a space, a control byte or any non-ASCII byte is `MalformedHead` in `new` and `parse`. `target()` is raw: its form (origin, absolute, authority or asterisk) is not checked and it is not percent-decoded or normalized; the caller validates the form it routes on.
- `HeaderMap`: ordered, case-insensitive lookup: `new`, `append`, `get`, `get_all`, `contains`, `has_list_token`, `iter`, `len`, `is_empty`. Names are tokens; values have no control byte other than HT and are stored trimmed of leading and trailing space and tab. Repeated names stay separate entries. `has_list_token(name, token)` is true when any field named `name` has a comma-separated item equal to `token`, ASCII case-insensitive, items trimmed of space and tab. A parsed head is bounded by `Limits::max_headers`; `append` itself does not count. `get_all<'a, 'n>(&'a self, &'n str)` yields `&'a str` values that outlive the name. Equality (`PartialEq`, `Eq`) is byte-wise and order-sensitive (names compare with their case), unlike the case-insensitive lookups. `Debug` prints the values of `Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie`, `Authentication-Info`, `Proxy-Authentication-Info`, `X-Api-Key` and `X-Auth-Token` (names ASCII case-insensitive) as `<redacted>`; types that contain a `HeaderMap` inherit it, and the decoders' `Debug` shows only the length of a buffered head or trailer section.
- `Limits { max_head_bytes: usize, max_headers: usize, max_body_bytes: u64 }`: `#[non_exhaustive]`, public fields for reading and assignment. Built with `const fn new()` (equal to `Default`: 16 KiB, 64, 1 MiB) and the `const` setters `with_max_head_bytes`, `with_max_headers`, `with_max_body_bytes`; a struct literal or `..Limits::default()` does not compile outside the crate, so a new limit is not a breaking change. Small values are not rejected; their behaviour is under [Limits and invariants](#limits-and-invariants).
- `BodyKind` (`None`, `Length(u64)`, `Chunked`, `UntilClose`; `#[non_exhaustive]`) with `for_request(&RequestHead, &Limits)` and `for_response(&Method, &ResponseHead, &Limits)`.
- `BodyDecoder::new(BodyKind, &Limits) -> Result<Self, Error>`, `decode(&[u8]) -> Result<(usize, BodyEvent), Error>`, `finish()`, `is_done()`. `BodyEvent`: `Data(&[u8])`, `Trailers(HeaderMap)`, `End`, `NeedMore`.
- `RequestDecoder::new(Limits)` and `ResponseDecoder::new(Limits, Method)`: head and body in one state machine, `decode(&[u8]) -> Result<(usize, Event<'_, H>), Error>`, `finish()`, `is_upgraded()`; `RequestDecoder::mark_upgraded() -> Result<(), Error>`; `ResponseDecoder::with_upgrade_requested(self, bool) -> Self` (`#[must_use]`); `ResponseDecoder::set_request_method(&mut self, Method) -> Result<(), Error>` and `ResponseDecoder::set_upgrade_requested(&mut self, bool) -> Result<(), Error>` (both between messages only). `Event<'a, H>`: `Head(H)`, `Data(&[u8])`, `Trailers(HeaderMap)`, `End`, `NeedMore`. Aliases `RequestEvent` and `ResponseEvent`.
- `ChunkedEncoder` (`new`, `encode_chunk(&[u8], &mut Vec<u8>)`, `finish(Option<&HeaderMap>, &mut Vec<u8>)`; each appends to the `out` buffer and returns `Result<(), Error>`) and `LengthEncoder` (`new`, `encode`, `finish`). `ChunkedEncoder::finish` rejects the same trailer fields as the decoder. Misuse (`encode_chunk` or `finish` after `finish`, `LengthEncoder::encode` past the declared length) is `InvalidState` and writes nothing; `LengthEncoder::finish` with bytes missing is `Incomplete`.
- `upgrade` module: `validate_request(&RequestHead) -> Result<UpgradeRequest, Error>`, `UpgradeRequest::{key, subprotocols, origin}`, `accept_response(accept_key: &str, subprotocol: Option<&str>) -> Result<ResponseHead, Error>`.

- `stats() -> Stats` and `Error::kind() -> &'static str`: the observer surface, see [Decode counters](#decode-counters). `Stats`: `heads()`, `errors()`, `error_count(&str)`, `errors_total()` (`#[non_exhaustive]`).

### Decoder protocol

The caller keeps an input buffer and a read offset `pos`. It calls `decode(&buf[pos..])`, adds `used` to `pos` and acts on the event; it compacts the buffer (drops `buf[..pos]`) at most once per read, before appending new bytes, never once per event, because draining from the front of a `Vec` per event costs time quadratic in the buffered size. `NeedMore` means the decoder consumed what it could and needs more input. A message produces `Head`, zero or more `Data`, at most one `Trailers` (chunked bodies with a non-empty trailer section), then `End`. A message without a body yields `Head` and then `End` on the next call (empty input is enough). After `End` a request decoder, and a response decoder, expect the next head, so pipelined and keep-alive messages are decoded in turn; unconsumed bytes after `End` are the next message. A head that is complete within one `decode` input is parsed in place; a head that spans calls is buffered, and only its own bytes are copied, never the body bytes after it. One head buffer serves every message of a decoder.

Request decoders: a server that accepts an `Upgrade` (a WebSocket handshake) or a `CONNECT` tunnel must stop decoding HTTP on that connection, because the following bytes belong to the new protocol. It calls `mark_upgraded()` after the accepted request's `Head`: the decoder still reports that request's body and `End`, then is upgraded (`is_upgraded()`), consumes nothing and returns `NeedMore`, and `finish()` succeeds. Called between messages it takes effect at once; called with part of a following head buffered it is `InvalidState` and changes nothing; on a failed decoder it returns the held error.

Response decoders: the request method decides the framing (`HEAD`, `2xx` to `CONNECT`). A client that sends several requests on one connection calls `set_request_method` between messages with the method of the request the next response answers; without a call every response uses the method given to `new`. The setter is allowed on a new decoder and after an `End`, before any byte of the next head is consumed; with a head partly buffered, during a body or after an upgrade it is `InvalidState` and changes nothing; on a failed decoder it returns the held error. Interim `1xx` responses are reported as `Head` then `End` and belong to the same request as the final response, so the method is not changed after them. After a `2xx` response to `CONNECT`, or a `101` when the caller declared that its request carried `Upgrade`, the decoder is upgraded: it consumes nothing and returns `NeedMore`; the caller owns the stream. The declaration is a flag that covers every following response until it is changed: `with_upgrade_requested(bool)` sets it when the decoder is built, and `set_upgrade_requested(bool)` changes it between messages under the same rule (and the same errors) as `set_request_method`. A `101` to a response decoded with the flag off (the default) is `UnsolicitedUpgrade`. A client that sends several requests on one connection keeps the flag off for its plain requests and sets it only before the response to its upgrade request, so a peer cannot switch an ordinary request into raw mode; a flag left on for earlier requests accepts a `101` to any of them. The caller still checks a requested `101` against its request (for example `Sec-WebSocket-Accept`). A body with neither `Content-Length` nor chunked framing runs until close and is ended by `finish()`.

Decoders buffer only a head (up to `max_head_bytes`) or a trailer section (up to `max_head_bytes`). Body bytes are lent from the input, never copied. After an error a decoder returns the same error from every later call.

## Limits and invariants

- The limits are the codec's denial-of-service bound; a decoder holds at most `max_head_bytes` of buffered input. No value is rejected and there is no upper bound. Small values: a head or trailer section of exactly `max_head_bytes` is accepted; the smallest request head (`GET / HTTP/1.0` and two CRLF) is 18 bytes, so a smaller value rejects every message (an HTTP/1.1 request needs `Host`, so its smallest head, `GET / HTTP/1.1`, `Host:` and three CRLF, is 25 bytes), and `0` fails the first `decode` (and `parse`) call even on empty input with `HeadTooLarge`. `max_headers = 0` accepts only heads and trailer sections without fields, so no HTTP/1.1 request. `max_body_bytes = 0` accepts only empty bodies (`Content-Length: 0`, an empty chunked body) and rejects any body byte with `BodyTooLarge`.
- A head larger than `max_head_bytes` (terminator included, so a head of exactly that size is accepted), more than `max_headers` headers, or a body larger than `max_body_bytes` is rejected before the excess is buffered. A declared `Content-Length` over the limit is rejected at the head, except on a response without a body (a response to `HEAD`, a `1xx`, `204` or `304`, or a `2xx` to `CONNECT`), whose `Content-Length` describes the representation it would have had (RFC 9112 section 6.3) and is not held against the limit; the smuggling guards below still apply to it, and a `Content-Length` too large for `u64` is `BodyTooLarge` on every message. A chunk whose size would take the total over the limit is rejected before its data is yielded. A body that runs until close yields its bytes up to the limit and is rejected at the first byte past it, so the data reported before the error does not depend on the split. A trailer section is bounded by `max_head_bytes` and `max_headers`.
- Line endings: every LF must follow a CR and every CR must precede an LF. Bare LF and bare CR are `MalformedHead`. Blank lines before the start line are rejected.
- Request smuggling guards: a message with both `Content-Length` and `Transfer-Encoding`; a repeated `Content-Length` (even with equal values); a `Content-Length` that is not plain ASCII digits (no sign, no list); a repeated `Transfer-Encoding`; a `Transfer-Encoding` whose value is not exactly `chunked` (case-insensitive), so any other coding or a coding list is rejected; `Transfer-Encoding` on an HTTP/1.0 message; an obsolete line fold (a header line starting with SP or HT), in heads and trailers; whitespace between a header name and the colon; `Content-Length` or `Transfer-Encoding` in a trailer section; a request with more than one `Host` field, or an HTTP/1.1 request without one (RFC 9112 section 3.2; `InvalidHost`, names compared ASCII case-insensitively, the value not checked). The `Host` rule applies to `RequestHead::parse` and `RequestDecoder`; `RequestHead::new`, `encode` and `try_encode` neither add nor check `Host`.
- Trailer deny-list (RFC 9110 section 6.5.1, RFC 7230 section 4.1.2): besides `Content-Length` and `Transfer-Encoding` (`SmugglingConflict`, checked first), a trailer named `Host`, `Authorization`, `Proxy-Authorization`, `Cookie`, `Set-Cookie`, `Content-Type`, `Content-Encoding`, `Content-Range`, `Trailer`, `TE`, `Connection`, `Upgrade`, `Cache-Control`, `Expect`, `Max-Forwards`, `Pragma`, `Range`, `Age`, `Expires`, `Date`, `Location`, `Retry-After`, `Vary`, `Warning`, `WWW-Authenticate` or `Proxy-Authenticate` (case-insensitive) is `ForbiddenTrailer`, in the decoder and in `ChunkedEncoder::finish`. Trailers are reported in their own event and must never be merged into the head's fields. A `Content-Length` too large for `u64` is `BodyTooLarge`.
- Chunked bodies: the chunk size is 1 to 16 hex digits. Chunk extensions (`;`) are rejected (`InvalidChunk`).
- Header values must be valid UTF-8; other bytes are `MalformedHeader`. Status codes outside `100..=599` are `MalformedHead`.
- Decoding is independent of how input is split: any chunking of the same bytes yields the same errors and the same events, except that adjacent `Data` events may be split differently (their concatenation is identical).
- The codec never panics on any byte input and holds no more than the configured limits.
- Header values and error values never echo input bytes (value-free errors).

## WebSocket upgrade helpers

`upgrade::validate_request` validates an upgrade request: method `GET`, version `HTTP/1.1`, `Upgrade` containing `websocket` and `Connection` containing `upgrade` (comma-separated token lists, case-insensitive, repeated fields combined), exactly one `Sec-WebSocket-Version` equal to `13`, and exactly one `Sec-WebSocket-Key` of the shape of 16 base64 bytes (22 base64 characters whose last has four zero bits, then `==`). The key is not decoded. Any failure is `InvalidUpgrade`. An otherwise valid request must have exactly one `Host` field, else `InvalidHost`; its value is not checked.

`UpgradeRequest::subprotocols()` yields the comma-separated `Sec-WebSocket-Protocol` items that are RFC 9110 tokens and skips the rest. `UpgradeRequest::origin()` is the single `Origin` value, or `None` when absent or repeated. The codec does not check `Origin`: a server reachable from browsers must compare it against its own allowlist before accepting, to prevent cross-site WebSocket hijacking.

`upgrade::accept_response` builds the `101 Switching Protocols` response from a caller-supplied accept key: `Upgrade: websocket`, `Connection: Upgrade`, `Sec-WebSocket-Accept` and, when given, `Sec-WebSocket-Protocol` (which must be a token). The accept key is the SHA-1 based value of RFC 6455; the crate contains no SHA-1 and no base64 codec. The caller computes it from `UpgradeRequest::key()` (for example with `ring`) and passes the finished string in. The parameter is a `&str`; only its shape is checked (28 base64 characters, the last being `=`, the 27th carrying two zero bits).

## Errors

`Error` is a `thiserror` enum, `Copy`, `PartialEq`, `#[non_exhaustive]`, with fixed reasons and no input echo: `HeadTooLarge`, `TooManyHeaders`, `BodyTooLarge`, `MalformedHead`, `MalformedHeader`, `SmugglingConflict`, `InvalidChunk`, `InvalidUpgrade`, `Incomplete`, `ForbiddenTrailer`, `UnsolicitedUpgrade`, `InvalidHost`, `InvalidState`. `Incomplete` is returned by `finish()` when input ended inside a message and by `LengthEncoder::finish` when bytes are missing. `ForbiddenTrailer` is a deny-listed trailer field; `UnsolicitedUpgrade` a `101` the response decoder was not told to expect; `InvalidHost` a parsed request with more than one `Host` or an HTTP/1.1 request without one, and a WebSocket upgrade request without exactly one `Host`; `InvalidState` caller misuse of an encoder or decoder (an encoder after `finish`, a `LengthEncoder` past its declared length, `mark_upgraded` with a head partly buffered, `set_request_method` or `set_upgrade_requested` other than between messages), never a wire error. `Debug` shows only the variant name.

## Decode counters

The module exposes process-wide counters; a caller reads them with `stats()` and records the snapshot however it likes. There is no metrics dependency.

- Counters (monotonic `u64`, relaxed atomics, process-wide, shared by every decoder): heads decoded (`Stats::heads`, requests and responses together) and decode failures per closed kind (`Stats::errors`, one entry for each `Error` variant, in variant order).
- Kind names are `Error::kind()`: `head_too_large`, `too_many_headers`, `body_too_large`, `malformed_head`, `malformed_header`, `smuggling_conflict`, `invalid_chunk`, `invalid_upgrade`, `incomplete`, `forbidden_trailer`, `unsolicited_upgrade`, `invalid_host`, `invalid_state`.
- A decoder counts a failure once, when it first fails; the sticky error it returns from later calls is not counted again. `RequestHead::parse`, the encoders and `upgrade` do not count; only a decoder run counts heads and failures.
- Counters hold no input bytes, header values, targets or error text. `stats()` never fails, takes no lock and reads no clock.
- Cost: one relaxed atomic add per decoded head and per first failure; reading allocates one small `Vec`.

## Platforms

Pure Rust over `httparse`; builds for native targets and `wasm32-unknown-unknown`. No platform branches, no clock, no threads.

## Tests

- Malformed and oversize inputs (rejection tables), with a negative test for every limit (head bytes, header count, declared body length, chunk total, until-close body, trailer bytes, trailer count).
- Response framing edge cases: no-body responses (`HEAD`, `1xx`, `204`, `304`, `2xx` to `CONNECT`) with a `Content-Length` over a tight body limit, framing fields on a `2xx` to `CONNECT`, `Transfer-Encoding` on HTTP/1.0 and non-`2xx` responses to `CONNECT`; the response decoder's hand-over after a requested `101` (also after an interim `1xx`) and a `2xx` to `CONNECT`, which consumes none of the following bytes and finishes cleanly.
- Fixed-seed byte mutation of valid messages (`testing::XorShift` and `testing::property::check`, `tests/http_mutation.rs`); no input may panic and results stay split-independent: the whole and split runs give the same transcript and the same error. A longer run over both decoders with random multi-way splits is sized by `PAWELLS_HTTP_LONG_FUZZ=<iterations>` (default 200).
- A std-only timing harness (`tests/http_throughput.rs`) decodes a representative corpus and, with `PAWELLS_HTTP_BENCH=<iterations>`, prints the throughput; no time is asserted.
- Every two-way split and byte-by-byte feeding of requests and responses give the same transcript, for valid messages and for every rejection class (oversize head, too many headers, bad chunk size, framing conflicts, invalid header bytes and folds, bad version, oversize or forbidden trailers, body over its limit, unsolicited upgrade).
- Request-smuggling guard cases, and the `Host` rule through `parse` and the decoder at every split (`tests/http_request_rules.rs`, which also covers `set_request_method`, `set_upgrade_requested` (a `101` to a pipelined plain `GET` before an upgrade request is `UnsolicitedUpgrade`), the `Method` representation, encoder digits and head buffering).
- `Debug` of `RequestHead` (and so of `Event::Head`) prints the target up to the first `?` and `?<redacted>` after it, never the query (`tests/http_codec.rs` `request_head_debug_hides_the_query`).
- Trailer sections at every pair of split points (`tests/http_split.rs`).
- WebSocket upgrade validation and the 101 response with a supplied accept key. The RFC 6455 accept-key computation is the caller's, so its vector is not tested here.
- Golden vectors for encoders and decoder transcripts, written as literals in `tests/http_golden.rs`.
- Decode counters (`tests/http_stats.rs`): heads and first failures are counted once, a replayed sticky error is not, and every kind name is distinct snake case.
- A wasm32 build of the feature (`scripts/check.project.sh`).
