//! Whole-message decoders: head, then body, one message after another.

use super::body::{BodyDecoder, BodyEvent, BodyKind};
use super::error::Error;
use super::head::{Method, RequestHead, ResponseHead, find_head_end, scan_head};
use super::headers::HeaderMap;
use super::limits::Limits;

/// An event produced by [`RequestDecoder::decode`] and [`ResponseDecoder::decode`].
///
/// `H` is the head type. For one message the events are `Head`, then zero or more `Data`, an
/// optional `Trailers`, then `End`.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Event, Limits, RequestDecoder, RequestHead};
///
/// let mut dec = RequestDecoder::new(Limits::default());
/// let (_, event) = dec.decode(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n")?;
/// assert!(matches!(event, Event::Head(_)));
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event<'a, H> {
    /// The head is complete.
    Head(H),
    /// A run of body bytes.
    Data(&'a [u8]),
    /// The non-empty trailer section of a chunked body.
    Trailers(HeaderMap),
    /// The message is complete; unconsumed input belongs to the next message.
    End,
    /// No event is available until more input arrives.
    NeedMore,
}

/// An event from a [`RequestDecoder`].
pub type RequestEvent<'a> = Event<'a, RequestHead>;
/// An event from a [`ResponseDecoder`].
pub type ResponseEvent<'a> = Event<'a, ResponseHead>;

/// What follows the body of the current message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Head,
    Upgraded,
}

/// Where a decoder is in the stream. The bytes of a head that spans calls are in
/// [`Core::head_buf`].
#[derive(Debug, Clone)]
enum State {
    Head,
    Body { body: BodyDecoder, next: Next },
    Upgraded,
    Failed(Error),
}

/// A head type a [`Core`] decodes: the request or the response side.
trait DecodeHead: Sized {
    /// What the side needs beyond the limits to frame a message.
    type Context: core::fmt::Debug + Clone;

    /// Parses one complete head and decides its body framing and what follows it.
    fn decode_head(
        head: &[u8],
        limits: &Limits,
        ctx: &Self::Context,
    ) -> Result<(Self, BodyKind, Next), Error>;
}

impl DecodeHead for RequestHead {
    type Context = ();

    fn decode_head(
        head: &[u8],
        limits: &Limits,
        _ctx: &(),
    ) -> Result<(Self, BodyKind, Next), Error> {
        let head = Self::parse_complete(head, limits)?;
        let kind = BodyKind::for_request(&head, limits)?;
        Ok((head, kind, Next::Head))
    }
}

/// The request a response decoder decodes answers.
#[derive(Debug, Clone)]
struct ResponseContext {
    method: Method,
    upgrade_requested: bool,
}

impl DecodeHead for ResponseHead {
    type Context = ResponseContext;

    fn decode_head(
        head: &[u8],
        limits: &Limits,
        ctx: &ResponseContext,
    ) -> Result<(Self, BodyKind, Next), Error> {
        let head = Self::parse_complete(head, limits)?;
        let kind = BodyKind::for_response(&ctx.method, &head, limits)?;
        let status = head.status();
        let next = if status == 101 {
            if !ctx.upgrade_requested {
                return Err(Error::UnsolicitedUpgrade);
            }
            Next::Upgraded
        } else if ctx.method.is_connect() && (200..300).contains(&status) {
            Next::Upgraded
        } else {
            Next::Head
        };
        Ok((head, kind, next))
    }
}

/// The shared state machine: head buffering, then the body decoder.
///
/// `Debug` shows the length of a buffered head, never its bytes, so a logged decoder does not
/// leak header values.
#[derive(Clone)]
struct Core<H: DecodeHead> {
    ctx: H::Context,
    limits: Limits,
    state: State,
    /// The part of a head that arrived in earlier calls. It is empty between messages and
    /// while a head is parsed in place from the input; one buffer serves every message of the
    /// connection, so its capacity is reused.
    head_buf: Vec<u8>,
}

impl<H: DecodeHead> core::fmt::Debug for Core<H> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Core")
            .field("ctx", &self.ctx)
            .field("limits", &self.limits)
            .field("state", &self.state)
            .field("buffered", &self.head_buf.len())
            .finish()
    }
}

impl<H: DecodeHead> Core<H> {
    fn new(ctx: H::Context, limits: Limits) -> Self {
        Self {
            ctx,
            limits,
            state: State::Head,
            head_buf: Vec::new(),
        }
    }

    /// Whether the decoder is between messages: waiting for a head with no byte of it buffered.
    fn between_messages(&self) -> bool {
        matches!(self.state, State::Head) && self.head_buf.is_empty()
    }

    fn decode<'a>(&mut self, input: &'a [u8]) -> Result<(usize, Event<'a, H>), Error> {
        let already_failed = matches!(self.state, State::Failed(_));
        match self.decode_inner(input) {
            Ok(v) => {
                if matches!(v.1, Event::Head(_)) {
                    super::observer::record_head();
                }
                Ok(v)
            }
            Err(e) => {
                if !already_failed {
                    super::observer::record_error(e);
                }
                self.state = State::Failed(e);
                Err(e)
            }
        }
    }

    fn decode_inner<'a>(&mut self, input: &'a [u8]) -> Result<(usize, Event<'a, H>), Error> {
        match &mut self.state {
            State::Failed(e) => Err(*e),
            State::Upgraded => Ok((0, Event::NeedMore)),
            State::Head => self.decode_head(input),
            State::Body { body, next } => {
                let (used, event) = body.decode(input)?;
                let event = match event {
                    BodyEvent::Data(d) => Event::Data(d),
                    BodyEvent::Trailers(t) => Event::Trailers(t),
                    BodyEvent::End => {
                        self.state = match next {
                            Next::Head => State::Head,
                            Next::Upgraded => State::Upgraded,
                        };
                        Event::End
                    }
                    BodyEvent::NeedMore => Event::NeedMore,
                };
                Ok((used, event))
            }
        }
    }

    /// Reads head bytes. A head that is complete within `input` is parsed in place; otherwise
    /// only the bytes up to the end of the head (or up to `max_head_bytes`) are buffered, never
    /// body bytes.
    fn decode_head<'a>(&mut self, input: &'a [u8]) -> Result<(usize, Event<'a, H>), Error> {
        let old = self.head_buf.len();
        let room = self.limits.max_head_bytes.saturating_sub(old);
        let window = input.get(..input.len().min(room)).unwrap_or(&[]);
        let ((head, kind, next), consumed) = if old == 0 {
            let Some(end) = scan_head(window, 0)? else {
                self.head_buf.extend_from_slice(window);
                return self.need_more(window.len());
            };
            let head = window.get(..end).unwrap_or(&[]);
            (H::decode_head(head, &self.limits, &self.ctx)?, end)
        } else {
            let take = find_head_end(&self.head_buf, window).unwrap_or(window.len());
            self.head_buf
                .extend_from_slice(window.get(..take).unwrap_or(&[]));
            let Some(end) = scan_head(&self.head_buf, old)? else {
                return self.need_more(take);
            };
            let head = self.head_buf.get(..end).unwrap_or(&[]);
            let parsed = H::decode_head(head, &self.limits, &self.ctx)?;
            self.head_buf.clear();
            (parsed, take)
        };
        let body = BodyDecoder::new(kind, &self.limits)?;
        self.state = State::Body { body, next };
        Ok((consumed, Event::Head(head)))
    }

    /// `NeedMore` after buffering `consumed` bytes of an unfinished head, or `HeadTooLarge`
    /// when the buffer reached the limit without the head's end.
    fn need_more<'a>(&self, consumed: usize) -> Result<(usize, Event<'a, H>), Error> {
        if self.head_buf.len() >= self.limits.max_head_bytes {
            return Err(Error::HeadTooLarge);
        }
        Ok((consumed, Event::NeedMore))
    }

    fn finish(&self) -> Result<(), Error> {
        match &self.state {
            State::Head if self.head_buf.is_empty() => Ok(()),
            State::Head => Err(Error::Incomplete),
            State::Body { body, .. } => body.finish(),
            State::Upgraded => Ok(()),
            State::Failed(e) => Err(*e),
        }
    }

    fn is_upgraded(&self) -> bool {
        matches!(self.state, State::Upgraded)
    }
}

/// Decodes a stream of requests (server side): head, body, then the next request.
///
/// After `End` the decoder expects the next request head (keep-alive and pipelining). Input is
/// fed in pieces of any size: a head that is complete within one input is parsed in place, a
/// head that spans calls is buffered up to `Limits::max_head_bytes`, and body bytes are never
/// buffered. Each `HTTP/1.1` request must carry exactly one `Host` field
/// ([`Error::InvalidHost`]). After an error the decoder returns the same error forever.
///
/// A server that accepts an `Upgrade` (such as a WebSocket handshake) or a `CONNECT` tunnel
/// must stop decoding HTTP after that request: the bytes that follow belong to the new
/// protocol. Call [`mark_upgraded`](Self::mark_upgraded) when accepting it; the decoder then
/// reports the rest of that request and its `End`, and afterwards consumes nothing and returns
/// `NeedMore`, so no tunnelled byte is parsed as a pipelined request.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Event, Limits, RequestDecoder};
///
/// let wire = b"POST /x HTTP/1.1\r\nHost: h\r\nContent-Length: 3\r\n\r\nabcGET / HTTP/1.1\r\nHost: h\r\n\r\n";
/// let mut dec = RequestDecoder::new(Limits::default());
/// let (mut pos, mut targets, mut body) = (0, Vec::new(), Vec::new());
/// while pos < wire.len() {
///     let (used, event) = dec.decode(&wire[pos..])?;
///     pos += used;
///     match event {
///         Event::Head(h) => targets.push(h.target().to_owned()),
///         Event::Data(d) => body.extend_from_slice(d),
///         _ => {}
///     }
/// }
/// assert_eq!(targets, ["/x", "/"]);
/// assert_eq!(body, b"abc");
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct RequestDecoder(Core<RequestHead>);

impl RequestDecoder {
    /// A decoder with `limits`.
    ///
    /// # Examples
    ///
    /// See [`RequestDecoder`].
    pub fn new(limits: Limits) -> Self {
        Self(Core::new((), limits))
    }

    /// Consumes input; returns the bytes used and the next event. See [`Event`].
    ///
    /// A request without a body yields `Head`, then (on the next call, even with empty input)
    /// `End`. `NeedMore` means all input was consumed, except after an upgrade
    /// ([`mark_upgraded`](Self::mark_upgraded)), where nothing is consumed.
    ///
    /// # Errors
    ///
    /// Any head or body error of the codec; see [`Error`].
    ///
    /// # Examples
    ///
    /// See [`RequestDecoder`].
    pub fn decode<'a>(&mut self, input: &'a [u8]) -> Result<(usize, RequestEvent<'a>), Error> {
        self.0.decode(input)
    }

    /// Declares that the input ended.
    ///
    /// # Errors
    ///
    /// [`Error::Incomplete`] when input ended inside a message (between messages, and after an
    /// upgrade, is fine).
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, Limits, RequestDecoder};
    ///
    /// let mut dec = RequestDecoder::new(Limits::default());
    /// assert!(dec.finish().is_ok());
    /// dec.decode(b"GET / HT")?;
    /// assert_eq!(dec.finish(), Err(Error::Incomplete));
    /// # Ok::<(), Error>(())
    /// ```
    pub fn finish(&self) -> Result<(), Error> {
        self.0.finish()
    }

    /// Hands the connection over to another protocol after the current request.
    ///
    /// Call it after the `Head` of a request the server accepts as an upgrade or tunnel. The
    /// decoder still reports that request's body (if any) and its `End`; after that every
    /// `decode` consumes nothing and returns `NeedMore`, and [`is_upgraded`](Self::is_upgraded)
    /// is true. Called between messages, it takes effect at once. Calling it again is a no-op.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidState`] when part of a following head is already buffered (those bytes
    /// were consumed as HTTP); the error a failed decoder holds. Neither changes the decoder.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Event, Limits, RequestDecoder};
    ///
    /// let wire = b"GET /ws HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\n\r\n\x81\x00";
    /// let mut dec = RequestDecoder::new(Limits::default());
    /// let (used, event) = dec.decode(wire)?;
    /// assert!(matches!(event, Event::Head(_)));
    /// dec.mark_upgraded()?;
    /// assert_eq!(dec.decode(&wire[used..])?, (0, Event::End));
    /// assert_eq!(dec.decode(&wire[used..])?, (0, Event::NeedMore));
    /// assert!(dec.is_upgraded());
    /// // `&wire[used..]` is the first frame of the new protocol, for the caller.
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn mark_upgraded(&mut self) -> Result<(), Error> {
        match &mut self.0.state {
            State::Failed(e) => Err(*e),
            State::Upgraded => Ok(()),
            State::Body { next, .. } => {
                *next = Next::Upgraded;
                Ok(())
            }
            State::Head if !self.0.head_buf.is_empty() => Err(Error::InvalidState),
            State::Head => {
                self.0.state = State::Upgraded;
                Ok(())
            }
        }
    }

    /// Whether the connection was handed over with [`mark_upgraded`](Self::mark_upgraded) and
    /// the upgrade request has ended.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Limits, RequestDecoder};
    ///
    /// let mut dec = RequestDecoder::new(Limits::default());
    /// assert!(!dec.is_upgraded());
    /// dec.mark_upgraded()?;
    /// assert!(dec.is_upgraded());
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn is_upgraded(&self) -> bool {
        self.0.is_upgraded()
    }
}

/// Decodes a stream of responses (client side) to requests of a known method.
///
/// The method decides whether a response has a body (`HEAD`, `CONNECT`). It is given to
/// [`new`](Self::new) and, for each later response on the same connection, with
/// [`set_request_method`](Self::set_request_method) between messages. Interim `1xx`
/// responses are reported as a `Head` and `End` and the decoder then expects the next head.
/// After a `2xx` response to `CONNECT`, or a `101` response when the caller declared an upgrade
/// request with [`with_upgrade_requested`](Self::with_upgrade_requested) or, per message,
/// [`set_upgrade_requested`](Self::set_upgrade_requested), the decoder is
/// upgraded: it returns `NeedMore` without consuming, and the caller owns the remaining bytes.
/// A `101` that was not requested is [`Error::UnsolicitedUpgrade`].
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Event, Limits, Method, ResponseDecoder};
///
/// let wire = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n";
/// let mut dec = ResponseDecoder::new(Limits::default(), Method::new("GET")?);
/// let (mut pos, mut body, mut ended) = (0, Vec::new(), false);
/// while !ended {
///     let (used, event) = dec.decode(&wire[pos..])?;
///     pos += used;
///     match event {
///         Event::Data(d) => body.extend_from_slice(d),
///         Event::End => ended = true,
///         _ => {}
///     }
/// }
/// assert_eq!(body, b"ok");
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone)]
pub struct ResponseDecoder(Core<ResponseHead>);

impl ResponseDecoder {
    /// A decoder with `limits` for responses to requests with method `request_method`.
    ///
    /// The decoder rejects a `101` response; see
    /// [`with_upgrade_requested`](Self::with_upgrade_requested).
    ///
    /// # Examples
    ///
    /// See [`ResponseDecoder`].
    pub fn new(limits: Limits, request_method: Method) -> Self {
        Self(Core::new(
            ResponseContext {
                method: request_method,
                upgrade_requested: false,
            },
            limits,
        ))
    }

    /// Declares whether the request carried an `Upgrade` field, so a `101` response is expected.
    ///
    /// With `true`, a `101 Switching Protocols` response upgrades the decoder; with `false` (the
    /// default) it is [`Error::UnsolicitedUpgrade`], so a server cannot switch a client to raw
    /// mode it did not ask for. The caller still checks the `101` head (such as the
    /// `Upgrade` and `Sec-WebSocket-Accept` fields) against its request.
    ///
    /// The flag covers every response on the connection until it is changed with
    /// [`set_upgrade_requested`](Self::set_upgrade_requested); a client that sends plain
    /// requests before its upgrade request builds the decoder with `false` and sets `true`
    /// between messages, just before the response to the upgrade request.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, Limits, Method, ResponseDecoder};
    ///
    /// let wire = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n";
    /// let mut plain = ResponseDecoder::new(Limits::default(), Method::new("GET")?);
    /// assert_eq!(plain.decode(wire).unwrap_err(), Error::UnsolicitedUpgrade);
    ///
    /// let mut dec = ResponseDecoder::new(Limits::default(), Method::new("GET")?)
    ///     .with_upgrade_requested(true);
    /// let (used, _) = dec.decode(wire)?;
    /// dec.decode(&wire[used..])?; // End
    /// assert!(dec.is_upgraded());
    /// # Ok::<(), Error>(())
    /// ```
    #[must_use]
    pub fn with_upgrade_requested(mut self, requested: bool) -> Self {
        self.0.ctx.upgrade_requested = requested;
        self
    }

    /// Sets the method of the request that the next response answers.
    ///
    /// The method decides the framing of a response (`HEAD`, `2xx` to `CONNECT`), so a client
    /// that sends several requests on one connection (keep-alive or pipelining) calls this
    /// before each response with the method of its request. Without a call, every response is
    /// decoded with the method given to [`new`](Self::new). Interim `1xx` responses belong to
    /// the same request as the final response that follows them: do not change the method
    /// after a `1xx` response's `End`.
    ///
    /// It is allowed only between messages: before the first byte of the next head has been
    /// consumed (on a new decoder, or after an `End`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidState`] when a head is partly buffered, a response body is in progress
    /// or the decoder is upgraded; the error a failed decoder holds. Neither changes the
    /// decoder.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Event, Limits, Method, ResponseDecoder};
    ///
    /// // A GET response, then a HEAD response that declares a length but has no body.
    /// let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok\
    ///              HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n";
    /// let mut dec = ResponseDecoder::new(Limits::default(), Method::new("GET")?);
    /// let mut pos = 0;
    /// let mut ends = 0;
    /// while ends < 2 {
    ///     let (used, event) = dec.decode(&wire[pos..])?;
    ///     pos += used;
    ///     if event == Event::End {
    ///         ends += 1;
    ///         dec.set_request_method(Method::new("HEAD")?)?;
    ///     }
    /// }
    /// assert_eq!(pos, wire.len());
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn set_request_method(&mut self, method: Method) -> Result<(), Error> {
        if let State::Failed(e) = self.0.state {
            return Err(e);
        }
        if !self.0.between_messages() {
            return Err(Error::InvalidState);
        }
        self.0.ctx.method = method;
        Ok(())
    }

    /// Sets whether the request that the next response answers carried an `Upgrade` field.
    ///
    /// This is the per-message form of
    /// [`with_upgrade_requested`](Self::with_upgrade_requested). The flag stays in force for
    /// every later response until it is set again, so a client that sends several requests on
    /// one connection calls this between messages with the value for each request: `true` only
    /// before the response to its upgrade request, `false` for the others. A `101` in answer to
    /// a request decoded with `false` is then [`Error::UnsolicitedUpgrade`].
    ///
    /// It is allowed only between messages, under the same rule as
    /// [`set_request_method`](Self::set_request_method).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidState`] when a head is partly buffered, a response body is in progress
    /// or the decoder is upgraded; the error a failed decoder holds. Neither changes the
    /// decoder.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Error, Event, Limits, Method, ResponseDecoder};
    ///
    /// // A plain GET response, then the 101 answering a later upgrade request.
    /// let wire = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n\
    ///              HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n";
    /// let mut dec = ResponseDecoder::new(Limits::default(), Method::new("GET")?);
    /// let mut pos = 0;
    /// while !dec.is_upgraded() {
    ///     let (used, event) = dec.decode(&wire[pos..])?;
    ///     pos += used;
    ///     if event == Event::End && !dec.is_upgraded() {
    ///         dec.set_upgrade_requested(true)?;
    ///     }
    /// }
    /// assert_eq!(pos, wire.len());
    /// # Ok::<(), Error>(())
    /// ```
    pub fn set_upgrade_requested(&mut self, requested: bool) -> Result<(), Error> {
        if let State::Failed(e) = self.0.state {
            return Err(e);
        }
        if !self.0.between_messages() {
            return Err(Error::InvalidState);
        }
        self.0.ctx.upgrade_requested = requested;
        Ok(())
    }

    /// Consumes input; returns the bytes used and the next event. See [`Event`].
    ///
    /// # Errors
    ///
    /// Any head or body error of the codec; see [`Error`]. An unrequested `101` is
    /// [`Error::UnsolicitedUpgrade`].
    ///
    /// # Examples
    ///
    /// See [`ResponseDecoder`].
    pub fn decode<'a>(&mut self, input: &'a [u8]) -> Result<(usize, ResponseEvent<'a>), Error> {
        self.0.decode(input)
    }

    /// Declares that the input ended (the connection closed).
    ///
    /// # Errors
    ///
    /// [`Error::Incomplete`] when input ended inside a message. A body that runs until close is
    /// complete.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Limits, Method, ResponseDecoder};
    ///
    /// let mut dec = ResponseDecoder::new(Limits::default(), Method::new("GET")?);
    /// dec.decode(b"HTTP/1.1 200 OK\r\n\r\n")?;
    /// dec.decode(b"partial")?;
    /// assert!(dec.finish().is_ok());
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn finish(&self) -> Result<(), Error> {
        self.0.finish()
    }

    /// Whether the connection was handed over (a requested `101`, or `2xx` to `CONNECT`).
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Limits, Method, ResponseDecoder};
    ///
    /// let mut dec = ResponseDecoder::new(Limits::default(), Method::new("CONNECT")?);
    /// let wire = b"HTTP/1.1 200 Connection Established\r\n\r\n";
    /// let (used, _) = dec.decode(wire)?;
    /// dec.decode(&wire[used..])?; // End
    /// assert!(dec.is_upgraded());
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn is_upgraded(&self) -> bool {
        self.0.is_upgraded()
    }
}
