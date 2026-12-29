//! The error type of the codec.

use thiserror::Error;

/// Why a message was rejected or could not be built.
///
/// Every variant is a fixed reason. No variant carries input bytes, header values, targets or
/// body bytes, so an error is safe to log. The enum is `Copy` and `#[non_exhaustive]`.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Error, Limits, RequestHead};
///
/// let err = RequestHead::parse(b"GET / HTTP/1.1\nHost: a\n\n", &Limits::default()).unwrap_err();
/// assert_eq!(err, Error::MalformedHead);
/// assert_eq!(err.to_string(), "malformed message head");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum Error {
    /// The head is larger than `Limits::max_head_bytes`.
    #[error("message head too large")]
    HeadTooLarge,
    /// The message has more headers than `Limits::max_headers`.
    #[error("too many headers")]
    TooManyHeaders,
    /// The body is larger than `Limits::max_body_bytes`.
    #[error("message body too large")]
    BodyTooLarge,
    /// The request line or status line is invalid, or a line ends in a bare LF or CR.
    #[error("malformed message head")]
    MalformedHead,
    /// A header name or value is invalid, or a header line uses an obsolete line fold.
    #[error("malformed header")]
    MalformedHeader,
    /// Framing headers conflict or are unsafe: both `Content-Length` and `Transfer-Encoding`, a
    /// repeated or non-numeric `Content-Length`, or a `Transfer-Encoding` other than `chunked`.
    #[error("conflicting or unsafe message framing")]
    SmugglingConflict,
    /// The chunked body framing is invalid.
    #[error("invalid chunk framing")]
    InvalidChunk,
    /// The request is not a valid WebSocket upgrade, or an upgrade input is malformed.
    #[error("invalid upgrade request")]
    InvalidUpgrade,
    /// The input ended before the message was complete.
    #[error("incomplete input")]
    Incomplete,
    /// A trailer field that must not appear in a trailer section, such as `Host`,
    /// `Authorization`, `Cookie` or `Connection` (see `SPEC.md` for the full list).
    /// `Content-Length` and `Transfer-Encoding` trailers are [`Error::SmugglingConflict`].
    #[error("forbidden trailer field")]
    ForbiddenTrailer,
    /// A response decoder received a `101 Switching Protocols` response although the caller did
    /// not declare an upgrade request for the request that the response answers
    /// ([`ResponseDecoder::with_upgrade_requested`](crate::http::ResponseDecoder::with_upgrade_requested)
    /// or [`ResponseDecoder::set_upgrade_requested`](crate::http::ResponseDecoder::set_upgrade_requested)).
    #[error("unsolicited protocol upgrade")]
    UnsolicitedUpgrade,
    /// A request has more than one `Host` field, or an `HTTP/1.1` request has none (RFC 9112
    /// section 3.2); also a WebSocket upgrade request without exactly one `Host`.
    #[error("missing or repeated host field")]
    InvalidHost,
    /// The caller used an encoder or decoder out of order: an encoder after `finish`, more bytes
    /// than a [`LengthEncoder`](crate::http::LengthEncoder) declared,
    /// [`RequestDecoder::mark_upgraded`](crate::http::RequestDecoder::mark_upgraded) while a head is
    /// partly buffered, or
    /// [`ResponseDecoder::set_request_method`](crate::http::ResponseDecoder::set_request_method) or
    /// [`ResponseDecoder::set_upgrade_requested`](crate::http::ResponseDecoder::set_upgrade_requested)
    /// other than between messages.
    #[error("codec used in an invalid state")]
    InvalidState,
}
