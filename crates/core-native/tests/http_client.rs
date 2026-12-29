#![cfg(feature = "http-client")]

//! Loopback-only tests: every server binds `127.0.0.1:0` and every client connects to it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use pawells_core::http::Limits;
use pawells_core_native::http_client::{HttpClient, HttpError, HttpRequest};

/// Runs `handler` on the first accepted connection; returns the port and the thread handle.
fn serve<T, F>(handler: F) -> (u16, JoinHandle<T>)
where
    T: Send + 'static,
    F: FnOnce(TcpStream) -> T + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        handler(stream)
    });
    (port, handle)
}

/// Reads one request (head plus `Content-Length` body) and returns the raw bytes.
fn read_request(stream: &mut TcpStream) -> Vec<u8> {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut data = Vec::new();
    let mut buf = [0u8; 1024];
    loop {
        let n = stream.read(&mut buf).unwrap();
        if n == 0 {
            return data;
        }
        data.extend_from_slice(&buf[..n]);
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
            let want = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if data.len() >= end + 4 + want {
                return data;
            }
        }
    }
}

fn url(port: u16, path: &str) -> String {
    format!("http://127.0.0.1:{port}{path}")
}

fn client() -> HttpClient {
    HttpClient::new()
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(5))
        .write_timeout(Duration::from_secs(5))
}

#[test]
fn get_returns_status_headers_and_body() {
    let (port, server) = serve(|mut s| {
        let request = read_request(&mut s);
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nX-A: b\r\n\r\nhello")
            .unwrap();
        request
    });
    let response = client()
        .send(&HttpRequest::new("GET", &url(port, "/p?q=1")).header("Accept", "text/plain"))
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.body(), b"hello");
    assert_eq!(response.headers().get("x-a"), Some("b"));
    let request = String::from_utf8(server.join().unwrap()).unwrap();
    assert!(request.starts_with("GET /p?q=1 HTTP/1.1\r\n"));
    assert!(request.contains(&format!("Host: 127.0.0.1:{port}\r\n")));
    assert!(request.contains("Connection: close\r\n"));
    assert!(request.contains("Accept: text/plain\r\n"));
}

#[test]
fn post_sends_body_with_content_length() {
    let (port, server) = serve(|mut s| {
        let request = read_request(&mut s);
        s.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
        request
    });
    let response = client()
        .send(&HttpRequest::new("POST", &url(port, "")).body(b"abc".to_vec()))
        .unwrap();
    assert_eq!(response.status(), 204);
    assert!(response.body().is_empty());
    let request = String::from_utf8(server.join().unwrap()).unwrap();
    assert!(request.starts_with("POST / HTTP/1.1\r\n"));
    assert!(request.contains("Content-Length: 3\r\n"));
    assert!(request.ends_with("\r\n\r\nabc"));
}

#[test]
fn post_body_arrives_byte_for_byte() {
    // Every byte value, longer than one read of the server: head and body are written
    // separately and must arrive back to back, unchanged.
    let body: Vec<u8> = (0..=255u8).cycle().take(70_000).collect();
    let expected = body.clone();
    let (port, server) = serve(|mut s| {
        let request = read_request(&mut s);
        s.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
        request
    });
    let response = client()
        .send(&HttpRequest::new("PUT", &url(port, "/blob")).body(body))
        .unwrap();
    assert_eq!(response.status(), 204);
    let request = server.join().unwrap();
    let end = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    let head = String::from_utf8(request[..end].to_vec()).unwrap();
    assert!(head.starts_with("PUT /blob HTTP/1.1\r\n"));
    assert!(head.contains("Content-Length: 70000\r\n"));
    assert_eq!(&request[end..], expected.as_slice());
}

/// Serves a response whose `Content-Length` body arrives one byte every `gap` until `len` bytes
/// are sent or the client goes away; the returned sender stops the server early.
fn serve_trickle(len: usize, gap: Duration) -> (u16, mpsc::Sender<()>, JoinHandle<()>) {
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let (port, server) = serve(move |mut s| {
        read_request(&mut s);
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n");
        if s.write_all(head.as_bytes()).is_err() {
            return;
        }
        for _ in 0..len {
            // The wait doubles as the gap between bytes and as the stop signal.
            if stop_rx.recv_timeout(gap).is_ok() || s.write_all(b"x").is_err() {
                return;
            }
        }
    });
    (port, stop_tx, server)
}

// Accepted exception to the "no real sleeps" test rule: the client uses blocking socket
// timeouts and a wall-clock deadline with no injectable clock, so these tests run in real time
// with short gaps (well under a second each).
#[test]
fn trickling_server_hits_the_deadline() {
    // One byte every 40 ms keeps every read inside the 5 s read timeout; only the 300 ms
    // deadline can end the call.
    let (port, stop, server) = serve_trickle(1000, Duration::from_millis(40));
    let started = Instant::now();
    let result = client()
        .deadline(Duration::from_millis(300))
        .send(&HttpRequest::new("GET", &url(port, "/")));
    let elapsed = started.elapsed();
    let _ = stop.send(());
    assert_eq!(result.unwrap_err(), HttpError::DeadlineExceeded);
    assert!(elapsed >= Duration::from_millis(290), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
    server.join().unwrap();
}

#[test]
fn trickling_server_completes_without_a_deadline_or_within_it() {
    for deadline in [None, Some(Duration::from_secs(10))] {
        let (port, _stop, server) = serve_trickle(5, Duration::from_millis(20));
        let mut client = client();
        if let Some(deadline) = deadline {
            client = client.deadline(deadline);
        }
        let response = client
            .send(&HttpRequest::new("GET", &url(port, "/")))
            .unwrap();
        assert_eq!(response.body(), b"xxxxx");
        server.join().unwrap();
    }
}

#[test]
fn silent_server_hits_the_deadline_before_the_read_timeout() {
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let (port, server) = serve(move |mut s| {
        read_request(&mut s);
        let _ = done_rx.recv_timeout(Duration::from_secs(10));
    });
    let started = Instant::now();
    let result = client()
        .deadline(Duration::from_millis(200))
        .send(&HttpRequest::new("GET", &url(port, "/")));
    let elapsed = started.elapsed();
    done_tx.send(()).unwrap();
    assert_eq!(result.unwrap_err(), HttpError::DeadlineExceeded);
    assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
    server.join().unwrap();
}

#[test]
fn chunked_and_until_close_bodies_are_decoded() {
    let (port, server) = serve(|mut s| {
        read_request(&mut s);
        s.write_all(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
        )
        .unwrap();
    });
    let response = client()
        .send(&HttpRequest::new("GET", &url(port, "/")))
        .unwrap();
    assert_eq!(response.body(), b"abcde");
    server.join().unwrap();

    let (port, server) = serve(|mut s| {
        read_request(&mut s);
        s.write_all(b"HTTP/1.1 200 OK\r\n\r\nrest").unwrap();
    });
    let response = client()
        .send(&HttpRequest::new("GET", &url(port, "/")))
        .unwrap();
    assert_eq!(response.body(), b"rest");
    server.join().unwrap();
}

#[test]
fn interim_response_is_skipped() {
    let (port, server) = serve(|mut s| {
        read_request(&mut s);
        s.write_all(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .unwrap();
    });
    let response = client()
        .send(&HttpRequest::new("GET", &url(port, "/")))
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.body(), b"ok");
    server.join().unwrap();
}

#[test]
fn redirects_are_not_followed() {
    let (port, server) = serve(|mut s| {
        read_request(&mut s);
        s.write_all(
            b"HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/x\r\nContent-Length: 0\r\n\r\n",
        )
        .unwrap();
    });
    let response = client()
        .send(&HttpRequest::new("GET", &url(port, "/")))
        .unwrap();
    assert_eq!(response.status(), 302);
    assert_eq!(
        response.headers().get("location"),
        Some("http://127.0.0.1:1/x")
    );
    server.join().unwrap();
}

// Accepted exception to the "no real sleeps" test rule: the client uses blocking socket
// timeouts and has no injectable clock, so this test waits for a real 200 ms read timeout.
#[test]
fn read_timeout_when_server_stays_silent() {
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let (port, server) = serve(move |mut s| {
        read_request(&mut s);
        let _ = done_rx.recv_timeout(Duration::from_secs(10));
    });
    let result = client()
        .read_timeout(Duration::from_millis(200))
        .send(&HttpRequest::new("GET", &url(port, "/")));
    assert_eq!(result.unwrap_err(), HttpError::ReadTimeout);
    done_tx.send(()).unwrap();
    server.join().unwrap();
}

#[test]
fn head_response_has_no_body_and_does_not_block() {
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let (port, server) = serve(move |mut s| {
        let request = read_request(&mut s);
        // Content-Length describes the body a GET would get; a HEAD response carries none. The
        // connection stays open, so a client waiting for those bytes would hit its read timeout.
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n")
            .unwrap();
        let _ = done_rx.recv_timeout(Duration::from_secs(10));
        request
    });
    let response = client().send(&HttpRequest::new("HEAD", &url(port, "/")));
    done_tx.send(()).unwrap();
    let response = response.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers().get("content-length"), Some("5"));
    assert!(response.body().is_empty());
    let request = String::from_utf8(server.join().unwrap()).unwrap();
    assert!(request.starts_with("HEAD / HTTP/1.1\r\n"));
    assert!(!request.contains("Content-Length"));
}

#[test]
fn reserved_invalid_host_fails_to_resolve() {
    // `.invalid` is reserved (RFC 6761) and never resolves.
    let result = client().send(&HttpRequest::new("GET", "http://nonexistent.invalid/"));
    assert_eq!(result.unwrap_err(), HttpError::Resolve);
}

#[test]
fn connection_refused_is_connect_error() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let result = client().send(&HttpRequest::new("GET", &url(port, "/")));
    assert_eq!(result.unwrap_err(), HttpError::Connect);
}

fn limited(limits: Limits, response: &'static [u8]) -> Result<usize, HttpError> {
    let (port, server) = serve(move |mut s| {
        read_request(&mut s);
        let _ = s.write_all(response);
    });
    let result = client()
        .limits(limits)
        .send(&HttpRequest::new("GET", &url(port, "/")))
        .map(|r| r.body().len());
    server.join().unwrap();
    result
}

#[test]
fn limits_apply_to_head_and_body() {
    let small_body = Limits::new().with_max_body_bytes(4);
    assert_eq!(
        limited(
            small_body,
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"
        ),
        Err(HttpError::LimitExceeded)
    );
    assert_eq!(
        limited(
            small_body,
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n"
        ),
        Err(HttpError::LimitExceeded)
    );
    assert_eq!(
        limited(small_body, b"HTTP/1.1 200 OK\r\n\r\nhello"),
        Err(HttpError::LimitExceeded)
    );
    let small_head = Limits::new().with_max_head_bytes(32);
    assert_eq!(
        limited(
            small_head,
            b"HTTP/1.1 200 OK\r\nX-Long: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n\r\n"
        ),
        Err(HttpError::LimitExceeded)
    );
    let few_headers = Limits::new().with_max_headers(1);
    assert_eq!(
        limited(few_headers, b"HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\n\r\n"),
        Err(HttpError::LimitExceeded)
    );
    assert_eq!(
        limited(
            Limits::default(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"
        ),
        Ok(2)
    );
}

/// Sends a `GET` with a 4-byte body limit and `truncate_body(true)`; returns status, body and flag.
fn truncating(response: &'static [u8]) -> Result<(u16, Vec<u8>, bool), HttpError> {
    let (port, server) = serve(move |mut s| {
        read_request(&mut s);
        let _ = s.write_all(response);
    });
    let result = client()
        .limits(Limits::new().with_max_body_bytes(4))
        .truncate_body(true)
        .send(&HttpRequest::new("GET", &url(port, "/")))
        .map(|r| (r.status(), r.body().to_vec(), r.is_truncated()));
    server.join().unwrap();
    result
}

#[test]
fn truncate_body_keeps_status_and_prefix_of_an_oversized_body() {
    // Declared length over the limit.
    assert_eq!(
        truncating(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello"),
        Ok((200, b"hell".to_vec(), true))
    );
    // Chunked body crossing the limit inside the second chunk.
    assert_eq!(
        truncating(
            b"HTTP/1.1 202 Accepted\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n"
        ),
        Ok((202, b"abcd".to_vec(), true))
    );
    // Body until close.
    assert_eq!(
        truncating(b"HTTP/1.1 200 OK\r\n\r\nhello"),
        Ok((200, b"hell".to_vec(), true))
    );
    // A non-2xx status is returned the same way, for the caller to classify.
    assert_eq!(
        truncating(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 6\r\n\r\nbusy!!"),
        Ok((503, b"busy".to_vec(), true))
    );
}

#[test]
fn truncate_body_leaves_bodies_within_the_limit_untouched() {
    assert_eq!(
        truncating(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nfour"),
        Ok((200, b"four".to_vec(), false))
    );
    assert_eq!(
        truncating(b"HTTP/1.1 200 OK\r\n\r\nfour"),
        Ok((200, b"four".to_vec(), false))
    );
    assert_eq!(
        truncating(b"HTTP/1.1 204 No Content\r\n\r\n"),
        Ok((204, Vec::new(), false))
    );
}

#[test]
fn truncate_body_keeps_the_head_limits() {
    let (port, server) = serve(|mut s| {
        read_request(&mut s);
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nA: 1\r\nB: 2\r\n\r\n");
    });
    let result = client()
        .limits(Limits::new().with_max_headers(1))
        .truncate_body(true)
        .send(&HttpRequest::new("GET", &url(port, "/")));
    server.join().unwrap();
    assert_eq!(result.unwrap_err(), HttpError::LimitExceeded);
}

#[test]
fn truncated_and_malformed_responses_are_rejected() {
    assert_eq!(
        limited(
            Limits::default(),
            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nabc"
        ),
        Err(HttpError::Truncated)
    );
    assert_eq!(limited(Limits::default(), b""), Err(HttpError::Truncated));
    assert_eq!(
        limited(Limits::default(), b"HTTP/1.1 200 OK\nContent-Length: 0\n\n"),
        Err(HttpError::MalformedResponse)
    );
    assert_eq!(
        limited(
            Limits::default(),
            b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n"
        ),
        Err(HttpError::UnexpectedUpgrade)
    );
}

#[test]
fn invalid_input_is_rejected_before_connecting() {
    let send = |req: HttpRequest| client().send(&req).unwrap_err();
    assert_eq!(
        send(HttpRequest::new("GET", "not a url")),
        HttpError::InvalidUrl
    );
    assert_eq!(
        send(HttpRequest::new("GET", "ftp://127.0.0.1/")),
        HttpError::UnsupportedScheme
    );
    assert_eq!(
        send(HttpRequest::new("GET", "http://user:pw@127.0.0.1/")),
        HttpError::InvalidUrl
    );
    assert_eq!(
        send(HttpRequest::new("GET", "http://127.0.0.1:0/")),
        HttpError::InvalidUrl
    );
    assert_eq!(
        send(HttpRequest::new("GET", "http://:80/")),
        HttpError::InvalidUrl
    );
    assert_eq!(
        send(HttpRequest::new("G ET", "http://127.0.0.1:1/")),
        HttpError::InvalidRequest
    );
    for name in [
        "Host",
        "content-length",
        "Transfer-Encoding",
        "Connection",
        "Upgrade",
        "keep-alive",
        "TE",
        "Proxy-Connection",
        "EXPECT",
    ] {
        assert_eq!(
            send(HttpRequest::new("GET", "http://127.0.0.1:1/").header(name, "x")),
            HttpError::InvalidRequest
        );
    }
    assert_eq!(
        send(HttpRequest::new("GET", "http://127.0.0.1:1/").header("X", "a\r\nB: c")),
        HttpError::InvalidRequest
    );
    let zero = HttpClient::new().read_timeout(Duration::ZERO);
    assert_eq!(
        zero.send(&HttpRequest::new("GET", "http://127.0.0.1:1/"))
            .unwrap_err(),
        HttpError::InvalidConfig
    );
    let zero = HttpClient::new().deadline(Duration::ZERO);
    assert_eq!(
        zero.send(&HttpRequest::new("GET", "http://127.0.0.1:1/"))
            .unwrap_err(),
        HttpError::InvalidConfig
    );
}

#[test]
fn errors_and_debug_never_echo_input() {
    let secret = "s3cret-token";
    let request = HttpRequest::new("GET", &format!("http://127.0.0.1:1/{secret}"))
        .header("Authorization", secret)
        .body(secret.as_bytes().to_vec());
    assert!(!format!("{request:?}").contains(secret));
    let error = client().send(&request).unwrap_err();
    assert!(!format!("{error} {error:?}").contains(secret));
    let error = client()
        .send(&HttpRequest::new("GET", &format!("ftp://{secret}/")))
        .unwrap_err();
    assert!(!format!("{error} {error:?}").contains(secret));
}

#[test]
fn response_debug_shows_status_and_counts_only() {
    let (port, server) = serve(|mut s| {
        read_request(&mut s);
        s.write_all(
            b"HTTP/1.1 418 I'm a teapot\r\nSet-Cookie: session=cookie-s3cret\r\n\
              X-Token: header-s3cret\r\nContent-Length: 11\r\n\r\nbody-s3cret",
        )
        .unwrap();
    });
    let response = client()
        .send(&HttpRequest::new("GET", &url(port, "/")))
        .unwrap();
    server.join().unwrap();
    assert_eq!(response.body(), b"body-s3cret");
    let debug = format!("{response:?}");
    for hidden in ["s3cret", "Set-Cookie", "X-Token", "session"] {
        assert!(!debug.contains(hidden), "{hidden} in {debug}");
    }
    assert_eq!(
        debug,
        "HttpResponse { status: 418, headers: 3, body_len: 11, truncated: false }"
    );
}

#[cfg(not(feature = "tls"))]
#[test]
fn https_is_rejected_without_tls() {
    // Rejected before any connection attempt; port 1 is never contacted.
    let error = client()
        .send(&HttpRequest::new("GET", "https://127.0.0.1:1/"))
        .unwrap_err();
    assert_eq!(error, HttpError::TlsUnavailable);
}

#[cfg(feature = "tls")]
mod https {
    use std::net::Shutdown;
    use std::sync::Arc;

    use pawells_core_native::tls::{client_config_with_pem, server_config};
    use rustls::{ServerConnection, StreamOwned};

    use super::*;

    const CA: &[u8] = include_bytes!("fixtures/ca.pem");
    const OTHER_CA: &[u8] = include_bytes!("fixtures/other-ca.pem");
    const SERVER_CERT: &[u8] = include_bytes!("fixtures/server.pem");
    const SERVER_KEY: &[u8] = include_bytes!("fixtures/server.key");

    fn serve_tls() -> (u16, JoinHandle<()>) {
        serve(|tcp| {
            let config = Arc::new(server_config(SERVER_CERT, SERVER_KEY).unwrap());
            let conn = ServerConnection::new(config).unwrap();
            let mut tls = StreamOwned::new(conn, tcp);
            let mut buf = [0u8; 1024];
            let mut seen = Vec::new();
            // A failed handshake (untrusted client) surfaces as a read error: just stop.
            while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                match tls.read(&mut buf) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => seen.extend_from_slice(&buf[..n]),
                }
            }
            tls.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecure")
                .unwrap();
            tls.conn.send_close_notify();
            let _ = tls.flush();
        })
    }

    fn get(
        config: &[u8],
        host: &str,
        port: u16,
    ) -> Result<pawells_core_native::http_client::HttpResponse, HttpError> {
        let config = Arc::new(client_config_with_pem(config).unwrap());
        client()
            .tls_config(config)
            .send(&HttpRequest::new("GET", &format!("https://{host}:{port}/")))
    }

    #[test]
    fn https_request_succeeds_with_trusted_ca() {
        let (port, server) = serve_tls();
        let response = get(CA, "localhost", port).unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.body(), b"secure");
        server.join().unwrap();
    }

    #[test]
    fn https_request_fails_with_unrelated_ca() {
        let (port, server) = serve_tls();
        assert_eq!(
            get(OTHER_CA, "localhost", port).unwrap_err(),
            HttpError::Tls
        );
        server.join().unwrap();
    }

    #[test]
    fn unclean_tls_close_is_a_read_error() {
        let (port, server) = serve(|tcp| {
            let config = Arc::new(server_config(SERVER_CERT, SERVER_KEY).unwrap());
            let conn = ServerConnection::new(config).unwrap();
            let mut tls = StreamOwned::new(conn, tcp);
            let mut buf = [0u8; 1024];
            let mut seen = Vec::new();
            while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                match tls.read(&mut buf) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => seen.extend_from_slice(&buf[..n]),
                }
            }
            // A body delimited by the close, ended without close_notify: a truncation attack
            // must not pass for a complete body.
            tls.write_all(b"HTTP/1.1 200 OK\r\n\r\npartial").unwrap();
            let _ = tls.flush();
            let _ = tls.sock.shutdown(Shutdown::Both);
        });
        assert_eq!(get(CA, "localhost", port).unwrap_err(), HttpError::Read);
        server.join().unwrap();
    }

    // Accepted exception to the "no real sleeps" test rule, as for the read timeout: the
    // handshake waits for a real 200 ms connect timeout.
    #[test]
    fn silent_server_during_handshake_is_connect_timeout() {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let (port, server) = serve(move |_tcp| {
            let _ = done_rx.recv_timeout(Duration::from_secs(10));
        });
        let config = Arc::new(client_config_with_pem(CA).unwrap());
        // The read timeout stays long: the handshake runs under the connect timeout.
        let result = client()
            .connect_timeout(Duration::from_millis(200))
            .tls_config(config)
            .send(&HttpRequest::new(
                "GET",
                &format!("https://localhost:{port}/"),
            ));
        done_tx.send(()).unwrap();
        assert_eq!(result.unwrap_err(), HttpError::ConnectTimeout);
        server.join().unwrap();
    }

    // Real-time as above: the deadline, shorter than the connect timeout, ends the handshake.
    #[test]
    fn silent_server_during_handshake_hits_the_deadline() {
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let (port, server) = serve(move |_tcp| {
            let _ = done_rx.recv_timeout(Duration::from_secs(10));
        });
        let config = Arc::new(client_config_with_pem(CA).unwrap());
        let started = Instant::now();
        // An IP literal, so the deadline is not spent on a `::1` address the server does not
        // listen on; the handshake never gets far enough to check the certificate name.
        let result = client()
            .deadline(Duration::from_millis(200))
            .tls_config(config)
            .send(&HttpRequest::new(
                "GET",
                &format!("https://127.0.0.1:{port}/"),
            ));
        let elapsed = started.elapsed();
        done_tx.send(()).unwrap();
        assert_eq!(result.unwrap_err(), HttpError::DeadlineExceeded);
        assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
        server.join().unwrap();
    }

    /// Names the child test a process should run; unset in the parent test process.
    const CHILD: &str = "PAWELLS_HTTP_CHILD";

    /// Runs the test `name` of this binary in a child process whose `SSL_CERT_FILE` is the
    /// fixture `cert_file`; the environment of this process never changes.
    fn run_child(name: &str, cert_file: &str) {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join(cert_file);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--test-threads=1"])
            .env(CHILD, name)
            .env("SSL_CERT_FILE", path)
            .env_remove("SSL_CERT_DIR")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{stdout}");
        assert!(stdout.contains("1 passed"), "{stdout}");
    }

    #[test]
    fn default_tls_config_failure_is_tls_config() {
        // The child sees an unreadable `SSL_CERT_FILE`, so the native roots are empty.
        run_child(
            "https::child_default_tls_config_failure",
            "absent-marker.pem",
        );
    }

    #[test]
    fn default_tls_config_serves_several_requests() {
        // The child's native roots are the test CA alone, so the default configuration is
        // deterministic and trusts the fixture server.
        run_child("https::child_default_tls_config_reused", "ca.pem");
    }

    #[test]
    fn child_default_tls_config_reused() {
        if std::env::var(CHILD).as_deref() != Ok("https::child_default_tls_config_reused") {
            return;
        }
        // One client without `tls_config`: the first request builds the default configuration,
        // the later ones reuse it.
        let client = client();
        for _ in 0..3 {
            let (port, server) = serve_tls();
            let response = client
                .send(&HttpRequest::new(
                    "GET",
                    &format!("https://localhost:{port}/"),
                ))
                .unwrap();
            assert_eq!(response.body(), b"secure");
            server.join().unwrap();
        }
    }

    #[test]
    fn child_default_tls_config_failure() {
        if std::env::var(CHILD).as_deref() != Ok("https::child_default_tls_config_failure") {
            return;
        }
        // A listener that accepts, so the failure comes from the TLS configuration and not from
        // the connection.
        let (port, server) = serve(|_tcp| {});
        let error = client()
            .send(&HttpRequest::new(
                "GET",
                &format!("https://127.0.0.1:{port}/"),
            ))
            .unwrap_err();
        assert_eq!(error, HttpError::TlsConfig);
        assert_eq!(error.to_string(), "TLS configuration unavailable");
        server.join().unwrap();
        // The failure is not cached: the next request builds again and fails the same way.
        let (port, server) = serve(|_tcp| {});
        let error = client()
            .send(&HttpRequest::new(
                "GET",
                &format!("https://127.0.0.1:{port}/"),
            ))
            .unwrap_err();
        assert_eq!(error, HttpError::TlsConfig);
        server.join().unwrap();
    }

    #[test]
    fn https_request_fails_for_wrong_name() {
        let (port, server) = serve_tls();
        // The certificate is for `localhost`, not the IP literal.
        assert_eq!(get(CA, "127.0.0.1", port).unwrap_err(), HttpError::Tls);
        server.join().unwrap();
    }
}
