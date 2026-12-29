//! Process-wide counters of the blocking HTTP client, read through [`http_stats`].
//!
//! The counters are atomics bumped by [`HttpClient::send`](super::HttpClient::send). They hold
//! counts per closed failure kind and nothing else: no URL, host name, header, body or error
//! text. A caller polls [`http_stats`] and records the snapshot its own way, so this
//! module needs no metrics dependency, and nothing is recorded or allocated until a snapshot is
//! read.

use std::sync::atomic::{AtomicU64, Ordering};

use super::HttpError;

/// Number of closed failure kinds, one per [`HttpError`] variant (with and without `tls`).
const KIND_COUNT: usize = 19;

/// Stable kind names, in the order of [`kind_index`].
const KINDS: [&str; KIND_COUNT] = [
    "invalid_url",
    "unsupported_scheme",
    "tls_unavailable",
    "invalid_request",
    "invalid_config",
    "resolve",
    "connect",
    "connect_timeout",
    "tls",
    "tls_config",
    "write",
    "write_timeout",
    "read",
    "read_timeout",
    "deadline_exceeded",
    "limit_exceeded",
    "malformed_response",
    "truncated",
    "unexpected_upgrade",
];

static REQUESTS: AtomicU64 = AtomicU64::new(0);
static REQUESTS_OK: AtomicU64 = AtomicU64::new(0);
static CONNECTIONS: AtomicU64 = AtomicU64::new(0);
static HANDSHAKES: AtomicU64 = AtomicU64::new(0);
static HANDSHAKE_FAILURES: AtomicU64 = AtomicU64::new(0);
static ERRORS: [AtomicU64; KIND_COUNT] = [const { AtomicU64::new(0) }; KIND_COUNT];

/// Position of a failure kind in [`KINDS`] and [`ERRORS`].
const fn kind_index(error: HttpError) -> usize {
    match error {
        HttpError::InvalidUrl => 0,
        HttpError::UnsupportedScheme => 1,
        HttpError::TlsUnavailable => 2,
        HttpError::InvalidRequest => 3,
        HttpError::InvalidConfig => 4,
        HttpError::Resolve => 5,
        HttpError::Connect => 6,
        HttpError::ConnectTimeout => 7,
        #[cfg(feature = "tls")]
        HttpError::Tls => 8,
        #[cfg(feature = "tls")]
        HttpError::TlsConfig => 9,
        HttpError::Write => 10,
        HttpError::WriteTimeout => 11,
        HttpError::Read => 12,
        HttpError::ReadTimeout => 13,
        HttpError::DeadlineExceeded => 14,
        HttpError::LimitExceeded => 15,
        HttpError::MalformedResponse => 16,
        HttpError::Truncated => 17,
        HttpError::UnexpectedUpgrade => 18,
    }
}

impl HttpError {
    /// The closed, value-free kind name of this error, such as `"connect_timeout"`.
    ///
    /// The names are the snake-case form of the variant names and are stable, so they are safe
    /// as a metric label.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(pawells_core_native::http_client::HttpError::ReadTimeout.kind(), "read_timeout");
    /// ```
    #[must_use]
    pub fn kind(self) -> &'static str {
        KINDS.get(kind_index(self)).copied().unwrap_or("unknown")
    }
}

/// Counts a request that entered `send`.
pub(crate) fn record_request() {
    REQUESTS.fetch_add(1, Ordering::Relaxed);
}

/// Counts a request that returned a response.
pub(crate) fn record_request_ok() {
    REQUESTS_OK.fetch_add(1, Ordering::Relaxed);
}

/// Counts a request that failed.
pub(crate) fn record_error(error: HttpError) {
    if let Some(counter) = ERRORS.get(kind_index(error)) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

/// Counts a TCP connection that was established.
pub(crate) fn record_connection() {
    CONNECTIONS.fetch_add(1, Ordering::Relaxed);
}

/// Counts a TLS handshake that finished, or failed.
#[cfg(feature = "tls")]
pub(crate) fn record_handshake(ok: bool) {
    let counter = if ok { &HANDSHAKES } else { &HANDSHAKE_FAILURES };
    counter.fetch_add(1, Ordering::Relaxed);
}

/// A snapshot of the process-wide HTTP client counters.
///
/// # Examples
///
/// ```
/// let stats = pawells_core_native::http_client::http_stats();
/// assert_eq!(stats.errors().len(), 19);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct HttpStats {
    requests: u64,
    requests_ok: u64,
    connections: u64,
    tls_handshakes: u64,
    tls_handshake_failures: u64,
    errors: Vec<(&'static str, u64)>,
}

impl HttpStats {
    /// Requests that entered `HttpClient::send`.
    #[must_use]
    pub const fn requests(&self) -> u64 {
        self.requests
    }

    /// Requests that returned a response (any status).
    #[must_use]
    pub const fn requests_ok(&self) -> u64 {
        self.requests_ok
    }

    /// TCP connections established.
    #[must_use]
    pub const fn connections(&self) -> u64 {
        self.connections
    }

    /// TLS handshakes that finished; always `0` without the `tls` feature.
    #[must_use]
    pub const fn tls_handshakes(&self) -> u64 {
        self.tls_handshakes
    }

    /// TLS handshakes that failed; always `0` without the `tls` feature.
    #[must_use]
    pub const fn tls_handshake_failures(&self) -> u64 {
        self.tls_handshake_failures
    }

    /// Failed requests per kind as `(HttpError::kind, count)`, one entry for every kind.
    #[must_use]
    pub fn errors(&self) -> &[(&'static str, u64)] {
        &self.errors
    }

    /// Failed requests of one kind, `0` for an unknown name.
    #[must_use]
    pub fn error_count(&self, kind: &str) -> u64 {
        self.errors
            .iter()
            .find(|(name, _)| *name == kind)
            .map_or(0, |(_, count)| *count)
    }

    /// Failed requests of every kind together.
    #[must_use]
    pub fn errors_total(&self) -> u64 {
        self.errors
            .iter()
            .fold(0_u64, |sum, (_, count)| sum.saturating_add(*count))
    }
}

/// Reads the process-wide HTTP client counters.
///
/// The counters only grow. A caller that wants a rate keeps the previous snapshot and
/// subtracts.
///
/// # Examples
///
/// ```
/// let before = pawells_core_native::http_client::http_stats();
/// let _ = pawells_core_native::http_client::HttpClient::new().send(&pawells_core_native::http_client::HttpRequest::new("GET", "not a url"));
/// assert!(pawells_core_native::http_client::http_stats().requests() > before.requests());
/// ```
#[must_use]
pub fn http_stats() -> HttpStats {
    HttpStats {
        requests: REQUESTS.load(Ordering::Relaxed),
        requests_ok: REQUESTS_OK.load(Ordering::Relaxed),
        connections: CONNECTIONS.load(Ordering::Relaxed),
        tls_handshakes: HANDSHAKES.load(Ordering::Relaxed),
        tls_handshake_failures: HANDSHAKE_FAILURES.load(Ordering::Relaxed),
        errors: KINDS
            .iter()
            .zip(ERRORS.iter())
            .map(|(name, counter)| (*name, counter.load(Ordering::Relaxed)))
            .collect(),
    }
}
