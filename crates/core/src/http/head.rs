//! Request and response heads: parse and encode.

use super::body::check_framing;
use super::error::Error;
use super::headers::{HeaderMap, is_field_value, is_token};
use super::limits::Limits;

/// An HTTP method: a validated token such as `GET`.
///
/// # Examples
///
/// ```
/// use pawells_core::http::Method;
///
/// let get = Method::new("GET")?;
/// assert_eq!(get.as_str(), "GET");
/// assert!(Method::new("GE T").is_err());
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Method(MethodKind);

/// The representation of a [`Method`]: the standard methods of RFC 9110 and `PATCH` without an
/// allocation, any other token as an owned extension.
///
/// A standard method is always held as its variant (`Method::new` maps the exact text to it),
/// so the derived equality compares methods by their text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum MethodKind {
    Get,
    Head,
    Post,
    Put,
    Delete,
    Connect,
    Options,
    Trace,
    Patch,
    Extension(String),
}

impl MethodKind {
    /// The standard method spelled exactly `s` (methods are case-sensitive).
    fn standard(s: &str) -> Option<Self> {
        Some(match s {
            "GET" => Self::Get,
            "HEAD" => Self::Head,
            "POST" => Self::Post,
            "PUT" => Self::Put,
            "DELETE" => Self::Delete,
            "CONNECT" => Self::Connect,
            "OPTIONS" => Self::Options,
            "TRACE" => Self::Trace,
            "PATCH" => Self::Patch,
            _ => return None,
        })
    }
}

impl Method {
    /// A method from a token. The case is kept; methods are case-sensitive.
    ///
    /// The standard methods (`GET`, `HEAD`, `POST`, `PUT`, `DELETE`, `CONNECT`, `OPTIONS`,
    /// `TRACE`, `PATCH`) are held without an allocation.
    ///
    /// # Errors
    ///
    /// [`Error::MalformedHead`] when `s` is empty or not a token.
    ///
    /// # Examples
    ///
    /// ```
    /// assert!(pawells_core::http::Method::new("").is_err());
    /// assert_ne!(pawells_core::http::Method::new("get")?, pawells_core::http::Method::new("GET")?);
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn new(s: &str) -> Result<Self, Error> {
        if let Some(kind) = MethodKind::standard(s) {
            return Ok(Self(kind));
        }
        if is_token(s) {
            Ok(Self(MethodKind::Extension(s.to_owned())))
        } else {
            Err(Error::MalformedHead)
        }
    }

    /// The method text.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(pawells_core::http::Method::new("POST")?.as_str(), "POST");
    /// assert_eq!(pawells_core::http::Method::new("PURGE")?.as_str(), "PURGE");
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn as_str(&self) -> &str {
        match &self.0 {
            MethodKind::Get => "GET",
            MethodKind::Head => "HEAD",
            MethodKind::Post => "POST",
            MethodKind::Put => "PUT",
            MethodKind::Delete => "DELETE",
            MethodKind::Connect => "CONNECT",
            MethodKind::Options => "OPTIONS",
            MethodKind::Trace => "TRACE",
            MethodKind::Patch => "PATCH",
            MethodKind::Extension(s) => s,
        }
    }

    /// Whether this is `HEAD`.
    pub(crate) fn is_head(&self) -> bool {
        matches!(self.0, MethodKind::Head)
    }

    /// Whether this is `CONNECT`.
    pub(crate) fn is_connect(&self) -> bool {
        matches!(self.0, MethodKind::Connect)
    }
}

/// The HTTP version of a message. Only 1.0 and 1.1 are accepted.
///
/// # Examples
///
/// ```
/// use pawells_core::http::Version;
///
/// assert_eq!(Version::Http11.as_str(), "HTTP/1.1");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Version {
    /// `HTTP/1.0`.
    Http10,
    /// `HTTP/1.1`.
    Http11,
}

impl Version {
    /// The wire text, such as `HTTP/1.1`.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(pawells_core::http::Version::Http10.as_str(), "HTTP/1.0");
    /// ```
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http10 => "HTTP/1.0",
            Self::Http11 => "HTTP/1.1",
        }
    }

    fn from_minor(minor: Option<u8>) -> Result<Self, Error> {
        match minor {
            Some(0) => Ok(Self::Http10),
            Some(1) => Ok(Self::Http11),
            _ => Err(Error::MalformedHead),
        }
    }
}

/// A parsed or constructed request head.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Limits, RequestHead};
///
/// let wire = b"GET /a?b=1 HTTP/1.1\r\nHost: example.test\r\n\r\nTAIL";
/// let (head, used) = RequestHead::parse(wire, &Limits::default())?.expect("complete");
/// assert_eq!(head.method().as_str(), "GET");
/// assert_eq!(head.target(), "/a?b=1");
/// assert_eq!(head.headers().get("host"), Some("example.test"));
/// assert_eq!(&wire[used..], b"TAIL");
///
/// let mut out = Vec::new();
/// head.encode(&mut out);
/// assert_eq!(out, &wire[..used]);
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
///
/// `Debug` shows the target without its query: a query may carry a credential, so only the part
/// before the first `?` is printed, followed by `?<redacted>` when a query is present.
#[derive(Clone, PartialEq, Eq)]
pub struct RequestHead {
    method: Method,
    target: String,
    version: Version,
    headers: HeaderMap,
}

impl core::fmt::Debug for RequestHead {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (path, query) = match self.target.split_once('?') {
            Some((path, _)) => (path, "?<redacted>"),
            None => (self.target.as_str(), ""),
        };
        f.debug_struct("RequestHead")
            .field("method", &self.method)
            .field("target", &format_args!("{path}{query}"))
            .field("version", &self.version)
            .field("headers", &self.headers)
            .finish()
    }
}

/// A parsed or constructed response head.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Limits, ResponseHead};
///
/// let wire = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
/// let (head, used) = ResponseHead::parse(wire, &Limits::default())?.expect("complete");
/// assert_eq!(head.status(), 404);
/// assert_eq!(head.reason(), "Not Found");
/// assert_eq!(used, wire.len());
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseHead {
    version: Version,
    status: u16,
    reason: String,
    headers: HeaderMap,
}

/// Whether `t` is a non-empty run of visible ASCII (`0x21..=0x7E`).
fn valid_target(t: &str) -> bool {
    !t.is_empty() && t.bytes().all(|b| (0x21..=0x7E).contains(&b))
}

fn valid_reason(r: &str) -> bool {
    is_field_value(r)
}

impl RequestHead {
    /// Builds a request head.
    ///
    /// # Errors
    ///
    /// [`Error::MalformedHead`] when `target` is empty or contains a byte outside visible ASCII
    /// (`0x21..=0x7E`): a space, a control byte or a non-ASCII character.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{HeaderMap, Method, RequestHead, Version};
    ///
    /// let head = RequestHead::new(Method::new("GET")?, "/", Version::Http11, HeaderMap::new())?;
    /// assert_eq!(head.target(), "/");
    /// assert!(RequestHead::new(Method::new("GET")?, "/a b", Version::Http11, HeaderMap::new()).is_err());
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn new(
        method: Method,
        target: &str,
        version: Version,
        headers: HeaderMap,
    ) -> Result<Self, Error> {
        if !valid_target(target) {
            return Err(Error::MalformedHead);
        }
        Ok(Self {
            method,
            target: target.to_owned(),
            version,
            headers,
        })
    }

    /// The method.
    ///
    /// # Examples
    ///
    /// See [`RequestHead`].
    pub fn method(&self) -> &Method {
        &self.method
    }

    /// The request target as sent.
    ///
    /// The target is raw: it is visible ASCII (`0x21..=0x7E`), but its form (origin, absolute,
    /// authority or asterisk) is not checked and it is not percent-decoded or normalized. The
    /// caller validates the form it accepts before routing on it.
    ///
    /// # Examples
    ///
    /// See [`RequestHead`].
    pub fn target(&self) -> &str {
        &self.target
    }

    /// The HTTP version.
    ///
    /// # Examples
    ///
    /// See [`RequestHead`].
    pub fn version(&self) -> Version {
        self.version
    }

    /// The header fields.
    ///
    /// # Examples
    ///
    /// See [`RequestHead`].
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// Parses a head from the start of `buf`.
    ///
    /// Returns `Ok(None)` when `buf` does not yet hold a complete head, and
    /// `Ok(Some((head, used)))` with the number of head bytes consumed otherwise. Leading blank
    /// lines, bare LF, bare CR and obsolete line folds are rejected. Header values must be UTF-8
    /// and the target visible ASCII. An HTTP/1.1 request must have exactly one `Host` field and
    /// an HTTP/1.0 request at most one (RFC 9112 section 3.2); the value is not checked.
    ///
    /// Every call scans `buf` from its first byte, so calling `parse` again after each read
    /// costs time quadratic in the head size. It suits a buffer that already holds the whole
    /// head; for input that arrives in pieces use [`RequestDecoder`](crate::http::RequestDecoder),
    /// which is the incremental API and scans each byte once.
    ///
    /// # Errors
    ///
    /// [`Error::HeadTooLarge`], [`Error::TooManyHeaders`], [`Error::MalformedHead`] or
    /// [`Error::MalformedHeader`]; [`Error::InvalidHost`] for an HTTP/1.1 request without a
    /// `Host` field or any request with more than one (names compare ASCII
    /// case-insensitively). An error does not depend on how the input is split.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, Limits, RequestHead};
    ///
    /// assert!(RequestHead::parse(b"GET / HTTP/1.1\r\nHo", &Limits::default())?.is_none());
    /// assert_eq!(
    ///     RequestHead::parse(b"GET / HTTP/1.1\r\n\r\n", &Limits::default()),
    ///     Err(Error::InvalidHost)
    /// );
    /// assert!(RequestHead::parse(b"GET / HTTP/1.0\r\n\r\n", &Limits::default())?.is_some());
    /// # Ok::<(), Error>(())
    /// ```
    pub fn parse(buf: &[u8], limits: &Limits) -> Result<Option<(Self, usize)>, Error> {
        match locate_head(buf, limits)? {
            Some(end) => Ok(Some((
                Self::parse_complete(buf.get(..end).unwrap_or(&[]), limits)?,
                end,
            ))),
            None => Ok(None),
        }
    }

    /// Parses `head`, which must be exactly one head ending in the blank line.
    pub(crate) fn parse_complete(head: &[u8], limits: &Limits) -> Result<Self, Error> {
        let n = header_count(head, limits)?;
        let mut stack = [httparse::EMPTY_HEADER; STACK_HEADERS];
        let mut heap = Vec::new();
        let storage = header_storage(&mut stack, &mut heap, n);
        let mut req = httparse::Request::new(storage);
        match req.parse(head) {
            Ok(httparse::Status::Complete(used)) if used == head.len() => {}
            Ok(_) => return Err(Error::MalformedHead),
            Err(e) => return Err(map_httparse(e)),
        }
        let method = Method::new(req.method.ok_or(Error::MalformedHead)?)?;
        let target = req.path.ok_or(Error::MalformedHead)?;
        if !valid_target(target) {
            return Err(Error::MalformedHead);
        }
        let version = Version::from_minor(req.version)?;
        let headers = collect_headers(req.headers)?;
        check_host(&headers, version)?;
        Ok(Self {
            method,
            target: target.to_owned(),
            version,
            headers,
        })
    }

    /// Appends the wire form (request line, fields, blank line) to `out`.
    ///
    /// The head is written as held: no `Host`, `Content-Length` or `Transfer-Encoding` field is
    /// added or checked. Use [`try_encode`](Self::try_encode) to apply the framing guards of the
    /// decoder first.
    ///
    /// # Examples
    ///
    /// See [`RequestHead`].
    pub fn encode(&self, out: &mut Vec<u8>) {
        let method = self.method.as_str();
        let version = self.version.as_str();
        out.reserve(
            method.len()
                + 1
                + self.target.len()
                + 1
                + version.len()
                + 2
                + self.headers.encoded_len()
                + 2,
        );
        out.extend_from_slice(method.as_bytes());
        out.push(b' ');
        out.extend_from_slice(self.target.as_bytes());
        out.push(b' ');
        out.extend_from_slice(self.version.as_str().as_bytes());
        out.extend_from_slice(b"\r\n");
        self.headers.encode_fields(out);
        out.extend_from_slice(b"\r\n");
    }

    /// Checks the framing fields with the decoder's request-smuggling guards, then appends the
    /// wire form like [`encode`](Self::encode).
    ///
    /// # Errors
    ///
    /// [`Error::SmugglingConflict`] for the framing that [`BodyKind::for_request`] rejects: both
    /// `Content-Length` and `Transfer-Encoding`, a repeated or non-numeric `Content-Length`, a
    /// repeated `Transfer-Encoding`, one other than exactly `chunked`, or `Transfer-Encoding` on
    /// HTTP/1.0; [`Error::BodyTooLarge`] for a `Content-Length` too large for `u64`. No body
    /// limit applies. Nothing is written on error.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, HeaderMap, Method, RequestHead, Version};
    ///
    /// let mut headers = HeaderMap::new();
    /// headers.append("Content-Length", "3")?;
    /// headers.append("Transfer-Encoding", "chunked")?;
    /// let head = RequestHead::new(Method::new("POST")?, "/", Version::Http11, headers)?;
    /// let mut out = Vec::new();
    /// assert_eq!(head.try_encode(&mut out), Err(Error::SmugglingConflict));
    /// assert!(out.is_empty());
    /// # Ok::<(), Error>(())
    /// ```
    ///
    /// [`BodyKind::for_request`]: crate::http::BodyKind::for_request
    pub fn try_encode(&self, out: &mut Vec<u8>) -> Result<(), Error> {
        check_framing(&self.headers, self.version)?;
        self.encode(out);
        Ok(())
    }
}

impl ResponseHead {
    /// Builds a response head.
    ///
    /// # Errors
    ///
    /// [`Error::MalformedHead`] when `status` is outside `100..=599` or `reason` contains a
    /// control byte other than HT.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{HeaderMap, ResponseHead, Version};
    ///
    /// let head = ResponseHead::new(Version::Http11, 200, "OK", HeaderMap::new())?;
    /// assert_eq!(head.status(), 200);
    /// assert!(ResponseHead::new(Version::Http11, 99, "", HeaderMap::new()).is_err());
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn new(
        version: Version,
        status: u16,
        reason: &str,
        headers: HeaderMap,
    ) -> Result<Self, Error> {
        if !(100..=599).contains(&status) || !valid_reason(reason) {
            return Err(Error::MalformedHead);
        }
        Ok(Self {
            version,
            status,
            reason: reason.to_owned(),
            headers,
        })
    }

    /// The HTTP version.
    ///
    /// # Examples
    ///
    /// See [`ResponseHead`].
    pub fn version(&self) -> Version {
        self.version
    }

    /// The status code.
    ///
    /// # Examples
    ///
    /// See [`ResponseHead`].
    pub fn status(&self) -> u16 {
        self.status
    }

    /// The reason phrase, possibly empty.
    ///
    /// # Examples
    ///
    /// See [`ResponseHead`].
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// The header fields.
    ///
    /// # Examples
    ///
    /// See [`ResponseHead`].
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// Parses a head from the start of `buf`, with the same contract as
    /// [`RequestHead::parse`].
    ///
    /// # Errors
    ///
    /// The same as [`RequestHead::parse`]; a status outside `100..=599` is
    /// [`Error::MalformedHead`].
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Limits, ResponseHead};
    ///
    /// assert!(ResponseHead::parse(b"HTTP/1.1 200", &Limits::default())?.is_none());
    /// assert!(ResponseHead::parse(b"HTTP/2 200 OK\r\n\r\n", &Limits::default()).is_err());
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn parse(buf: &[u8], limits: &Limits) -> Result<Option<(Self, usize)>, Error> {
        match locate_head(buf, limits)? {
            Some(end) => Ok(Some((
                Self::parse_complete(buf.get(..end).unwrap_or(&[]), limits)?,
                end,
            ))),
            None => Ok(None),
        }
    }

    /// Parses `head`, which must be exactly one head ending in the blank line.
    pub(crate) fn parse_complete(head: &[u8], limits: &Limits) -> Result<Self, Error> {
        let n = header_count(head, limits)?;
        let mut stack = [httparse::EMPTY_HEADER; STACK_HEADERS];
        let mut heap = Vec::new();
        let storage = header_storage(&mut stack, &mut heap, n);
        let mut res = httparse::Response::new(storage);
        match res.parse(head) {
            Ok(httparse::Status::Complete(used)) if used == head.len() => {}
            Ok(_) => return Err(Error::MalformedHead),
            Err(e) => return Err(map_httparse(e)),
        }
        let version = Version::from_minor(res.version)?;
        let status = res.code.ok_or(Error::MalformedHead)?;
        let reason = res.reason.unwrap_or("");
        let headers = collect_headers(res.headers)?;
        Self::new(version, status, reason, headers)
    }

    /// Appends the wire form (status line, fields, blank line) to `out`.
    ///
    /// The head is written as held; use [`try_encode`](Self::try_encode) to apply the framing
    /// guards of the decoder first.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{HeaderMap, ResponseHead, Version};
    ///
    /// let head = ResponseHead::new(Version::Http11, 204, "No Content", HeaderMap::new())?;
    /// let mut out = Vec::new();
    /// head.encode(&mut out);
    /// assert_eq!(out, b"HTTP/1.1 204 No Content\r\n\r\n");
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn encode(&self, out: &mut Vec<u8>) {
        let version = self.version.as_str();
        out.reserve(
            version.len() + 1 + 3 + 1 + self.reason.len() + 2 + self.headers.encoded_len() + 2,
        );
        out.extend_from_slice(version.as_bytes());
        out.push(b' ');
        push_status(self.status, out);
        out.push(b' ');
        out.extend_from_slice(self.reason.as_bytes());
        out.extend_from_slice(b"\r\n");
        self.headers.encode_fields(out);
        out.extend_from_slice(b"\r\n");
    }

    /// Checks the framing fields with the decoder's request-smuggling guards, then appends the
    /// wire form like [`encode`](Self::encode).
    ///
    /// # Errors
    ///
    /// The same as [`RequestHead::try_encode`]. Nothing is written on error.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, HeaderMap, ResponseHead, Version};
    ///
    /// let mut headers = HeaderMap::new();
    /// headers.append("Transfer-Encoding", "gzip")?;
    /// let head = ResponseHead::new(Version::Http11, 200, "OK", headers)?;
    /// assert_eq!(head.try_encode(&mut Vec::new()), Err(Error::SmugglingConflict));
    /// # Ok::<(), Error>(())
    /// ```
    pub fn try_encode(&self, out: &mut Vec<u8>) -> Result<(), Error> {
        check_framing(&self.headers, self.version)?;
        self.encode(out);
        Ok(())
    }
}

fn map_httparse(e: httparse::Error) -> Error {
    match e {
        httparse::Error::HeaderName | httparse::Error::HeaderValue => Error::MalformedHeader,
        httparse::Error::TooManyHeaders => Error::TooManyHeaders,
        _ => Error::MalformedHead,
    }
}

/// Header slots kept on the stack for one `httparse` call; a head with more fields (only
/// possible when `Limits::max_headers` is raised above it) uses a heap vector.
const STACK_HEADERS: usize = 64;

/// The `httparse` header storage for `n` fields: a prefix of `stack` when it fits, else `heap`
/// grown to `n` slots.
fn header_storage<'s, 'b>(
    stack: &'s mut [httparse::Header<'b>; STACK_HEADERS],
    heap: &'s mut Vec<httparse::Header<'b>>,
    n: usize,
) -> &'s mut [httparse::Header<'b>] {
    if n <= STACK_HEADERS {
        stack.get_mut(..n).unwrap_or(&mut [])
    } else {
        heap.resize(n, httparse::EMPTY_HEADER);
        heap.as_mut_slice()
    }
}

/// RFC 9112 section 3.2: an HTTP/1.1 request has exactly one `Host` field, any request at most
/// one.
fn check_host(headers: &HeaderMap, version: Version) -> Result<(), Error> {
    let mut hosts = headers.get_all("host");
    match (hosts.next(), hosts.next(), version) {
        (Some(_), Some(_), _) | (None, _, Version::Http11) => Err(Error::InvalidHost),
        _ => Ok(()),
    }
}

/// Appends a status code in `100..=599` as three decimal digits, without a temporary string.
fn push_status(status: u16, out: &mut Vec<u8>) {
    for div in [100u16, 10, 1] {
        // `status / div % 10` is a single decimal digit, so the narrowing cannot truncate.
        out.push(b'0' + (status / div % 10) as u8);
    }
}

fn collect_headers(parsed: &[httparse::Header<'_>]) -> Result<HeaderMap, Error> {
    let mut map = HeaderMap::with_capacity(parsed.len());
    for h in parsed {
        let value = core::str::from_utf8(h.value).map_err(|_| Error::MalformedHeader)?;
        map.append(h.name, value)?;
    }
    Ok(map)
}

/// `\r\n\r\n` as a big-endian `u32`, compared against a rolling window of the last four bytes.
pub(crate) const CRLF_CRLF: u32 = u32::from_be_bytes(*b"\r\n\r\n");

/// The last (up to) four bytes of `buf` as a big-endian rolling window; missing bytes are zero,
/// which never completes [`CRLF_CRLF`].
pub(crate) fn last_four(buf: &[u8]) -> u32 {
    buf.get(buf.len().saturating_sub(4)..)
        .unwrap_or(&[])
        .iter()
        .fold(0, |w, &b| (w << 8) | u32::from(b))
}

/// The number of bytes of `input` that complete the first `\r\n\r\n` of `prev` followed by
/// `input`, or `None` when `input` does not complete one. `prev` must not hold one already.
pub(crate) fn find_head_end(prev: &[u8], input: &[u8]) -> Option<usize> {
    let mut window = last_four(prev);
    for (i, &b) in input.iter().enumerate() {
        window = (window << 8) | u32::from(b);
        if window == CRLF_CRLF {
            return Some(i + 1);
        }
    }
    None
}

/// Scans `buf` (from `from`, re-checking a little before it) for the end of a head.
///
/// Returns the head length including the final CRLF CRLF, or `None` when the terminator has not
/// arrived. Rejects a leading CR, bare LF, bare CR and obsolete line folds as soon as the bytes
/// that decide them are present.
pub(crate) fn scan_head(buf: &[u8], from: usize) -> Result<Option<usize>, Error> {
    if buf.first() == Some(&b'\r') {
        return Err(Error::MalformedHead);
    }
    let mut i = from.saturating_sub(3);
    while let Some(&b) = buf.get(i) {
        match b {
            b'\n' => {
                if i.checked_sub(1).and_then(|p| buf.get(p)) != Some(&b'\r') {
                    return Err(Error::MalformedHead);
                }
                if i >= 3 && buf.get(i - 3..=i) == Some(&b"\r\n\r\n"[..]) {
                    return Ok(Some(i + 1));
                }
                if matches!(buf.get(i + 1), Some(b' ' | b'\t')) {
                    return Err(Error::MalformedHeader);
                }
            }
            b'\r' => {
                if let Some(&next) = buf.get(i + 1)
                    && next != b'\n'
                {
                    return Err(Error::MalformedHead);
                }
            }
            _ => {}
        }
        i += 1;
    }
    Ok(None)
}

/// Finds the end of the head within `buf` under `limits`, or `None` when more input is needed.
fn locate_head(buf: &[u8], limits: &Limits) -> Result<Option<usize>, Error> {
    let window = buf
        .get(..buf.len().min(limits.max_head_bytes))
        .unwrap_or(&[]);
    match scan_head(window, 0)? {
        Some(end) => Ok(Some(end)),
        None if buf.len() >= limits.max_head_bytes => Err(Error::HeadTooLarge),
        None => Ok(None),
    }
}

/// Counts header lines in a complete head and enforces `max_headers`.
fn header_count(head: &[u8], limits: &Limits) -> Result<usize, Error> {
    let lines = head.iter().filter(|&&b| b == b'\n').count();
    let n = lines.saturating_sub(2);
    if n > limits.max_headers {
        Err(Error::TooManyHeaders)
    } else {
        Ok(n)
    }
}
