//! Assertions that a secret value never reaches a rendered text.

use std::error::Error;
use std::fmt::Debug;
use std::fmt::Write as _;

/// Panics when `sentinel` occurs anywhere in `haystack`.
///
/// The message gives the byte offset and the haystack length but neither string, so a failing test
/// does not print the secret it was guarding.
///
/// # Panics
///
/// When `sentinel` is found, or when `sentinel` is empty (an empty needle matches everything and
/// would make the check meaningless).
///
/// ```
/// pawells_common::testing::assert_no_sentinel("password=[redacted]", "hunter2");
/// ```
#[track_caller]
pub fn assert_no_sentinel(haystack: &str, sentinel: &str) {
    assert!(!sentinel.is_empty(), "the sentinel must not be empty");
    if let Some(at) = haystack.find(sentinel) {
        panic!(
            "sentinel found at byte {at} of a {}-byte text",
            haystack.len()
        );
    }
}

/// Panics when any of `sentinels` occurs anywhere in `haystack`.
///
/// The message gives the index of the sentinel, its byte offset and the haystack length, never
/// either string. An empty list passes.
///
/// # Panics
///
/// When a sentinel is found, or when a sentinel is empty.
///
/// ```
/// pawells_common::testing::assert_no_sentinels("user=[redacted]", &["hunter2", "sk-live-123"]);
/// ```
#[track_caller]
pub fn assert_no_sentinels(haystack: &str, sentinels: &[&str]) {
    for (index, sentinel) in sentinels.iter().enumerate() {
        assert!(!sentinel.is_empty(), "sentinel {index} must not be empty");
        if let Some(at) = haystack.find(sentinel) {
            panic!(
                "sentinel {index} found at byte {at} of a {}-byte text",
                haystack.len()
            );
        }
    }
}

/// The `Debug` text of `value`, compact then pretty (`{:?}` followed by `{:#?}`), so a check covers
/// both renderings.
#[must_use]
pub fn debug_text<T: Debug + ?Sized>(value: &T) -> String {
    format!("{value:?}\n{value:#?}")
}

/// Every rendering of an error and its `source` chain: `Display` and `Debug` of each link.
#[must_use]
pub fn error_text<E: Error + ?Sized>(error: &E) -> String {
    let mut out = String::new();
    let mut current: Option<&(dyn Error + 'static)> = None;
    let _ = write!(out, "{error}\n{error:?}\n");
    if let Some(source) = error.source() {
        current = Some(source);
    }
    while let Some(err) = current {
        let _ = write!(out, "{err}\n{err:?}\n");
        current = err.source();
    }
    out
}

/// Panics when `sentinel` occurs in either `Debug` rendering of `value`.
///
/// # Panics
///
/// As [`assert_no_sentinel`].
///
/// ```
/// #[derive(Debug)]
/// struct Config { token: &'static str }
/// pawells_common::testing::assert_debug_no_sentinel(&Config { token: "[redacted]" }, "sk-live-123");
/// ```
#[track_caller]
pub fn assert_debug_no_sentinel<T: Debug + ?Sized>(value: &T, sentinel: &str) {
    assert_no_sentinel(&debug_text(value), sentinel);
}

/// Panics when `sentinel` occurs in the `Display` or `Debug` text of `error` or of any error in
/// its `source` chain.
///
/// # Panics
///
/// As [`assert_no_sentinel`].
///
/// ```
/// let err = std::io::Error::other("connection refused");
/// pawells_common::testing::assert_error_no_sentinel(&err, "sk-live-123");
/// ```
#[track_caller]
pub fn assert_error_no_sentinel<E: Error + ?Sized>(error: &E, sentinel: &str) {
    assert_no_sentinel(&error_text(error), sentinel);
}

/// Panics when any of `sentinels` occurs in the `Display` or `Debug` text of `error` or of any
/// error in its `source` chain.
///
/// # Panics
///
/// As [`assert_no_sentinels`].
///
/// ```
/// let err = std::io::Error::other("connection refused");
/// pawells_common::testing::assert_error_no_sentinels(&err, &["sk-live-123", "hunter2"]);
/// ```
#[track_caller]
pub fn assert_error_no_sentinels<E: Error + ?Sized>(error: &E, sentinels: &[&str]) {
    assert_no_sentinels(&error_text(error), sentinels);
}
