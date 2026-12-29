//! WebSocket upgrade helpers (RFC 6455 opening handshake, minus the accept-key hash).
//!
//! The accept key is `base64(SHA-1(key + GUID))`. This crate contains no SHA-1 and no base64
//! codec: the caller computes the accept key from [`UpgradeRequest::key`] and passes the finished
//! string to [`accept_response`].

use super::error::Error;
use super::head::{RequestHead, ResponseHead, Version};
use super::headers::{HeaderMap, is_token};

/// A validated WebSocket upgrade request.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Limits, RequestHead, upgrade};
///
/// let wire = b"GET /chat HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
///              Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
/// let (head, _) = RequestHead::parse(wire, &Limits::default())?.expect("complete");
/// let request = upgrade::validate_request(&head)?;
/// assert_eq!(request.key(), "dGhlIHNhbXBsZSBub25jZQ==");
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct UpgradeRequest<'a> {
    head: &'a RequestHead,
    key: &'a str,
}

impl<'a> UpgradeRequest<'a> {
    /// The `Sec-WebSocket-Key` value, for the caller to hash into the accept key.
    ///
    /// # Examples
    ///
    /// See [`UpgradeRequest`].
    pub fn key(&self) -> &'a str {
        self.key
    }

    /// The subprotocols offered in `Sec-WebSocket-Protocol`, in order.
    ///
    /// Items are split on `,` and trimmed of space and tab; empty items and items that are not
    /// RFC 9110 tokens are skipped, so every yielded value can be echoed in
    /// [`accept_response`].
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Limits, RequestHead, upgrade};
    ///
    /// let wire = b"GET / HTTP/1.1\r\nHost: h\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
    ///              Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\
    ///              Sec-WebSocket-Protocol: chat, super chat, superchat\r\n\r\n";
    /// let (head, _) = RequestHead::parse(wire, &Limits::default())?.expect("complete");
    /// let request = upgrade::validate_request(&head)?;
    /// assert_eq!(request.subprotocols().collect::<Vec<_>>(), ["chat", "superchat"]);
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn subprotocols(&self) -> impl Iterator<Item = &'a str> {
        self.head
            .headers()
            .get_all("sec-websocket-protocol")
            .flat_map(|v| v.split(','))
            .map(|s| s.trim_matches([' ', '\t']))
            .filter(|s| is_token(s))
    }

    /// The value of the `Origin` field, or `None` when it is absent or repeated.
    ///
    /// The codec does not check it. A server that serves browsers must compare it against an
    /// allowlist of its own origins before accepting the upgrade, because browsers send
    /// cross-site WebSocket requests with the user's cookies (cross-site WebSocket hijacking).
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core::http::{Limits, RequestHead, upgrade};
    ///
    /// let wire = b"GET / HTTP/1.1\r\nHost: h\r\nOrigin: https://app.example\r\n\
    ///              Upgrade: websocket\r\nConnection: Upgrade\r\n\
    ///              Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
    /// let (head, _) = RequestHead::parse(wire, &Limits::default())?.expect("complete");
    /// let request = upgrade::validate_request(&head)?;
    /// assert_eq!(request.origin(), Some("https://app.example"));
    /// # Ok::<(), pawells_core::http::Error>(())
    /// ```
    pub fn origin(&self) -> Option<&'a str> {
        let mut origins = self.head.headers().get_all("origin");
        match (origins.next(), origins.next()) {
            (Some(origin), None) => Some(origin),
            _ => None,
        }
    }
}

/// Base64 alphabet membership.
fn is_b64(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'+' || b == b'/'
}

/// Whether `key` has the shape of a 16-byte base64 value: 22 characters, whose last carries
/// four zero bits, then `==`.
fn key_shape_ok(key: &str) -> bool {
    let b = key.as_bytes();
    b.len() == 24
        && b.get(..22).is_some_and(|s| s.iter().all(|&c| is_b64(c)))
        && b.get(22..) == Some(b"==")
        && matches!(b.get(21), Some(b'A' | b'Q' | b'g' | b'w'))
}

/// Whether `s` has the shape of a 20-byte base64 value: 27 characters, whose last carries two
/// zero bits, then `=`.
fn accept_shape_ok(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 28
        && b.get(..27).is_some_and(|s| s.iter().all(|&c| is_b64(c)))
        && b.get(27) == Some(&b'=')
        && b.get(26).is_some_and(|c| b"AEIMQUYcgkosw048".contains(c))
}

/// Validates a WebSocket upgrade request.
///
/// Checks the method (`GET`), the version (`HTTP/1.1`), `Upgrade` containing `websocket`,
/// `Connection` containing `upgrade` (token lists, case-insensitive), a single
/// `Sec-WebSocket-Version: 13`, a single `Sec-WebSocket-Key` of the shape of 16 base64
/// bytes, and exactly one `Host` field. It does not decode the key and checks neither the
/// `Host` value nor `Origin`: the caller checks [`UpgradeRequest::origin`] against its
/// allowlist.
///
/// # Errors
///
/// [`Error::InvalidUpgrade`] for the first failed upgrade check (the error does not say which);
/// [`Error::InvalidHost`] when an otherwise valid upgrade request has no `Host` field or more
/// than one.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Error, Limits, RequestHead, upgrade};
///
/// let wire = b"POST / HTTP/1.1\r\nHost: h\r\n\r\n";
/// let (head, _) = RequestHead::parse(wire, &Limits::default())?.expect("complete");
/// assert!(matches!(upgrade::validate_request(&head), Err(Error::InvalidUpgrade)));
/// # Ok::<(), Error>(())
/// ```
pub fn validate_request(head: &RequestHead) -> Result<UpgradeRequest<'_>, Error> {
    let h = head.headers();
    let mut key = h.get_all("sec-websocket-key");
    let (Some(key_value), None) = (key.next(), key.next()) else {
        return Err(Error::InvalidUpgrade);
    };
    let mut version = h.get_all("sec-websocket-version");
    let (Some(version_value), None) = (version.next(), version.next()) else {
        return Err(Error::InvalidUpgrade);
    };
    if head.method().as_str() != "GET"
        || head.version() != Version::Http11
        || !h.has_list_token("upgrade", "websocket")
        || !h.has_list_token("connection", "upgrade")
        || version_value != "13"
        || !key_shape_ok(key_value)
    {
        return Err(Error::InvalidUpgrade);
    }
    let mut host = h.get_all("host");
    let (Some(_), None) = (host.next(), host.next()) else {
        return Err(Error::InvalidHost);
    };
    Ok(UpgradeRequest {
        head,
        key: key_value,
    })
}

/// Builds the `101 Switching Protocols` response for `accept_key`.
///
/// `accept_key` is the finished `Sec-WebSocket-Accept` value computed by the caller (28
/// base64 characters). Only its shape is checked. `subprotocol`, when given, is written as
/// `Sec-WebSocket-Protocol` and must be a token.
///
/// # Errors
///
/// [`Error::InvalidUpgrade`] when `accept_key` does not have the shape of a base64 SHA-1 digest
/// or `subprotocol` is not a token.
///
/// # Examples
///
/// ```
/// use pawells_core::http::upgrade;
///
/// let response = upgrade::accept_response("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", None)?;
/// let mut out = Vec::new();
/// response.encode(&mut out);
/// assert_eq!(
///     out,
///     b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
///       Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n"
/// );
/// assert!(upgrade::accept_response("short", None).is_err());
/// # Ok::<(), pawells_core::http::Error>(())
/// ```
pub fn accept_response(accept_key: &str, subprotocol: Option<&str>) -> Result<ResponseHead, Error> {
    if !accept_shape_ok(accept_key) || subprotocol.is_some_and(|p| !is_token(p)) {
        return Err(Error::InvalidUpgrade);
    }
    let mut headers = HeaderMap::new();
    headers.append("Upgrade", "websocket")?;
    headers.append("Connection", "Upgrade")?;
    headers.append("Sec-WebSocket-Accept", accept_key)?;
    if let Some(p) = subprotocol {
        headers.append("Sec-WebSocket-Protocol", p)?;
    }
    ResponseHead::new(Version::Http11, 101, "Switching Protocols", headers)
}
