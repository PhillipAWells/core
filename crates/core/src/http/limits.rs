//! Size limits shared by every decoder.

/// Size limits enforced by every parser and decoder.
///
/// The limits are the denial-of-service bound of the codec. An excess is rejected before it is
/// buffered: a decoder never holds more than `max_head_bytes` of head, never stores more than
/// `max_headers` headers and never yields more than `max_body_bytes` of body.
///
/// The struct is `#[non_exhaustive]`: build it with [`Limits::new`] (or [`Default`]) and the
/// `with_*` setters, which are `const`. The fields stay public for reading and assignment.
///
/// No value is rejected; small values behave as follows:
///
/// - `max_head_bytes`: a head (or trailer section) of exactly this many bytes, terminator
///   included, is accepted and one byte more is [`Error::HeadTooLarge`](crate::http::Error). The
///   smallest request head (`GET / HTTP/1.0` plus two CRLF) is 18 bytes, so a smaller value
///   rejects every message; an HTTP/1.1 request needs a `Host` field, so its smallest head
///   (`GET / HTTP/1.1`, `Host:` and three CRLF) is 25 bytes. `0` rejects at the first `decode`
///   call, even with empty input.
/// - `max_headers`: `0` accepts only heads and trailer sections without any field, so no
///   HTTP/1.1 request (which needs `Host`).
/// - `max_body_bytes`: `0` accepts only messages without a body (or `Content-Length: 0` and an
///   empty chunked body); any body byte is [`Error::BodyTooLarge`](crate::http::Error).
///
/// There is no upper bound. A decoder buffers at most `max_head_bytes`, so large values raise
/// the memory a peer can make the decoder hold.
///
/// # Examples
///
/// ```
/// use pawells_core::http::Limits;
///
/// let limits = Limits::default();
/// assert_eq!(limits.max_head_bytes, 16 * 1024);
/// assert_eq!(limits.max_headers, 64);
/// assert_eq!(limits.max_body_bytes, 1024 * 1024);
///
/// const PROBE: Limits = Limits::new().with_max_head_bytes(8192).with_max_body_bytes(0);
/// assert_eq!(PROBE.max_head_bytes, 8192);
/// assert_eq!(PROBE.max_headers, 64);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// Largest head in bytes, including the request or status line and the blank line.
    /// Also bounds a chunked trailer section. Default 16 KiB.
    pub max_head_bytes: usize,
    /// Most header fields in a head, and in a trailer section. Default 64.
    pub max_headers: usize,
    /// Largest body in bytes (total across chunks). Default 1 MiB.
    pub max_body_bytes: u64,
}

impl Limits {
    /// The default limits: 16 KiB of head, 64 headers and 1 MiB of body.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(pawells_core::http::Limits::new(), pawells_core::http::Limits::default());
    /// ```
    pub const fn new() -> Self {
        Self {
            max_head_bytes: 16 * 1024,
            max_headers: 64,
            max_body_bytes: 1024 * 1024,
        }
    }

    /// These limits with `max_head_bytes` replaced.
    ///
    /// # Examples
    ///
    /// ```
    /// let limits = pawells_core::http::Limits::new().with_max_head_bytes(1024);
    /// assert_eq!(limits.max_head_bytes, 1024);
    /// ```
    #[must_use]
    pub const fn with_max_head_bytes(mut self, max_head_bytes: usize) -> Self {
        self.max_head_bytes = max_head_bytes;
        self
    }

    /// These limits with `max_headers` replaced.
    ///
    /// # Examples
    ///
    /// ```
    /// let limits = pawells_core::http::Limits::new().with_max_headers(8);
    /// assert_eq!(limits.max_headers, 8);
    /// ```
    #[must_use]
    pub const fn with_max_headers(mut self, max_headers: usize) -> Self {
        self.max_headers = max_headers;
        self
    }

    /// These limits with `max_body_bytes` replaced.
    ///
    /// # Examples
    ///
    /// ```
    /// let limits = pawells_core::http::Limits::new().with_max_body_bytes(4);
    /// assert_eq!(limits.max_body_bytes, 4);
    /// ```
    #[must_use]
    pub const fn with_max_body_bytes(mut self, max_body_bytes: u64) -> Self {
        self.max_body_bytes = max_body_bytes;
        self
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::new()
    }
}
