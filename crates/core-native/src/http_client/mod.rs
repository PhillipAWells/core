//! Blocking HTTP/1.1 client over the codec of `pawells_core::http`. `https` URLs also need the
//! `tls` feature.
//!
//! [`HttpClient::send`] makes one request on the calling thread over a new connection;
//! [`http_stats`] reads the process-wide counters.

use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Ipv6Addr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use pawells_core::http::{
    Error as CodecError, Event, HeaderMap, Limits, Method, RequestHead, ResponseDecoder, Version,
};

#[cfg(feature = "tls")]
use std::sync::{Arc, OnceLock};

mod observer;

pub use observer::{HttpStats, http_stats};

/// Failure of an HTTP request.
///
/// Messages are fixed text; they never carry URLs, host names, header names or values, response
/// bytes or operating-system detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum HttpError {
    /// The URL is malformed, has user information or has no host.
    #[error("invalid URL")]
    InvalidUrl,
    /// The URL scheme is neither `http` nor `https`.
    #[error("unsupported URL scheme")]
    UnsupportedScheme,
    /// An `https` URL was used but the `tls` feature is not enabled.
    #[error("https is unavailable without the tls feature")]
    TlsUnavailable,
    /// The method, target or a header is not valid, or the caller set a header the client reserves
    /// (`Host`, `Content-Length`, `Transfer-Encoding`, `Connection` or one of the hop-by-hop
    /// headers `Upgrade`, `Keep-Alive`, `TE`, `Proxy-Connection` and `Expect`).
    #[error("invalid request")]
    InvalidRequest,
    /// A timeout or the deadline in the client configuration is zero.
    #[error("invalid client configuration")]
    InvalidConfig,
    /// The host name could not be resolved.
    #[error("host resolution failed")]
    Resolve,
    /// No resolved address accepted the connection.
    #[error("connection failed")]
    Connect,
    /// A connect attempt, or a read or write of the TLS handshake, did not finish within the
    /// connect timeout.
    #[error("connect timed out")]
    ConnectTimeout,
    /// The TLS handshake failed, for example an untrusted or mismatched certificate.
    #[cfg(feature = "tls")]
    #[error("TLS handshake failed")]
    Tls,
    /// No TLS configuration was set and the default one could not be built, for example because
    /// the operating-system trust store has no usable root (see
    /// [`native_root_store`](crate::tls::native_root_store)). No connection data was exchanged.
    #[cfg(feature = "tls")]
    #[error("TLS configuration unavailable")]
    TlsConfig,
    /// Writing the request failed.
    #[error("request write failed")]
    Write,
    /// A write did not finish within the write timeout.
    #[error("write timed out")]
    WriteTimeout,
    /// Reading the response failed.
    #[error("response read failed")]
    Read,
    /// A read did not finish within the read timeout.
    #[error("read timed out")]
    ReadTimeout,
    /// The overall deadline set with [`HttpClient::deadline`] passed before the response was
    /// complete: no time was left for the next connect attempt, TLS handshake step, read or
    /// write, or one of them timed out because the deadline, not its own timeout, cut it short.
    #[error("request deadline exceeded")]
    DeadlineExceeded,
    /// The response head or body exceeds the configured limits. With
    /// [`HttpClient::truncate_body`] a body over the limit is truncated instead, and only the head
    /// limits (and a `Content-Length` too large for `u64`) produce this error.
    #[error("response exceeds the configured limits")]
    LimitExceeded,
    /// The response is not valid HTTP/1.1 under the strict codec rules.
    #[error("malformed response")]
    MalformedResponse,
    /// The connection ended before the response was complete.
    #[error("response truncated")]
    Truncated,
    /// The server answered with a protocol switch, which this client does not support.
    #[error("unexpected protocol switch")]
    UnexpectedUpgrade,
}

impl From<CodecError> for HttpError {
    fn from(error: CodecError) -> Self {
        match error {
            CodecError::HeadTooLarge | CodecError::TooManyHeaders | CodecError::BodyTooLarge => {
                Self::LimitExceeded
            }
            CodecError::Incomplete => Self::Truncated,
            CodecError::UnsolicitedUpgrade => Self::UnexpectedUpgrade,
            _ => Self::MalformedResponse,
        }
    }
}

/// A request: method, absolute `http` or `https` URL, headers and body.
///
/// `Host`, `Content-Length`, `Transfer-Encoding` and `Connection` are set by the client, and the
/// hop-by-hop headers `Upgrade`, `Keep-Alive`, `TE`, `Proxy-Connection` and `Expect` ask for
/// behaviour it does not implement; setting any of them yourself (in any letter case) is rejected
/// with [`HttpError::InvalidRequest`] when the request is sent. `Debug` shows neither the URL, the
/// headers nor the body.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpRequest {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpRequest {
    /// A request with `method` (for example `"GET"`) to `url`, with no headers and no body.
    ///
    /// Nothing is validated until the request is sent.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core_native::http_client::HttpRequest;
    ///
    /// let request = HttpRequest::new("POST", "http://127.0.0.1:9/ingest")
    ///     .header("Content-Type", "application/json")
    ///     .body(b"{}".to_vec());
    /// # let _ = request;
    /// ```
    pub fn new(method: &str, url: &str) -> Self {
        Self {
            method: method.to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// Appends a header.
    #[must_use]
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Sets the body, sent with a `Content-Length`.
    #[must_use]
    pub fn body(mut self, body: Vec<u8>) -> Self {
        self.body = body;
        self
    }
}

impl fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpRequest")
            .field("method", &self.method)
            .finish_non_exhaustive()
    }
}

/// A complete response. Redirects are not followed: a `3xx` is returned as is.
///
/// `Debug` shows the status, the number of headers, the body length and the truncation flag only,
/// never a header name or value or a body byte.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpResponse {
    status: u16,
    headers: HeaderMap,
    body: Vec<u8>,
    truncated: bool,
}

impl HttpResponse {
    /// The status code (`200..=599`; interim `1xx` responses are skipped).
    pub fn status(&self) -> u16 {
        self.status
    }

    /// The response headers.
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// The decoded body.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Consumes the response and returns its body.
    pub fn into_body(self) -> Vec<u8> {
        self.body
    }

    /// Whether the body was cut at `Limits::max_body_bytes` because the client was built with
    /// [`HttpClient::truncate_body`] and the server sent more. The body then holds exactly the
    /// first `max_body_bytes` bytes; the rest was never read. Always `false` otherwise.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }
}

impl fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("headers", &self.headers.len())
            .field("body_len", &self.body.len())
            .field("truncated", &self.truncated)
            .finish()
    }
}

/// A blocking HTTP/1.1 client; one connection per request, on the calling thread.
///
/// The connection is closed after the response (`Connection: close`). Timeouts apply per
/// operation: each connect attempt, each socket read and each socket write. An optional overall
/// [`deadline`](Self::deadline) bounds the whole call on top of them. Resolving a host name uses
/// the operating-system resolver and is bounded by neither; use an IP literal where that matters.
///
/// # Examples
///
/// ```no_run
/// use std::time::Duration;
/// use pawells_core_native::http_client::{HttpClient, HttpRequest};
///
/// let client = HttpClient::new().read_timeout(Duration::from_secs(5));
/// let response = client.send(&HttpRequest::new("GET", "http://127.0.0.1:8080/health"))?;
/// assert_eq!(response.status(), 200);
/// # Ok::<(), pawells_core_native::http_client::HttpError>(())
/// ```
#[derive(Debug, Clone)]
pub struct HttpClient {
    limits: Limits,
    truncate_body: bool,
    connect_timeout: Duration,
    read_timeout: Duration,
    write_timeout: Duration,
    deadline: Option<Duration>,
    #[cfg(feature = "tls")]
    tls: Option<Arc<rustls::ClientConfig>>,
    /// The default (native roots) configuration, built on the first `https` request without
    /// `tls` and reused afterwards. A failed build is not stored.
    #[cfg(feature = "tls")]
    default_tls: OnceLock<Arc<rustls::ClientConfig>>,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    /// A client with default `Limits` and 10 s connect, 30 s read and 30 s write timeouts.
    pub fn new() -> Self {
        Self {
            limits: Limits::default(),
            truncate_body: false,
            connect_timeout: Duration::from_secs(10),
            read_timeout: Duration::from_secs(30),
            write_timeout: Duration::from_secs(30),
            deadline: None,
            #[cfg(feature = "tls")]
            tls: None,
            #[cfg(feature = "tls")]
            default_tls: OnceLock::new(),
        }
    }

    /// Sets the size limits applied to the response head and body.
    #[must_use]
    pub fn limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Chooses what a response body longer than `Limits::max_body_bytes` does. Default `false`:
    /// [`send`](Self::send) fails with [`HttpError::LimitExceeded`] and the status is lost. With
    /// `true` the client keeps the first `max_body_bytes` bytes, stops reading and returns the
    /// status, the headers and that prefix, with [`HttpResponse::is_truncated`] set; this applies
    /// to a declared `Content-Length` over the limit as well as to a chunked or until-close body.
    /// The head limits are unchanged.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::Limits;
    /// use pawells_core_native::http_client::HttpClient;
    ///
    /// let client = HttpClient::new()
    ///     .limits(Limits::new().with_max_body_bytes(64 * 1024))
    ///     .truncate_body(true);
    /// # let _ = client;
    /// ```
    #[must_use]
    pub fn truncate_body(mut self, truncate: bool) -> Self {
        self.truncate_body = truncate;
        self
    }

    /// Sets the timeout of each connect attempt (and of the TLS handshake I/O). Must be non-zero.
    #[must_use]
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Sets the timeout of each socket read. Must be non-zero.
    #[must_use]
    pub fn read_timeout(mut self, timeout: Duration) -> Self {
        self.read_timeout = timeout;
        self
    }

    /// Sets the timeout of each socket write. Must be non-zero.
    #[must_use]
    pub fn write_timeout(mut self, timeout: Duration) -> Self {
        self.write_timeout = timeout;
        self
    }

    /// Sets an overall deadline for each [`send`](Self::send): the whole call, from the first
    /// connect attempt to the last byte of the response, must finish within `deadline`. Must be
    /// non-zero. Default: none, so only the per-operation timeouts apply.
    ///
    /// Before each connect attempt, each TLS handshake read or write and each socket read or
    /// write, the operation's own timeout is capped by the time left. Host name resolution runs
    /// before the clock can interrupt it and is not bounded: the deadline is checked once it
    /// returns. A deadline too long to add to the current instant is treated as none.
    ///
    /// # Errors
    ///
    /// [`send`](Self::send) fails with [`HttpError::DeadlineExceeded`] when the deadline passes,
    /// and with [`HttpError::InvalidConfig`] when it is zero.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::time::Duration;
    /// use pawells_core_native::http_client::HttpClient;
    ///
    /// let client = HttpClient::new()
    ///     .read_timeout(Duration::from_secs(5))
    ///     .deadline(Duration::from_secs(20));
    /// # let _ = client;
    /// ```
    #[must_use]
    pub fn deadline(mut self, deadline: Duration) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// Sets the TLS configuration for `https` URLs. Without it, `https` uses
    /// [`client_config`](crate::tls::client_config) (operating-system roots), built on the first
    /// `https` request and reused by this client (and by clones made after that request); a
    /// failure to build it is [`HttpError::TlsConfig`], is not stored and is retried on the next
    /// request.
    #[cfg(feature = "tls")]
    #[must_use]
    pub fn tls_config(mut self, config: Arc<rustls::ClientConfig>) -> Self {
        self.tls = Some(config);
        self
    }

    /// Sends `request` and returns the complete response.
    ///
    /// # Errors
    ///
    /// [`HttpError`]; see its variants. Nothing is retried and no redirect is followed.
    pub fn send(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        observer::record_request();
        let result = self.send_inner(request);
        match &result {
            Ok(_) => observer::record_request_ok(),
            Err(error) => observer::record_error(*error),
        }
        result
    }

    fn send_inner(&self, request: &HttpRequest) -> Result<HttpResponse, HttpError> {
        if self.connect_timeout.is_zero()
            || self.read_timeout.is_zero()
            || self.write_timeout.is_zero()
            || self.deadline.is_some_and(|d| d.is_zero())
        {
            return Err(HttpError::InvalidConfig);
        }
        let end = self.deadline.and_then(|d| Instant::now().checked_add(d));
        let url = Url::parse(&request.url)?;
        let method = Method::new(&request.method).map_err(|_| HttpError::InvalidRequest)?;
        let head = encode_head(request, &url, &method)?;
        let tcp = self.connect(&url, end)?;
        let conn = Conn::new(tcp, end, self.read_timeout, self.write_timeout);
        let mut stream = self.upgrade_stream(&url, conn)?;
        // Head and body go out as two writes: the socket has Nagle disabled and the TLS stream
        // buffers records, so the body is never copied into a second buffer.
        stream.write_all(&head).map_err(write_error)?;
        if !request.body.is_empty() {
            stream.write_all(&request.body).map_err(write_error)?;
        }
        stream.flush().map_err(write_error)?;
        read_response(&mut *stream, self.limits, self.truncate_body, method)
    }

    fn connect(&self, url: &Url, end: Option<Instant>) -> Result<TcpStream, HttpError> {
        let addrs = (url.host.as_str(), url.port)
            .to_socket_addrs()
            .map_err(|_| HttpError::Resolve)?;
        // Resolution cannot be interrupted; the deadline is checked once it returns.
        remaining(end, self.connect_timeout)?;
        let mut timed_out = false;
        for addr in addrs {
            let (timeout, capped) = remaining(end, self.connect_timeout)?;
            match TcpStream::connect_timeout(&addr, timeout) {
                Ok(tcp) => {
                    // Small requests should not wait on Nagle; failure to set it is harmless.
                    let _ = tcp.set_nodelay(true);
                    observer::record_connection();
                    return Ok(tcp);
                }
                Err(e) if capped && is_timeout(&e) => return Err(HttpError::DeadlineExceeded),
                Err(e) => timed_out |= is_timeout(&e),
            }
        }
        Err(connect_failure(timed_out))
    }

    /// The configuration for an `https` request: the one set with `tls_config`, else the cached
    /// default, made by `build` on first use. A failed build is not stored.
    #[cfg(feature = "tls")]
    fn https_config<E>(
        &self,
        build: impl FnOnce() -> Result<rustls::ClientConfig, E>,
    ) -> Result<Arc<rustls::ClientConfig>, HttpError> {
        if let Some(config) = &self.tls {
            return Ok(Arc::clone(config));
        }
        if let Some(config) = self.default_tls.get() {
            return Ok(Arc::clone(config));
        }
        let built = Arc::new(build().map_err(|_| HttpError::TlsConfig)?);
        // A concurrent first request may have stored its own; both are equivalent.
        Ok(Arc::clone(self.default_tls.get_or_init(|| built)))
    }

    #[cfg(feature = "tls")]
    fn upgrade_stream(&self, url: &Url, mut conn: Conn) -> Result<Box<dyn Stream>, HttpError> {
        if !url.https {
            return Ok(Box::new(conn));
        }
        let config = self.https_config(crate::tls::client_config)?;
        let name = rustls::pki_types::ServerName::try_from(url.host.clone())
            .map_err(|_| HttpError::InvalidUrl)?;
        let mut tls = rustls::ClientConnection::new(config, name).map_err(|_| HttpError::Tls)?;
        // The handshake I/O runs under the connect timeout; the read and write timeouts apply
        // again once it is done. The deadline caps both.
        conn.set_timeouts(self.connect_timeout, self.connect_timeout);
        let handshake = complete_handshake(&mut tls, &mut conn);
        observer::record_handshake(handshake.is_ok());
        handshake?;
        conn.set_timeouts(self.read_timeout, self.write_timeout);
        Ok(Box::new(rustls::StreamOwned::new(tls, conn)))
    }

    #[cfg(not(feature = "tls"))]
    #[allow(clippy::unused_self)] // keeps one signature for both feature sets
    fn upgrade_stream(&self, url: &Url, conn: Conn) -> Result<Box<dyn Stream>, HttpError> {
        // `Url::parse` already rejected `https`; this keeps the guarantee local to the stream.
        if url.https {
            return Err(HttpError::TlsUnavailable);
        }
        Ok(Box::new(conn))
    }
}

/// Runs the TLS handshake I/O to completion, mapping a failure to its closed error.
#[cfg(feature = "tls")]
fn complete_handshake(
    tls: &mut rustls::ClientConnection,
    conn: &mut Conn,
) -> Result<(), HttpError> {
    while tls.is_handshaking() {
        tls.complete_io(conn).map_err(|e| {
            if is_deadline(&e) {
                HttpError::DeadlineExceeded
            } else if is_timeout(&e) {
                HttpError::ConnectTimeout
            } else {
                HttpError::Tls
            }
        })?;
    }
    Ok(())
}

trait Stream: Read + Write {}
impl<T: Read + Write> Stream for T {}

/// The timeout for the next operation: `timeout`, capped by the time left before `end`, and
/// whether the cap applied. No time left is [`HttpError::DeadlineExceeded`].
fn remaining(end: Option<Instant>, timeout: Duration) -> Result<(Duration, bool), HttpError> {
    let Some(end) = end else {
        return Ok((timeout, false));
    };
    let left = end.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(HttpError::DeadlineExceeded)
    } else if left < timeout {
        Ok((left, true))
    } else {
        Ok((timeout, false))
    }
}

/// Payload of the I/O error a [`Conn`] returns when the deadline ends an operation; the error
/// mappers turn it into [`HttpError::DeadlineExceeded`].
#[derive(Debug, thiserror::Error)]
#[error("request deadline exceeded")]
struct DeadlineElapsed;

fn deadline_io_error() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, DeadlineElapsed)
}

fn is_deadline(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<DeadlineElapsed>())
}

/// A connected socket that sets its read or write timeout before each operation: the current
/// per-operation timeout, capped by the time left before the deadline. A socket call is made
/// only when the effective timeout changes.
struct Conn {
    tcp: TcpStream,
    end: Option<Instant>,
    read_timeout: Duration,
    write_timeout: Duration,
    applied_read: Option<Duration>,
    applied_write: Option<Duration>,
}

impl Conn {
    fn new(tcp: TcpStream, end: Option<Instant>, read: Duration, write: Duration) -> Self {
        Self {
            tcp,
            end,
            read_timeout: read,
            write_timeout: write,
            applied_read: None,
            applied_write: None,
        }
    }

    #[cfg(feature = "tls")]
    fn set_timeouts(&mut self, read: Duration, write: Duration) {
        self.read_timeout = read;
        self.write_timeout = write;
    }

    /// The effective timeout of the next operation, or the deadline error when no time is left.
    fn effective(&self, timeout: Duration) -> io::Result<(Duration, bool)> {
        remaining(self.end, timeout).map_err(|_| deadline_io_error())
    }
}

/// Maps a timed-out operation that the deadline cut short to the deadline error.
fn cap_error(error: io::Error, capped: bool) -> io::Error {
    if capped && is_timeout(&error) {
        deadline_io_error()
    } else {
        error
    }
}

impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let (timeout, capped) = self.effective(self.read_timeout)?;
        if self.applied_read != Some(timeout) {
            self.tcp.set_read_timeout(Some(timeout))?;
            self.applied_read = Some(timeout);
        }
        self.tcp.read(buf).map_err(|e| cap_error(e, capped))
    }
}

impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let (timeout, capped) = self.effective(self.write_timeout)?;
        if self.applied_write != Some(timeout) {
            self.tcp.set_write_timeout(Some(timeout))?;
            self.applied_write = Some(timeout);
        }
        self.tcp.write(buf).map_err(|e| cap_error(e, capped))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

fn is_timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// The error when no resolved address accepted a connection; `timed_out` is true when any
/// address attempt timed out.
fn connect_failure(timed_out: bool) -> HttpError {
    if timed_out {
        HttpError::ConnectTimeout
    } else {
        HttpError::Connect
    }
}

fn write_error(error: io::Error) -> HttpError {
    if is_deadline(&error) {
        HttpError::DeadlineExceeded
    } else if is_timeout(&error) {
        HttpError::WriteTimeout
    } else {
        HttpError::Write
    }
}

fn read_error(error: &io::Error) -> HttpError {
    if is_deadline(error) {
        HttpError::DeadlineExceeded
    } else if is_timeout(error) {
        HttpError::ReadTimeout
    } else {
        HttpError::Read
    }
}

/// A parsed absolute `http` or `https` URL.
struct Url {
    https: bool,
    /// Host without IPv6 brackets.
    host: String,
    port: u16,
    /// Value of the `Host` header.
    authority: String,
    /// Origin-form request target.
    target: String,
}

impl Url {
    fn parse(input: &str) -> Result<Self, HttpError> {
        if input.bytes().any(|b| b.is_ascii_control() || b == b' ') {
            return Err(HttpError::InvalidUrl);
        }
        let (scheme, rest) = input.split_once("://").ok_or(HttpError::InvalidUrl)?;
        let https = if scheme.eq_ignore_ascii_case("http") {
            false
        } else if scheme.eq_ignore_ascii_case("https") {
            true
        } else {
            return Err(HttpError::UnsupportedScheme);
        };
        #[cfg(not(feature = "tls"))]
        if https {
            return Err(HttpError::TlsUnavailable);
        }
        // The fragment is never sent.
        let rest = rest.split('#').next().unwrap_or_default();
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        if authority.contains('@') {
            return Err(HttpError::InvalidUrl);
        }
        let default_port = if https { 443 } else { 80 };
        let (host, port) = split_authority(authority, default_port)?;
        let target = if tail.is_empty() {
            "/".to_owned()
        } else if tail.starts_with('?') {
            format!("/{tail}")
        } else {
            tail.to_owned()
        };
        Ok(Self {
            https,
            host: host.to_owned(),
            port,
            authority: authority.to_owned(),
            target,
        })
    }
}

fn split_authority(authority: &str, default_port: u16) -> Result<(&str, u16), HttpError> {
    let (host, port_text) = if let Some(inner) = authority.strip_prefix('[') {
        let (host, after) = inner.split_once(']').ok_or(HttpError::InvalidUrl)?;
        match after {
            "" => (host, None),
            _ => (
                host,
                Some(after.strip_prefix(':').ok_or(HttpError::InvalidUrl)?),
            ),
        }
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        }
    };
    let bracketed = authority.starts_with('[');
    // Brackets hold an IPv6 literal only; an unbracketed host never contains a colon.
    if host.is_empty()
        || (bracketed && host.parse::<Ipv6Addr>().is_err())
        || (!bracketed && host.contains(':'))
    {
        return Err(HttpError::InvalidUrl);
    }
    let port = match port_text {
        None => default_port,
        Some(text) => {
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(HttpError::InvalidUrl);
            }
            match text.parse::<u16>() {
                Ok(port) if port != 0 => port,
                _ => return Err(HttpError::InvalidUrl),
            }
        }
    };
    Ok((host, port))
}

/// Header names the caller may not set: framing headers the client writes itself and hop-by-hop
/// headers that ask for behaviour it does not implement (protocol switch, persistent connections,
/// transfer codings, `100-continue`).
const RESERVED_HEADERS: [&str; 9] = [
    "host",
    "content-length",
    "transfer-encoding",
    "connection",
    "upgrade",
    "keep-alive",
    "te",
    "proxy-connection",
    "expect",
];

/// The encoded request head; the body is written after it as is.
fn encode_head(request: &HttpRequest, url: &Url, method: &Method) -> Result<Vec<u8>, HttpError> {
    let mut headers = HeaderMap::new();
    for (name, value) in &request.headers {
        let reserved = RESERVED_HEADERS
            .iter()
            .any(|r| name.eq_ignore_ascii_case(r));
        if reserved {
            return Err(HttpError::InvalidRequest);
        }
        headers
            .append(name, value)
            .map_err(|_| HttpError::InvalidRequest)?;
    }
    let invalid = |_| HttpError::InvalidRequest;
    headers.append("Host", &url.authority).map_err(invalid)?;
    headers.append("Connection", "close").map_err(invalid)?;
    let wants_length =
        !request.body.is_empty() || matches!(method.as_str(), "POST" | "PUT" | "PATCH");
    if wants_length {
        headers
            .append("Content-Length", &request.body.len().to_string())
            .map_err(invalid)?;
    }
    let head =
        RequestHead::new(method.clone(), &url.target, Version::Http11, headers).map_err(invalid)?;
    let mut wire = Vec::new();
    head.encode(&mut wire);
    Ok(wire)
}

/// Reads one response. With `truncate`, the codec runs without a body limit and the client cuts
/// the body at `limits.max_body_bytes` itself, returning as soon as a byte beyond it arrives.
fn read_response(
    stream: &mut dyn Stream,
    limits: Limits,
    truncate: bool,
    method: Method,
) -> Result<HttpResponse, HttpError> {
    let keep = truncate.then(|| usize::try_from(limits.max_body_bytes).unwrap_or(usize::MAX));
    let codec_limits = if truncate {
        limits.with_max_body_bytes(u64::MAX)
    } else {
        limits
    };
    let mut decoder = ResponseDecoder::new(codec_limits, method);
    let mut pending: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut head = None;
    let mut body = Vec::new();
    loop {
        let mut offset = 0;
        let mut complete = false;
        loop {
            let input = pending.get(offset..).unwrap_or_default();
            let (used, event) = decoder.decode(input)?;
            offset = offset.saturating_add(used);
            match event {
                Event::Head(h) => {
                    if h.status() == 101 {
                        return Err(HttpError::UnexpectedUpgrade);
                    }
                    // Interim responses are skipped; the final head follows.
                    if h.status() >= 200 {
                        head = Some(h);
                    }
                }
                Event::Data(data) => {
                    if let Some(keep) = keep {
                        let room = keep.saturating_sub(body.len());
                        if data.len() > room {
                            body.extend_from_slice(data.get(..room).unwrap_or_default());
                            return finish(head, body, true);
                        }
                    }
                    body.extend_from_slice(data);
                }
                Event::End => {
                    if head.is_some() {
                        complete = true;
                        break;
                    }
                }
                Event::NeedMore => break,
                // Trailers are validated by the codec and dropped; `Event` may grow.
                _ => {}
            }
        }
        pending.drain(..offset);
        if complete {
            return finish(head, body, false);
        }
        match stream.read(&mut chunk) {
            Ok(0) => {
                decoder.finish()?;
                // A body that runs until close is complete here; anything else was caught above.
                return finish(head, body, false);
            }
            Ok(n) => pending.extend_from_slice(chunk.get(..n).unwrap_or_default()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(read_error(&e)),
        }
    }
}

fn finish(
    head: Option<pawells_core::http::ResponseHead>,
    body: Vec<u8>,
    truncated: bool,
) -> Result<HttpResponse, HttpError> {
    let head = head.ok_or(HttpError::Truncated)?;
    Ok(HttpResponse {
        status: head.status(),
        headers: head.headers().clone(),
        body,
        truncated,
    })
}

/// Compiles and runs the fenced `rust` blocks of `docs/http-client.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/http-client.md")]
struct ReadmeDoctests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_timed_out_address_yields_connect_timeout() {
        let errors = [
            io::Error::from(io::ErrorKind::TimedOut),
            io::Error::from(io::ErrorKind::ConnectionRefused),
        ];
        let mut timed_out = false;
        for e in &errors {
            timed_out |= is_timeout(e);
        }
        assert!(matches!(
            connect_failure(timed_out),
            HttpError::ConnectTimeout
        ));
        assert!(matches!(connect_failure(false), HttpError::Connect));
    }

    // A write timeout cannot be provoked portably over loopback (the kernel buffers grow to
    // hundreds of MiB), so the error mapping is checked directly.
    #[test]
    fn io_errors_map_to_fixed_variants() {
        let timed_out = io::Error::from(io::ErrorKind::TimedOut);
        let would_block = io::Error::from(io::ErrorKind::WouldBlock);
        let broken = io::Error::from(io::ErrorKind::BrokenPipe);
        assert_eq!(write_error(timed_out), HttpError::WriteTimeout);
        assert_eq!(write_error(would_block), HttpError::WriteTimeout);
        assert_eq!(write_error(broken), HttpError::Write);
        assert_eq!(
            read_error(&io::Error::from(io::ErrorKind::TimedOut)),
            HttpError::ReadTimeout
        );
        assert_eq!(
            read_error(&io::Error::from(io::ErrorKind::ConnectionReset)),
            HttpError::Read
        );
        assert_eq!(
            write_error(deadline_io_error()),
            HttpError::DeadlineExceeded
        );
        assert_eq!(
            read_error(&deadline_io_error()),
            HttpError::DeadlineExceeded
        );
    }

    #[test]
    fn remaining_caps_the_timeout_by_the_deadline() {
        let timeout = Duration::from_secs(30);
        assert_eq!(remaining(None, timeout), Ok((timeout, false)));
        let far = Instant::now() + Duration::from_secs(3600);
        assert_eq!(remaining(Some(far), timeout), Ok((timeout, false)));
        let near = Instant::now() + Duration::from_secs(10);
        let (capped, limited) = remaining(Some(near), timeout).unwrap();
        assert!(limited);
        assert!(capped <= Duration::from_secs(10) && !capped.is_zero());
        let past = Instant::now();
        assert_eq!(
            remaining(Some(past), timeout),
            Err(HttpError::DeadlineExceeded)
        );
    }

    #[test]
    fn deadline_cut_maps_only_capped_timeouts() {
        let cut = cap_error(io::Error::from(io::ErrorKind::TimedOut), true);
        assert!(is_deadline(&cut));
        let cut = cap_error(io::Error::from(io::ErrorKind::WouldBlock), true);
        assert!(is_deadline(&cut));
        let own = cap_error(io::Error::from(io::ErrorKind::TimedOut), false);
        assert!(!is_deadline(&own));
        assert_eq!(read_error(&own), HttpError::ReadTimeout);
        let reset = cap_error(io::Error::from(io::ErrorKind::ConnectionReset), true);
        assert_eq!(read_error(&reset), HttpError::Read);
    }

    #[cfg(feature = "tls")]
    #[test]
    fn default_tls_config_is_built_once_and_failures_are_retried() {
        const CA: &[u8] = include_bytes!("../../tests/fixtures/ca.pem");
        let client = HttpClient::new();
        let mut builds = 0;
        let failed = client.https_config(|| {
            builds += 1;
            Err::<rustls::ClientConfig, ()>(())
        });
        assert_eq!(failed.unwrap_err(), HttpError::TlsConfig);
        let first = client
            .https_config(|| {
                builds += 1;
                crate::tls::client_config_with_pem(CA)
            })
            .unwrap();
        let second = client
            .https_config(|| {
                builds += 1;
                crate::tls::client_config_with_pem(CA)
            })
            .unwrap();
        assert_eq!(builds, 2);
        assert!(Arc::ptr_eq(&first, &second));
        // A clone made after the first build shares the cached configuration.
        let third = client
            .clone()
            .https_config(|| Err::<rustls::ClientConfig, ()>(()))
            .unwrap();
        assert!(Arc::ptr_eq(&first, &third));
        // An explicit configuration wins and never builds the default.
        let explicit = Arc::new(crate::tls::client_config_with_pem(CA).unwrap());
        let chosen = HttpClient::new()
            .tls_config(Arc::clone(&explicit))
            .https_config(|| Err::<rustls::ClientConfig, ()>(()))
            .unwrap();
        assert!(Arc::ptr_eq(&explicit, &chosen));
    }

    /// The parse result of an accepted URL: (https, host, port, Host value, target).
    fn parsed(input: &str) -> (bool, String, u16, String, String) {
        let url = Url::parse(input).unwrap_or_else(|e| panic!("{input}: {e:?}"));
        (url.https, url.host, url.port, url.authority, url.target)
    }

    #[test]
    fn accepted_url_shapes() {
        let cases: &[(&str, bool, &str, u16, &str, &str)] = &[
            // input, https, host, port, Host value, target
            ("http://h", false, "h", 80, "h", "/"),
            ("http://h/", false, "h", 80, "h", "/"),
            ("http://h:8080/p", false, "h", 8080, "h:8080", "/p"),
            // An explicit default port stays in the Host value as written.
            ("http://h:80/", false, "h", 80, "h:80", "/"),
            ("HTTP://h/", false, "h", 80, "h", "/"),
            ("Http://h/", false, "h", 80, "h", "/"),
            ("http://[::1]/", false, "::1", 80, "[::1]", "/"),
            (
                "http://[::1]:8080/x",
                false,
                "::1",
                8080,
                "[::1]:8080",
                "/x",
            ),
            ("http://[::1]", false, "::1", 80, "[::1]", "/"),
            ("http://h/p#frag", false, "h", 80, "h", "/p"),
            ("http://h#frag", false, "h", 80, "h", "/"),
            ("http://h/p?q#frag?x", false, "h", 80, "h", "/p?q"),
            ("http://h/?x", false, "h", 80, "h", "/?x"),
            ("http://h?x", false, "h", 80, "h", "/?x"),
            ("http://h:81?x=1", false, "h", 81, "h:81", "/?x=1"),
            ("http://h:65535/", false, "h", 65535, "h:65535", "/"),
            ("http://h:0080/", false, "h", 80, "h:0080", "/"),
        ];
        for &(input, https, host, port, authority, target) in cases {
            assert_eq!(
                parsed(input),
                (
                    https,
                    host.to_owned(),
                    port,
                    authority.to_owned(),
                    target.to_owned()
                ),
                "{input}"
            );
        }
    }

    #[cfg(feature = "tls")]
    #[test]
    fn accepted_https_url_shapes() {
        let cases: &[(&str, &str, u16, &str)] = &[
            ("https://h/", "h", 443, "h"),
            ("HTTPS://h/", "h", 443, "h"),
            ("https://h:8443/", "h", 8443, "h:8443"),
            ("https://[::1]/", "::1", 443, "[::1]"),
        ];
        for &(input, host, port, authority) in cases {
            assert_eq!(
                parsed(input),
                (
                    true,
                    host.to_owned(),
                    port,
                    authority.to_owned(),
                    "/".to_owned()
                ),
                "{input}"
            );
        }
    }

    #[cfg(not(feature = "tls"))]
    #[test]
    fn https_url_needs_tls() {
        for input in ["https://h/", "HTTPS://h/"] {
            assert_eq!(
                Url::parse(input).err(),
                Some(HttpError::TlsUnavailable),
                "{input}"
            );
        }
    }

    #[test]
    fn rejected_url_shapes() {
        let cases: &[(&str, HttpError)] = &[
            ("not a url", HttpError::InvalidUrl),
            ("h/path", HttpError::InvalidUrl),
            ("ftp://h/", HttpError::UnsupportedScheme),
            ("httpx://h/", HttpError::UnsupportedScheme),
            ("http://user@h/", HttpError::InvalidUrl),
            ("http:///p", HttpError::InvalidUrl),
            ("http://:80/", HttpError::InvalidUrl),
            ("http://h:/", HttpError::InvalidUrl),
            ("http://h:ab/", HttpError::InvalidUrl),
            ("http://h:+80/", HttpError::InvalidUrl),
            ("http://h:0/", HttpError::InvalidUrl),
            ("http://h:65536/", HttpError::InvalidUrl),
            ("http://h:99999999/", HttpError::InvalidUrl),
            ("http://h:1:2/", HttpError::InvalidUrl),
            ("http://::1/", HttpError::InvalidUrl),
            ("http://[::1/", HttpError::InvalidUrl),
            ("http://[::1]x/", HttpError::InvalidUrl),
            ("http://[::1]:/", HttpError::InvalidUrl),
            ("http://[::1]:99999/", HttpError::InvalidUrl),
            ("http://[]/", HttpError::InvalidUrl),
            // Brackets hold an IPv6 literal only.
            ("http://[h]/", HttpError::InvalidUrl),
            ("http://[127.0.0.1]/", HttpError::InvalidUrl),
            ("http://h/a b", HttpError::InvalidUrl),
            ("http://h/\r\n", HttpError::InvalidUrl),
        ];
        for &(input, error) in cases {
            assert_eq!(Url::parse(input).err(), Some(error), "{input}");
        }
    }

    #[test]
    fn split_authority_reports_host_and_port() {
        let accepted: &[(&str, u16, &str, u16)] = &[
            ("h", 80, "h", 80),
            ("h", 443, "h", 443),
            ("h:1", 80, "h", 1),
            ("[::1]", 443, "::1", 443),
            ("[::1]:9", 80, "::1", 9),
            ("[2001:db8::1]:65535", 80, "2001:db8::1", 65535),
        ];
        for &(authority, default_port, host, port) in accepted {
            assert_eq!(
                split_authority(authority, default_port),
                Ok((host, port)),
                "{authority}"
            );
        }
        for authority in [
            "", "h:", "h:x", "h:65536", "::1", "[::1", "[::1]x", "[::1]:", "[]", "[h]", ":80",
        ] {
            assert_eq!(
                split_authority(authority, 80),
                Err(HttpError::InvalidUrl),
                "{authority}"
            );
        }
    }
}
