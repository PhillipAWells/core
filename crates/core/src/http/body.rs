//! Body framing, incremental body decoding and body encoding.

use super::error::Error;
use super::head::{CRLF_CRLF, Method, RequestHead, ResponseHead, Version, last_four};
use super::headers::HeaderMap;
use super::limits::Limits;

/// How the body of a message is delimited.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{BodyKind, Limits, RequestHead};
///
/// let wire = b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 5\r\n\r\n";
/// let (head, _) = RequestHead::parse(wire, &Limits::default())?.expect("complete");
/// assert_eq!(BodyKind::for_request(&head, &Limits::default())?, BodyKind::Length(5));
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BodyKind {
    /// No body.
    None,
    /// Exactly this many bytes (`Content-Length`).
    Length(u64),
    /// `Transfer-Encoding: chunked`.
    Chunked,
    /// A response body that runs until the connection closes.
    UntilClose,
}

enum Framing {
    Length(u64),
    Chunked,
}

/// Reads the framing headers, applying the request-smuggling guards.
///
/// One pass over the fields collects the first value and the count of each framing field; the
/// checks then run in a fixed order, so the error does not depend on the field order.
fn framing(
    headers: &HeaderMap,
    version: Version,
    limits: &Limits,
) -> Result<Option<Framing>, Error> {
    let (mut first_te, mut te_count) = (None, 0u32);
    let (mut first_cl, mut cl_count) = (None, 0u32);
    for (name, value) in headers.iter() {
        if name.eq_ignore_ascii_case("transfer-encoding") {
            first_te = first_te.or(Some(value));
            te_count = te_count.saturating_add(1);
        } else if name.eq_ignore_ascii_case("content-length") {
            first_cl = first_cl.or(Some(value));
            cl_count = cl_count.saturating_add(1);
        }
    }
    if first_te.is_some() && first_cl.is_some() {
        return Err(Error::SmugglingConflict);
    }
    if let Some(value) = first_te {
        if te_count > 1 || !value.eq_ignore_ascii_case("chunked") || version == Version::Http10 {
            return Err(Error::SmugglingConflict);
        }
        return Ok(Some(Framing::Chunked));
    }
    if let Some(value) = first_cl {
        if cl_count > 1 {
            return Err(Error::SmugglingConflict);
        }
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::SmugglingConflict);
        }
        let n: u64 = value.parse().map_err(|_| Error::BodyTooLarge)?;
        if n > limits.max_body_bytes {
            return Err(Error::BodyTooLarge);
        }
        return Ok(Some(Framing::Length(n)));
    }
    Ok(None)
}

/// Applies the framing guards to an outgoing head, without a body limit.
pub(crate) fn check_framing(headers: &HeaderMap, version: Version) -> Result<(), Error> {
    let unbounded = Limits::new().with_max_body_bytes(u64::MAX);
    framing(headers, version, &unbounded).map(|_| ())
}

/// Fields that must not appear in a trailer section (RFC 9110 section 6.5.1, RFC 7230 section
/// 4.1.2), apart from `Content-Length` and `Transfer-Encoding`, which are smuggling conflicts.
const FORBIDDEN_TRAILERS: &[&str] = &[
    "host",
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "content-type",
    "content-encoding",
    "content-range",
    "trailer",
    "te",
    "connection",
    "upgrade",
    "cache-control",
    "expect",
    "max-forwards",
    "pragma",
    "range",
    "age",
    "expires",
    "date",
    "location",
    "retry-after",
    "vary",
    "warning",
    "www-authenticate",
    "proxy-authenticate",
];

/// Rejects a trailer section with a field that must not be a trailer. Framing fields are
/// checked first, so they are smuggling conflicts wherever they appear in the section.
fn check_trailers(trailers: &HeaderMap) -> Result<(), Error> {
    if trailers.contains("content-length") || trailers.contains("transfer-encoding") {
        return Err(Error::SmugglingConflict);
    }
    if trailers.iter().any(|(name, _)| {
        FORBIDDEN_TRAILERS
            .iter()
            .any(|f| f.eq_ignore_ascii_case(name))
    }) {
        return Err(Error::ForbiddenTrailer);
    }
    Ok(())
}

impl BodyKind {
    /// The body framing of a request.
    ///
    /// A request without `Content-Length` or `Transfer-Encoding` has no body.
    ///
    /// # Errors
    ///
    /// [`Error::SmugglingConflict`] for both `Content-Length` and `Transfer-Encoding`, a
    /// repeated `Content-Length` (even with equal values), a `Content-Length` that is not plain
    /// digits, a repeated `Transfer-Encoding`, a `Transfer-Encoding` other than exactly
    /// `chunked`, or `Transfer-Encoding` on an HTTP/1.0 message;
    /// [`Error::BodyTooLarge`] when the declared length exceeds `limits.max_body_bytes`.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{BodyKind, Error, Limits, RequestHead};
    ///
    /// let wire = b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n";
    /// let (head, _) = RequestHead::parse(wire, &Limits::default())?.expect("complete");
    /// assert_eq!(
    ///     BodyKind::for_request(&head, &Limits::default()),
    ///     Err(Error::SmugglingConflict)
    /// );
    /// # Ok::<(), Error>(())
    /// ```
    pub fn for_request(head: &RequestHead, limits: &Limits) -> Result<Self, Error> {
        Ok(match framing(head.headers(), head.version(), limits)? {
            Some(Framing::Length(0)) | None => Self::None,
            Some(Framing::Length(n)) => Self::Length(n),
            Some(Framing::Chunked) => Self::Chunked,
        })
    }

    /// The body framing of a response to a request with method `request_method`.
    ///
    /// No body for a response to `HEAD`, for `1xx`, `204` and `304`, and for a `2xx` response
    /// to `CONNECT`. Otherwise `Content-Length` or chunked framing applies, and a response with
    /// neither runs until the connection closes.
    ///
    /// The `Content-Length` of a response without a body describes the representation it would
    /// have had (RFC 9112 section 6.3), so it is not held against `limits.max_body_bytes`. The
    /// smuggling guards still apply to every response.
    ///
    /// # Errors
    ///
    /// The same as [`BodyKind::for_request`], except that [`Error::BodyTooLarge`] for a declared
    /// length over `limits.max_body_bytes` is returned only for a response that has a body. A
    /// `Content-Length` too large for `u64` is [`Error::BodyTooLarge`] for every response.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{BodyKind, Limits, Method, ResponseHead};
    ///
    /// let wire = b"HTTP/1.1 200 OK\r\n\r\n";
    /// let limits = Limits::default();
    /// let (head, _) = ResponseHead::parse(wire, &limits)?.expect("complete");
    /// assert_eq!(BodyKind::for_response(&Method::new("GET")?, &head, &limits)?, BodyKind::UntilClose);
    /// assert_eq!(BodyKind::for_response(&Method::new("HEAD")?, &head, &limits)?, BodyKind::None);
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn for_response(
        request_method: &Method,
        head: &ResponseHead,
        limits: &Limits,
    ) -> Result<Self, Error> {
        let status = head.status();
        if request_method.is_head()
            || status < 200
            || status == 204
            || status == 304
            || (request_method.is_connect() && status < 300)
        {
            // No body: keep the smuggling guards, skip the body limit.
            check_framing(head.headers(), head.version())?;
            return Ok(Self::None);
        }
        Ok(match framing(head.headers(), head.version(), limits)? {
            Some(Framing::Length(0)) => Self::None,
            Some(Framing::Length(n)) => Self::Length(n),
            Some(Framing::Chunked) => Self::Chunked,
            None => Self::UntilClose,
        })
    }
}

/// An event produced by [`BodyDecoder::decode`].
///
/// # Examples
///
/// ```
/// use pawells_core::http::{BodyDecoder, BodyEvent, BodyKind, Limits};
///
/// let mut dec = BodyDecoder::new(BodyKind::Length(2), &Limits::default())?;
/// let (used, event) = dec.decode(b"hi!")?;
/// assert_eq!((used, event), (2, BodyEvent::Data(b"hi")));
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BodyEvent<'a> {
    /// A run of body bytes (borrowed from the input, never copied).
    Data(&'a [u8]),
    /// The non-empty trailer section of a chunked body, before [`BodyEvent::End`]. Keep it
    /// apart from the head's fields; never merge trailers into them.
    Trailers(HeaderMap),
    /// The body is complete. Repeated on every later call.
    End,
    /// No event is available until more input arrives.
    NeedMore,
}

/// `Debug` of [`State`] shows the length of a buffered trailer section, never its bytes.
#[derive(Clone)]
enum State {
    Length(u64),
    UntilClose,
    ChunkSize { digits: u8, size: u64 },
    ChunkSizeLf { size: u64 },
    ChunkData(u64),
    ChunkDataCr,
    ChunkDataLf,
    Trailers(Vec<u8>),
    Done,
    Failed(Error),
}

impl core::fmt::Debug for State {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Length(n) => f.debug_tuple("Length").field(n).finish(),
            Self::UntilClose => f.write_str("UntilClose"),
            Self::ChunkSize { digits, size } => f
                .debug_struct("ChunkSize")
                .field("digits", digits)
                .field("size", size)
                .finish(),
            Self::ChunkSizeLf { size } => {
                f.debug_struct("ChunkSizeLf").field("size", size).finish()
            }
            Self::ChunkData(n) => f.debug_tuple("ChunkData").field(n).finish(),
            Self::ChunkDataCr => f.write_str("ChunkDataCr"),
            Self::ChunkDataLf => f.write_str("ChunkDataLf"),
            Self::Trailers(buf) => f
                .debug_struct("Trailers")
                .field("buffered", &buf.len())
                .finish(),
            Self::Done => f.write_str("Done"),
            Self::Failed(e) => f.debug_tuple("Failed").field(e).finish(),
        }
    }
}

/// An incremental body decoder.
///
/// The caller feeds bytes to [`decode`](Self::decode), advances by the consumed count and acts
/// on the event. The concatenation of `Data` events, the trailers and the end are the same for
/// any split of the input; only the size of individual `Data` runs differs.
///
/// A decoder buffers at most `Limits::max_head_bytes` (a trailer section) and nothing else.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{BodyDecoder, BodyEvent, BodyKind, Limits};
///
/// let wire = b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n";
/// let mut dec = BodyDecoder::new(BodyKind::Chunked, &Limits::default())?;
/// let (mut pos, mut body) = (0, Vec::new());
/// loop {
///     let (used, event) = dec.decode(&wire[pos..])?;
///     pos += used;
///     match event {
///         BodyEvent::Data(d) => body.extend_from_slice(d),
///         BodyEvent::End => break,
///         BodyEvent::NeedMore => unreachable!("all input is present"),
///         _ => {}
///     }
/// }
/// assert_eq!(body, b"abcde");
/// assert_eq!(pos, wire.len());
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct BodyDecoder {
    state: State,
    limits: Limits,
    total: u64,
}

impl BodyDecoder {
    /// A decoder for a body framed as `kind`.
    ///
    /// # Errors
    ///
    /// [`Error::BodyTooLarge`] when `kind` is `Length(n)` with `n > limits.max_body_bytes`.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{BodyDecoder, BodyKind, Error, Limits};
    ///
    /// let limits = Limits::new().with_max_body_bytes(4);
    /// assert_eq!(BodyDecoder::new(BodyKind::Length(5), &limits).unwrap_err(), Error::BodyTooLarge);
    /// ```
    pub fn new(kind: BodyKind, limits: &Limits) -> Result<Self, Error> {
        let state = match kind {
            BodyKind::None => State::Done,
            BodyKind::Length(n) if n > limits.max_body_bytes => return Err(Error::BodyTooLarge),
            BodyKind::Length(0) => State::Done,
            BodyKind::Length(n) => State::Length(n),
            BodyKind::Chunked => State::ChunkSize { digits: 0, size: 0 },
            BodyKind::UntilClose => State::UntilClose,
        };
        Ok(Self {
            state,
            limits: *limits,
            total: 0,
        })
    }

    /// Consumes input and returns how many bytes were used and the next event.
    ///
    /// Call again with the remaining input after `Data` or `Trailers`; on `NeedMore` the input
    /// is exhausted (all of it was consumed) and more must be supplied. After `End`, the bytes
    /// that were not consumed belong to the next message.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidChunk`] for bad chunk framing (including chunk extensions, which this
    /// codec does not accept), [`Error::BodyTooLarge`] over the body limit,
    /// [`Error::HeadTooLarge`] or [`Error::TooManyHeaders`] for an oversize trailer section,
    /// [`Error::MalformedHeader`] for an invalid trailer, [`Error::SmugglingConflict`] for a
    /// `Content-Length` or `Transfer-Encoding` trailer and [`Error::ForbiddenTrailer`] for
    /// another field that must not be a trailer (such as `Host`, `Authorization` or
    /// `Connection`). After an error the decoder returns the same error forever.
    ///
    /// Trailers are reported separately and must never be merged into the head's fields.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{BodyDecoder, BodyKind, Error, Limits};
    ///
    /// let mut dec = BodyDecoder::new(BodyKind::Chunked, &Limits::default())?;
    /// assert_eq!(dec.decode(b"zz\r\n").unwrap_err(), Error::InvalidChunk);
    /// # Ok::<(), Error>(())
    /// ```
    pub fn decode<'a>(&mut self, input: &'a [u8]) -> Result<(usize, BodyEvent<'a>), Error> {
        let mut pos = 0usize;
        loop {
            match self.step(input, &mut pos) {
                Ok(Some(event)) => return Ok((pos, event)),
                Ok(None) => {}
                Err(e) => {
                    self.state = State::Failed(e);
                    return Err(e);
                }
            }
        }
    }

    /// Declares that the input ended.
    ///
    /// # Errors
    ///
    /// [`Error::Incomplete`] when the body is not complete (an `UntilClose` body is complete),
    /// or the error the decoder failed with.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{BodyDecoder, BodyKind, Error, Limits};
    ///
    /// let dec = BodyDecoder::new(BodyKind::Length(3), &Limits::default())?;
    /// assert_eq!(dec.finish(), Err(Error::Incomplete));
    /// assert!(BodyDecoder::new(BodyKind::UntilClose, &Limits::default())?.finish().is_ok());
    /// # Ok::<(), Error>(())
    /// ```
    pub fn finish(&self) -> Result<(), Error> {
        match &self.state {
            State::Done | State::UntilClose => Ok(()),
            State::Failed(e) => Err(*e),
            _ => Err(Error::Incomplete),
        }
    }

    /// Whether the body is complete.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{BodyDecoder, BodyKind, Limits};
    ///
    /// assert!(BodyDecoder::new(BodyKind::None, &Limits::default())?.is_done());
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn is_done(&self) -> bool {
        matches!(self.state, State::Done)
    }

    /// Runs one state transition. `Ok(None)` means "keep going".
    fn step<'a>(
        &mut self,
        input: &'a [u8],
        pos: &mut usize,
    ) -> Result<Option<BodyEvent<'a>>, Error> {
        let rest = input.get(*pos..).unwrap_or(&[]);
        match &mut self.state {
            State::Done => Ok(Some(BodyEvent::End)),
            State::Failed(e) => Err(*e),
            State::Length(remaining) => {
                if rest.is_empty() {
                    return Ok(Some(BodyEvent::NeedMore));
                }
                let take = usize::try_from(*remaining)
                    .unwrap_or(usize::MAX)
                    .min(rest.len());
                let data = rest.get(..take).unwrap_or(&[]);
                *remaining -= take as u64;
                *pos += take;
                if *remaining == 0 {
                    // Report the data now; the next call reports End.
                    self.state = State::Done;
                }
                Ok(Some(BodyEvent::Data(data)))
            }
            State::UntilClose => {
                if rest.is_empty() {
                    return Ok(Some(BodyEvent::NeedMore));
                }
                // Yield what fits, then fail on the first byte past the limit, so the data
                // reported before the error does not depend on how the input is split.
                let room = self.limits.max_body_bytes.saturating_sub(self.total);
                let take = usize::try_from(room).unwrap_or(usize::MAX).min(rest.len());
                if take == 0 {
                    return Err(Error::BodyTooLarge);
                }
                let data = rest.get(..take).unwrap_or(&[]);
                self.total += take as u64;
                *pos += take;
                Ok(Some(BodyEvent::Data(data)))
            }
            State::ChunkData(remaining) => {
                if rest.is_empty() {
                    return Ok(Some(BodyEvent::NeedMore));
                }
                let take = usize::try_from(*remaining)
                    .unwrap_or(usize::MAX)
                    .min(rest.len());
                let data = rest.get(..take).unwrap_or(&[]);
                *remaining -= take as u64;
                *pos += take;
                if *remaining == 0 {
                    self.state = State::ChunkDataCr;
                }
                Ok(Some(BodyEvent::Data(data)))
            }
            State::ChunkSize { digits, size } => {
                let Some(&b) = rest.first() else {
                    return Ok(Some(BodyEvent::NeedMore));
                };
                *pos += 1;
                if let Some(d) = hex_value(b) {
                    if *digits >= 16 {
                        return Err(Error::InvalidChunk);
                    }
                    *digits += 1;
                    *size = (*size << 4) | u64::from(d);
                } else if b == b'\r' && *digits > 0 {
                    self.state = State::ChunkSizeLf { size: *size };
                } else {
                    return Err(Error::InvalidChunk);
                }
                Ok(None)
            }
            State::ChunkSizeLf { size } => {
                let Some(&b) = rest.first() else {
                    return Ok(Some(BodyEvent::NeedMore));
                };
                if b != b'\n' {
                    return Err(Error::InvalidChunk);
                }
                *pos += 1;
                let size = *size;
                if size == 0 {
                    self.state = State::Trailers(Vec::new());
                } else {
                    let total = self.total.checked_add(size).ok_or(Error::BodyTooLarge)?;
                    if total > self.limits.max_body_bytes {
                        return Err(Error::BodyTooLarge);
                    }
                    self.total = total;
                    self.state = State::ChunkData(size);
                }
                Ok(None)
            }
            State::ChunkDataCr => {
                let Some(&b) = rest.first() else {
                    return Ok(Some(BodyEvent::NeedMore));
                };
                if b != b'\r' {
                    return Err(Error::InvalidChunk);
                }
                *pos += 1;
                self.state = State::ChunkDataLf;
                Ok(None)
            }
            State::ChunkDataLf => {
                let Some(&b) = rest.first() else {
                    return Ok(Some(BodyEvent::NeedMore));
                };
                if b != b'\n' {
                    return Err(Error::InvalidChunk);
                }
                *pos += 1;
                self.state = State::ChunkSize { digits: 0, size: 0 };
                Ok(None)
            }
            State::Trailers(buf) => {
                if rest.is_empty() {
                    return Ok(Some(BodyEvent::NeedMore));
                }
                // Validate a run of bytes in one tight loop, then copy the run at once. The
                // checks per byte are those of a byte-at-a-time machine, so the result does not
                // depend on how the input is split.
                let mut prev = buf.last().copied();
                let mut window = last_four(buf);
                let mut len = buf.len();
                let mut taken = 0usize;
                let mut end = None;
                for &b in rest {
                    if len >= self.limits.max_head_bytes {
                        return Err(Error::HeadTooLarge);
                    }
                    match (prev, b) {
                        (None, b'\n') => return Err(Error::InvalidChunk),
                        (None, _) => {}
                        (Some(b'\r'), b'\n') => {}
                        (Some(b'\r'), _) | (_, b'\n') => return Err(Error::InvalidChunk),
                        (Some(b'\n'), b' ' | b'\t') => return Err(Error::MalformedHeader),
                        _ => {}
                    }
                    prev = Some(b);
                    window = (window << 8) | u32::from(b);
                    len += 1;
                    taken += 1;
                    if len == 2 && b == b'\n' {
                        // The section is exactly CRLF: no trailers.
                        end = Some(false);
                        break;
                    }
                    if window == CRLF_CRLF {
                        end = Some(true);
                        break;
                    }
                }
                buf.extend_from_slice(rest.get(..taken).unwrap_or(&[]));
                *pos += taken;
                match end {
                    None => Ok(None),
                    Some(false) => {
                        self.state = State::Done;
                        Ok(None)
                    }
                    Some(true) => {
                        let trailers = parse_trailers(buf, &self.limits)?;
                        self.state = State::Done;
                        Ok(Some(BodyEvent::Trailers(trailers)))
                    }
                }
            }
        }
    }
}

/// The number of lowercase hex digits of `n` (at least one).
fn hex_len(n: usize) -> usize {
    let bits = usize::BITS - n.leading_zeros();
    (bits as usize).div_ceil(4).max(1)
}

/// Appends `n` as lowercase hex digits without leading zeros, without a temporary string.
fn push_hex(n: usize, out: &mut Vec<u8>) {
    for i in (0..hex_len(n)).rev() {
        // A nibble is below 16, so the narrowing cannot truncate.
        let d = ((n >> (i * 4)) & 0xF) as u8;
        out.push(if d < 10 { b'0' + d } else { b'a' + d - 10 });
    }
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn parse_trailers(buf: &[u8], limits: &Limits) -> Result<HeaderMap, Error> {
    let lines = buf.iter().filter(|&&b| b == b'\n').count();
    let n = lines.saturating_sub(1);
    if n > limits.max_headers {
        return Err(Error::TooManyHeaders);
    }
    let mut storage = vec![httparse::EMPTY_HEADER; n];
    match httparse::parse_headers(buf, &mut storage) {
        Ok(httparse::Status::Complete((used, parsed))) if used == buf.len() => {
            let mut map = HeaderMap::new();
            for h in parsed {
                let value = core::str::from_utf8(h.value).map_err(|_| Error::MalformedHeader)?;
                map.append(h.name, value)?;
            }
            check_trailers(&map)?;
            Ok(map)
        }
        Ok(_) => Err(Error::MalformedHeader),
        Err(httparse::Error::TooManyHeaders) => Err(Error::TooManyHeaders),
        Err(_) => Err(Error::MalformedHeader),
    }
}

/// Encodes a chunked body.
///
/// # Examples
///
/// ```
/// use pawells_core::http::ChunkedEncoder;
///
/// let mut enc = ChunkedEncoder::new();
/// let mut out = Vec::new();
/// enc.encode_chunk(b"hello", &mut out)?;
/// enc.finish(None, &mut out)?;
/// assert_eq!(out, b"5\r\nhello\r\n0\r\n\r\n");
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct ChunkedEncoder {
    finished: bool,
}

impl ChunkedEncoder {
    /// A new encoder.
    ///
    /// # Examples
    ///
    /// See [`ChunkedEncoder`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends `data` as one chunk. Empty `data` writes nothing (a zero-size chunk would end
    /// the body).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidState`] after [`finish`](Self::finish); nothing is written.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::ChunkedEncoder;
    ///
    /// let mut out = Vec::new();
    /// ChunkedEncoder::new().encode_chunk(&[0u8; 16], &mut out)?;
    /// assert!(out.starts_with(b"10\r\n"));
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn encode_chunk(&mut self, data: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
        if self.finished {
            return Err(Error::InvalidState);
        }
        if data.is_empty() {
            return Ok(());
        }
        out.reserve(hex_len(data.len()) + 2 + data.len() + 2);
        push_hex(data.len(), out);
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(data);
        out.extend_from_slice(b"\r\n");
        Ok(())
    }

    /// Writes the last chunk and the optional trailer section.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidState`] when called twice; [`Error::SmugglingConflict`] when a trailer is
    /// `Content-Length` or `Transfer-Encoding`; [`Error::ForbiddenTrailer`] for another field
    /// the decoder rejects as a trailer (such as `Host`, `Authorization` or `Connection`).
    /// Nothing is written on error, and a rejected trailer section leaves the encoder unfinished.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{ChunkedEncoder, HeaderMap};
    ///
    /// let mut trailers = HeaderMap::new();
    /// trailers.append("X-Sum", "1")?;
    /// let mut out = Vec::new();
    /// ChunkedEncoder::new().finish(Some(&trailers), &mut out)?;
    /// assert_eq!(out, b"0\r\nX-Sum: 1\r\n\r\n");
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn finish(&mut self, trailers: Option<&HeaderMap>, out: &mut Vec<u8>) -> Result<(), Error> {
        if self.finished {
            return Err(Error::InvalidState);
        }
        if let Some(t) = trailers {
            check_trailers(t)?;
        }
        self.finished = true;
        out.reserve(3 + trailers.map_or(0, HeaderMap::encoded_len) + 2);
        out.extend_from_slice(b"0\r\n");
        if let Some(t) = trailers {
            t.encode_fields(out);
        }
        out.extend_from_slice(b"\r\n");
        Ok(())
    }
}

/// Encodes a body of a declared `Content-Length`.
///
/// # Examples
///
/// ```
/// use pawells_core::http::LengthEncoder;
///
/// let mut enc = LengthEncoder::new(5);
/// let mut out = Vec::new();
/// enc.encode(b"he", &mut out)?;
/// enc.encode(b"llo", &mut out)?;
/// enc.finish()?;
/// assert_eq!(out, b"hello");
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct LengthEncoder {
    remaining: u64,
}

impl LengthEncoder {
    /// An encoder for a body of `len` bytes.
    ///
    /// # Examples
    ///
    /// See [`LengthEncoder`].
    pub fn new(len: u64) -> Self {
        Self { remaining: len }
    }

    /// Appends `data`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidState`] when `data` exceeds the remaining declared length; nothing is
    /// written.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, LengthEncoder};
    ///
    /// let mut out = Vec::new();
    /// assert_eq!(LengthEncoder::new(1).encode(b"ab", &mut out), Err(Error::InvalidState));
    /// ```
    pub fn encode(&mut self, data: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
        let len = data.len() as u64;
        if len > self.remaining {
            return Err(Error::InvalidState);
        }
        self.remaining -= len;
        out.extend_from_slice(data);
        Ok(())
    }

    /// Checks that the whole declared length was written.
    ///
    /// # Errors
    ///
    /// [`Error::Incomplete`] when bytes are still missing.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, LengthEncoder};
    ///
    /// assert_eq!(LengthEncoder::new(1).finish(), Err(Error::Incomplete));
    /// ```
    pub fn finish(&self) -> Result<(), Error> {
        if self.remaining == 0 {
            Ok(())
        } else {
            Err(Error::Incomplete)
        }
    }
}
