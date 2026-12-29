# pawells-core-native: http_client module

A blocking HTTP/1.1 client over the codec of `pawells_core::http`, in `pawells_core_native::http_client` behind the `http-client` feature. The feature turns on `pawells-core/http` and `thiserror`; `https` URLs also need the `tls` feature of this crate.

One request per call, on the calling thread, over a new connection (`Connection: close`). No async runtime, no connection reuse and no redirect following.

## Usage

```rust,no_run
use std::time::Duration;

use pawells_core_native::http_client::{HttpClient, HttpRequest};

let client = HttpClient::new()
    .connect_timeout(Duration::from_secs(3))
    .read_timeout(Duration::from_secs(5))
    .write_timeout(Duration::from_secs(5))
    .deadline(Duration::from_secs(20));
let request = HttpRequest::new("POST", "http://127.0.0.1:9100/ingest")
    .header("Content-Type", "application/json")
    .body(b"{}".to_vec());
let response = client.send(&request)?;
assert_eq!(response.status(), 200);
# Ok::<(), pawells_core_native::http_client::HttpError>(())
```

## Contract

All items are exported from `pawells_core_native::http_client`.

- `HttpClient` (`Debug + Clone + Default`): `new()` (default `Limits`, 10 s connect, 30 s read, 30 s write); builder methods `limits(Limits)`, `truncate_body(bool)`, `connect_timeout`, `read_timeout`, `write_timeout`, `deadline(Duration)` and, with `tls`, `tls_config(Arc<rustls::ClientConfig>)`; `send(&HttpRequest) -> Result<HttpResponse, HttpError>`. Each timeout and the deadline must be non-zero, else `InvalidConfig`.
- `HttpRequest::new(method, url)` with `header(name, value)` and `body(Vec<u8>)`. The URL is absolute `http` or `https` (scheme in any letter case), without user information. A fragment is dropped and a query without a path gets the path `/`. IPv6 literals use brackets, brackets hold only an IPv6 literal and an unbracketed host has no colon. A port, when present, is 1 to 65535 in decimal digits; the defaults are 80 and 443. The `Host` header is the URL authority as written. `Debug` shows the method only.
- Headers: the client sets `Host`, `Connection: close` and `Content-Length` (always with a body, and for `POST`, `PUT` and `PATCH`). Caller-set `Host`, `Content-Length`, `Transfer-Encoding` and `Connection`, and the hop-by-hop headers `Upgrade`, `Keep-Alive`, `TE`, `Proxy-Connection` and `Expect`, are `InvalidRequest`; names compare case-insensitively.
- `HttpResponse`: `status()`, `headers() -> &pawells_core::http::HeaderMap`, `body()`, `into_body()`, `is_truncated()`. Interim `1xx` responses are skipped; `101` is `UnexpectedUpgrade`. A response to `HEAD` has an empty body whatever its `Content-Length`, and the call returns as soon as the head is read. `Debug` shows the status, the header count, the body length and the truncation flag only.
- Limits: `pawells_core::http::Limits` bound the response head, header count and body, and the response goes through the strict decoder, whose rejections are `MalformedResponse`. A body over `max_body_bytes` is `LimitExceeded`; with `truncate_body(true)` the client instead keeps the first `max_body_bytes` bytes, stops reading and returns the status, the headers and that prefix with `is_truncated()` set.
- Timeouts apply per operation. The connect timeout bounds each connect attempt and each read and write of the TLS handshake; the read and write timeouts bound each socket read and write after it. With `deadline` set, each of those operations is also capped by the time left, counted from the call of `send`; no time left, or an operation cut short by the cap, is `DeadlineExceeded`. Without a deadline, a server that trickles bytes inside the read timeout is bounded only by `Limits`.
- Host name resolution uses the system resolver and is bounded by neither the timeouts nor the deadline (the deadline is checked once it returns). Use an IP literal where that matters.
- `https` (feature `tls`): without `tls_config`, the first `https` request builds `tls::client_config()` (native roots, under the `SSL_CERT_FILE` and `SSL_CERT_DIR` rules of [`tls`](tls.md)) and the client reuses it, as do clones made afterwards. A failure to build it is `TlsConfig`, is not stored and is retried on the next request. The handshake is verified and an unclean TLS close is a `Read` error. Without the feature, an `https` URL is `TlsUnavailable` before any connection is made.
- A caller that names `rustls` types must use the same `rustls` major version as this crate.
- `HttpError`: `#[non_exhaustive]`, `Debug + Clone + Copy + PartialEq + Eq`; variants `InvalidUrl`, `UnsupportedScheme`, `TlsUnavailable`, `InvalidRequest`, `InvalidConfig`, `Resolve`, `Connect`, `ConnectTimeout`, `Tls` and `TlsConfig` (feature `tls`), `Write`, `WriteTimeout`, `Read`, `ReadTimeout`, `DeadlineExceeded`, `LimitExceeded`, `MalformedResponse`, `Truncated`, `UnexpectedUpgrade`. Messages are fixed and never carry URLs, headers or response bytes.

## Counters

`http_stats() -> HttpStats` returns a snapshot of process-wide counters. There is no metrics dependency; a caller polls the snapshot and records it its own way.

- Counters (monotonic `u64`, relaxed atomics, shared by every `HttpClient`): requests that entered `send` (`requests`), requests that returned a response of any status (`requests_ok`), TCP connections established (`connections`), TLS handshakes that finished and that failed (`tls_handshakes`, `tls_handshake_failures`; `0` without `tls`) and failed requests per kind (`errors`, one entry for every `HttpError` variant).
- Kind names are `HttpError::kind()`, the variant name in snake case (for example `connect_timeout`); the two `tls` kinds are listed also without the feature.
- Every `send` counts one request and ends as `requests_ok` or as exactly one error kind.
- Counters hold counts only: no URL, host name, header, body, address or error text. Reading takes no lock and reads no clock.

## Tests

- `tests/http_client.rs`: a loopback-only server (`127.0.0.1:0`) covers the request wire form, body framings, limits and truncation, timeouts and the deadline, refused and unresolvable hosts, malformed responses, value-free errors and, with `tls`, `https` against the committed fixtures, including the default configuration in child processes with `SSL_CERT_FILE` set. The timeout tests run in real time, because the client uses blocking socket timeouts.
- `tests/http_stats.rs`: the counters after one successful and one refused request.
- Unit tests in `src/http_client/mod.rs` cover the URL parser, the deadline and error mapping and the cache of the default TLS configuration.
