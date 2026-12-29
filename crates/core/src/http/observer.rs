//! Process-wide decode counters, read through [`stats`].
//!
//! The counters are atomics bumped by the decoders. They hold no input bytes, header values or
//! targets, only counts per closed error kind. Nothing is recorded unless a decoder runs, and
//! reading costs a few relaxed loads, so a caller can poll [`stats`] and record it its own way
//! without this module depending on a metrics library.

use core::sync::atomic::{AtomicU64, Ordering};

use super::error::Error;

/// Number of closed error kinds, one per [`Error`] variant.
const KIND_COUNT: usize = 13;

/// Stable kind names, in the order of [`kind_index`].
const KINDS: [&str; KIND_COUNT] = [
    "head_too_large",
    "too_many_headers",
    "body_too_large",
    "malformed_head",
    "malformed_header",
    "smuggling_conflict",
    "invalid_chunk",
    "invalid_upgrade",
    "incomplete",
    "forbidden_trailer",
    "unsolicited_upgrade",
    "invalid_host",
    "invalid_state",
];

static HEADS: AtomicU64 = AtomicU64::new(0);
static ERRORS: [AtomicU64; KIND_COUNT] = [const { AtomicU64::new(0) }; KIND_COUNT];

/// Position of an error kind in [`KINDS`] and [`ERRORS`].
const fn kind_index(error: Error) -> usize {
    match error {
        Error::HeadTooLarge => 0,
        Error::TooManyHeaders => 1,
        Error::BodyTooLarge => 2,
        Error::MalformedHead => 3,
        Error::MalformedHeader => 4,
        Error::SmugglingConflict => 5,
        Error::InvalidChunk => 6,
        Error::InvalidUpgrade => 7,
        Error::Incomplete => 8,
        Error::ForbiddenTrailer => 9,
        Error::UnsolicitedUpgrade => 10,
        Error::InvalidHost => 11,
        Error::InvalidState => 12,
    }
}

impl Error {
    /// The closed, value-free kind name of this error, such as `"malformed_head"`.
    ///
    /// The names are the snake-case form of the variant names and are stable, so they are safe
    /// as a metric label.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(pawells_core::http::Error::BodyTooLarge.kind(), "body_too_large");
    /// ```
    #[must_use]
    pub fn kind(self) -> &'static str {
        KINDS.get(kind_index(self)).copied().unwrap_or("unknown")
    }
}

/// Counts a head decoded by a decoder.
pub(crate) fn record_head() {
    HEADS.fetch_add(1, Ordering::Relaxed);
}

/// Counts a decode failure; a decoder that replays its sticky error counts it once.
pub(crate) fn record_error(error: Error) {
    if let Some(counter) = ERRORS.get(kind_index(error)) {
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

/// A snapshot of the process-wide decode counters.
///
/// # Examples
///
/// ```
/// let stats = pawells_core::http::stats();
/// assert_eq!(stats.errors().len(), 13);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Stats {
    heads: u64,
    errors: Vec<(&'static str, u64)>,
}

impl Stats {
    /// Message heads decoded successfully, requests and responses together.
    #[must_use]
    pub const fn heads(&self) -> u64 {
        self.heads
    }

    /// Decode failures per kind as `(Error::kind, count)`, one entry for every kind.
    #[must_use]
    pub fn errors(&self) -> &[(&'static str, u64)] {
        &self.errors
    }

    /// Failures of one kind, `0` for an unknown name.
    #[must_use]
    pub fn error_count(&self, kind: &str) -> u64 {
        self.errors
            .iter()
            .find(|(name, _)| *name == kind)
            .map_or(0, |(_, count)| *count)
    }

    /// Failures of every kind together.
    #[must_use]
    pub fn errors_total(&self) -> u64 {
        self.errors
            .iter()
            .fold(0_u64, |sum, (_, count)| sum.saturating_add(*count))
    }
}

/// Reads the process-wide decode counters.
///
/// The counters only grow. A caller that wants a rate keeps the previous snapshot and
/// subtracts.
///
/// # Examples
///
/// ```
/// use pawells_core::http::{Limits, RequestDecoder};
///
/// let before = pawells_core::http::stats();
/// let mut decoder = RequestDecoder::new(Limits::default());
/// let _ = decoder.decode(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n");
/// assert!(pawells_core::http::stats().heads() > before.heads());
/// ```
#[must_use]
pub fn stats() -> Stats {
    Stats {
        heads: HEADS.load(Ordering::Relaxed),
        errors: KINDS
            .iter()
            .zip(ERRORS.iter())
            .map(|(name, counter)| (*name, counter.load(Ordering::Relaxed)))
            .collect(),
    }
}
