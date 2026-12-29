//! A self-cleaning scratch directory for tests.
//!
//! [`ScratchDir`] creates a uniquely named directory and removes it, with its contents, on drop.
//! It is the fallible, panic-free counterpart of `testing::TempDir` and builds without any other
//! feature.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Name collisions tolerated before [`ScratchDir`] gives up.
const MAX_ATTEMPTS: u32 = 64;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// A uniquely named directory that is removed recursively when dropped.
///
/// The name is `<prefix>-<process id>-<nanoseconds>-<counter>`; creation uses `create_dir` and
/// retries with a new name when the directory already exists, so two scratch directories never
/// share a path. Errors while removing (a file still open on Windows, a changed permission) are
/// ignored. [`keep`](Self::keep) turns the removal off and returns the path.
///
/// The base directory is, in order, the `CARGO_TARGET_TMPDIR` environment variable (set by Cargo
/// for integration tests), the `TMPDIR` environment variable, then [`std::env::temp_dir`]; empty
/// values are skipped. [`ScratchDir::new_in`] takes the base explicitly.
///
/// # Examples
///
/// ```
/// use pawells_core_native::scratch::ScratchDir;
///
/// let dir = ScratchDir::new("doc")?;
/// std::fs::write(dir.path().join("file.txt"), "x")?;
/// let path = dir.path().to_path_buf();
/// drop(dir);
/// assert!(!path.exists());
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct ScratchDir {
    path: PathBuf,
    keep: bool,
}

impl fmt::Debug for ScratchDir {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScratchDir")
            .field("path", &self.path)
            .field("keep", &self.keep)
            .finish()
    }
}

/// The first non-empty of `CARGO_TARGET_TMPDIR` and `TMPDIR`, else the system temporary directory.
fn default_base() -> PathBuf {
    let non_empty =
        |name: &str| std::env::var_os(name).filter(|value: &OsString| !value.is_empty());
    non_empty("CARGO_TARGET_TMPDIR")
        .or_else(|| non_empty("TMPDIR"))
        .map_or_else(std::env::temp_dir, PathBuf::from)
}

/// `prefix` with every character other than an ASCII letter, digit, `-` or `_` replaced by `-`.
fn sanitize(prefix: &str) -> String {
    prefix
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

impl ScratchDir {
    /// Creates a scratch directory in the default base directory.
    ///
    /// `prefix` names the test; characters other than ASCII letters, digits, `-` and `_` become
    /// `-`.
    ///
    /// # Errors
    ///
    /// The I/O error when the base directory cannot be created, the directory cannot be created,
    /// or 64 unique names in a row were all taken.
    pub fn new(prefix: &str) -> io::Result<Self> {
        Self::new_in(&default_base(), prefix)
    }

    /// Creates a scratch directory inside `base`, which is created when missing.
    ///
    /// # Errors
    ///
    /// As [`ScratchDir::new`].
    pub fn new_in(base: &Path, prefix: &str) -> io::Result<Self> {
        std::fs::create_dir_all(base)?;
        let prefix = sanitize(prefix);
        let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
        for _ in 0..MAX_ATTEMPTS {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("{prefix}-{}-{nanos}-{count}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path, keep: false }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = error,
                Err(error) => return Err(error),
            }
        }
        Err(last)
    }

    /// The directory path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Keeps the directory: it is not removed on drop. Returns its path.
    #[must_use]
    pub fn keep(mut self) -> PathBuf {
        self.keep = true;
        std::mem::take(&mut self.path)
    }
}

impl AsRef<Path> for ScratchDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }
}
