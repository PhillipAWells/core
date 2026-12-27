//! Golden (stored expected output) comparison.
//!
//! The expected output lives in a file in the repository. A test compares the actual output with
//! it; when the environment variable `PAWELLS_UPDATE_GOLDEN` is set to anything other than empty or
//! `0`, the file is rewritten instead, so a deliberate change is one run away. Text comparison
//! ignores the difference between `\r\n` and `\n`, so a checkout with converted line endings does
//! not fail.
//!
//! Paths are relative to the working directory of the test, which for `cargo test` is the package
//! root. Unlike the rest of `testing`, this module does file I/O (and reads [`UPDATE_ENV`]).

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

/// The environment variable that turns comparison into rewriting.
pub const UPDATE_ENV: &str = "PAWELLS_UPDATE_GOLDEN";

/// What a successful check did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum GoldenOutcome {
    /// The actual output equals the stored file.
    Matched,
    /// The stored file was (re)written with the actual output.
    Updated,
}

/// Whether [`UPDATE_ENV`] asks for the files to be rewritten.
#[must_use]
pub fn update_requested() -> bool {
    std::env::var(UPDATE_ENV).is_ok_and(|v| !v.is_empty() && v != "0")
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn clip(line: &str) -> String {
    const MAX: usize = 200;
    if line.chars().count() > MAX {
        let head: String = line.chars().take(MAX).collect();
        format!("{head}...")
    } else {
        line.to_owned()
    }
}

/// Describes the first difference between two texts, or `None` when they are equal after
/// line-ending normalisation.
///
/// ```
/// use pawells_common::testing::golden::diff_str;
///
/// assert_eq!(diff_str("a\r\nb", "a\nb"), None);
/// assert!(diff_str("a\nb", "a\nc").unwrap().contains("line 2"));
/// ```
pub fn diff_str(expected: &str, actual: &str) -> Option<String> {
    let (expected, actual) = (normalize(expected), normalize(actual));
    if expected == actual {
        return None;
    }
    let mut left = expected.split('\n');
    let mut right = actual.split('\n');
    let mut line = 1usize;
    loop {
        match (left.next(), right.next()) {
            (Some(l), Some(r)) if l == r => line += 1,
            (l, r) => {
                return Some(format!(
                    "first difference at line {line}\n  expected: {}\n    actual: {}",
                    l.map_or("<end of file>".to_owned(), clip),
                    r.map_or("<end of file>".to_owned(), clip),
                ));
            }
        }
    }
}

/// Describes the first difference between two byte strings, or `None` when equal.
pub fn diff_bytes(expected: &[u8], actual: &[u8]) -> Option<String> {
    if expected == actual {
        return None;
    }
    let at = expected
        .iter()
        .zip(actual)
        .position(|(l, r)| l != r)
        .unwrap_or_else(|| expected.len().min(actual.len()));
    Some(format!(
        "first difference at byte {at} (expected {} bytes, actual {} bytes)",
        expected.len(),
        actual.len()
    ))
}

/// Why a golden check failed.
///
/// Hand-written (the `testing` module has no dependencies). `Display` names the path and, for a
/// mismatch, the first difference, and tells how to accept new output.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum GoldenError {
    /// The golden file could not be read (it is missing or unreadable).
    Read {
        /// The golden file.
        path: PathBuf,
        /// The I/O error text.
        reason: String,
    },
    /// The golden file is a Git LFS pointer: the checkout did not fetch the real bytes.
    LfsPointer {
        /// The golden file.
        path: PathBuf,
    },
    /// The golden text file is not UTF-8.
    NotUtf8 {
        /// The golden file.
        path: PathBuf,
    },
    /// The actual output differs from the stored file.
    Differs {
        /// The golden file.
        path: PathBuf,
        /// The first difference, as [`diff_str`] or [`diff_bytes`] describes it.
        diff: String,
    },
    /// The golden file or its parent directory could not be written.
    Write {
        /// The file or directory that could not be written.
        path: PathBuf,
        /// The I/O error text.
        reason: String,
    },
}

impl fmt::Display for GoldenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { path, reason } => write!(
                f,
                "cannot read golden file {}: {reason}; run with {UPDATE_ENV}=1 to create it",
                path.display()
            ),
            Self::LfsPointer { path } => write!(
                f,
                "golden file {} is a Git LFS pointer; run `git lfs pull`",
                path.display()
            ),
            Self::NotUtf8 { path } => write!(f, "golden file {} is not UTF-8 text", path.display()),
            Self::Differs { path, diff } => write!(
                f,
                "golden file {} differs: {diff}\nrun with {UPDATE_ENV}=1 to accept the new output",
                path.display()
            ),
            Self::Write { path, reason } => write!(f, "cannot write {}: {reason}", path.display()),
        }
    }
}

impl std::error::Error for GoldenError {}

fn write_file(path: &Path, bytes: &[u8]) -> Result<GoldenOutcome, GoldenError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(|e| GoldenError::Write {
            path: parent.to_path_buf(),
            reason: e.to_string(),
        })?;
    }
    fs::write(path, bytes).map_err(|e| GoldenError::Write {
        path: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    Ok(GoldenOutcome::Updated)
}

fn read_file(path: &Path) -> Result<Vec<u8>, GoldenError> {
    let bytes = fs::read(path).map_err(|e| GoldenError::Read {
        path: path.to_path_buf(),
        reason: e.to_string(),
    })?;
    if is_lfs_pointer(&bytes) {
        return Err(GoldenError::LfsPointer {
            path: path.to_path_buf(),
        });
    }
    Ok(bytes)
}

/// Whether `bytes` start like a Git LFS pointer file (`version https://git-lfs.github.com/spec/v1`).
///
/// A checkout without `git lfs pull` holds such a pointer in place of a binary fixture. The check
/// functions report it as [`GoldenError::LfsPointer`]; tests that embed a fixture with
/// `include_bytes!` can assert `!is_lfs_pointer(..)`.
#[must_use]
pub fn is_lfs_pointer(bytes: &[u8]) -> bool {
    bytes.starts_with(b"version https://git-lfs.github.com/spec/v1")
}

/// Compares `actual` with the text file at `path`, or rewrites the file when `update` is set.
///
/// # Errors
///
/// [`GoldenError::Differs`] with the first difference, [`GoldenError::Read`],
/// [`GoldenError::LfsPointer`] or [`GoldenError::NotUtf8`] for a missing, unfetched or unreadable file, and [`GoldenError::Write`] when an
/// update cannot write the file.
pub fn check_str(path: &Path, actual: &str, update: bool) -> Result<GoldenOutcome, GoldenError> {
    if update {
        return write_file(path, actual.as_bytes());
    }
    let expected = String::from_utf8(read_file(path)?).map_err(|_| GoldenError::NotUtf8 {
        path: path.to_path_buf(),
    })?;
    match diff_str(&expected, actual) {
        None => Ok(GoldenOutcome::Matched),
        Some(diff) => Err(GoldenError::Differs {
            path: path.to_path_buf(),
            diff,
        }),
    }
}

/// Compares `actual` with the binary file at `path` exactly, or rewrites it when `update` is set.
///
/// # Errors
///
/// [`GoldenError::Differs`] with the first difference, [`GoldenError::Read`] or
/// [`GoldenError::LfsPointer`] for a missing, unfetched or unreadable file, and [`GoldenError::Write`] when an update cannot write the file.
pub fn check_bytes(path: &Path, actual: &[u8], update: bool) -> Result<GoldenOutcome, GoldenError> {
    if update {
        return write_file(path, actual);
    }
    match diff_bytes(&read_file(path)?, actual) {
        None => Ok(GoldenOutcome::Matched),
        Some(diff) => Err(GoldenError::Differs {
            path: path.to_path_buf(),
            diff,
        }),
    }
}

/// Asserts that `actual` equals the golden text file at `path` (see the module docs).
///
/// # Panics
///
/// When the texts differ or the file cannot be read, unless [`UPDATE_ENV`] asks for a rewrite.
#[track_caller]
pub fn assert_str(path: impl AsRef<Path>, actual: &str) {
    if let Err(message) = check_str(path.as_ref(), actual, update_requested()) {
        panic!("{message}");
    }
}

/// Asserts that `actual` equals the golden binary file at `path`.
///
/// # Panics
///
/// When the bytes differ or the file cannot be read, unless [`UPDATE_ENV`] asks for a rewrite.
#[track_caller]
pub fn assert_bytes(path: impl AsRef<Path>, actual: &[u8]) {
    if let Err(message) = check_bytes(path.as_ref(), actual, update_requested()) {
        panic!("{message}");
    }
}
