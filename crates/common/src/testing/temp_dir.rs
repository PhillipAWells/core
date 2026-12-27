//! A unique scratch directory for tests, removed on drop.

use std::fs::DirBuilder;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// How [`TempDir::with_options`] creates a directory.
///
/// The defaults are the system temporary directory as base, reuse of an existing directory and
/// the platform's default permissions.
///
/// ```
/// use pawells_common::testing::{TempDir, TempDirOptions};
///
/// let options = TempDirOptions::new().fail_if_exists(true);
/// let dir = TempDir::with_options("options-doc", &options);
/// assert!(dir.is_dir());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TempDirOptions {
    base: Option<PathBuf>,
    exact_name: Option<String>,
    fail_if_exists: bool,
    private: bool,
}

impl TempDirOptions {
    /// The default options.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates the directory inside `base` (created when missing) instead of the system
    /// temporary directory.
    #[must_use]
    pub fn base(mut self, base: impl Into<PathBuf>) -> Self {
        self.base = Some(base.into());
        self
    }

    /// Names the directory exactly `name` (one path component) inside the base instead of the
    /// generated unique name; the label is then ignored. Uniqueness is the caller's job. This is
    /// what makes [`fail_if_exists`](Self::fail_if_exists) observable.
    #[must_use]
    pub fn exact_name(mut self, name: impl Into<String>) -> Self {
        self.exact_name = Some(name.into());
        self
    }

    /// When `true`, creation fails (and [`TempDir::with_options`] panics) if the directory
    /// already exists. When `false` (the default), an existing directory is reused. Generated
    /// names never exist beforehand, so this only matters together with
    /// [`exact_name`](Self::exact_name).
    #[must_use]
    pub fn fail_if_exists(mut self, fail: bool) -> Self {
        self.fail_if_exists = fail;
        self
    }

    /// When `true`, the directory is created with mode `0700` on Unix. It has no effect on other
    /// platforms.
    #[must_use]
    pub fn private(mut self, private: bool) -> Self {
        self.private = private;
        self
    }
}

/// A scratch directory with a unique name, removed with its contents on drop (also when the test
/// panics).
///
/// The name is `<label>-<process id>-<nanoseconds>-<counter>` inside the base directory, so
/// concurrent tests and threads never share one. A directory that cannot be removed on drop is
/// left behind silently. The type derefs to [`Path`]. It is not available on wasm32.
///
/// # Panics
///
/// [`TempDir::new`] and [`TempDir::with_options`] panic when the directory cannot be created.
///
/// ```
/// let dir = pawells_common::testing::TempDir::new("doc");
/// std::fs::write(dir.join("file.txt"), "x").unwrap();
/// let path = dir.to_path_buf();
/// drop(dir);
/// assert!(!path.exists());
/// ```
#[derive(Debug)]
pub struct TempDir {
    path: PathBuf,
}

impl TempDir {
    /// Creates a unique directory in the system temporary directory with the default options.
    ///
    /// `label` names the test; characters other than ASCII letters, digits, `-` and `_` become `-`.
    ///
    /// # Panics
    ///
    /// When the directory cannot be created.
    #[must_use]
    #[track_caller]
    pub fn new(label: &str) -> Self {
        Self::with_options(label, &TempDirOptions::default())
    }

    /// Creates a unique directory as `options` say.
    ///
    /// # Panics
    ///
    /// When the directory cannot be created, or exists and `fail_if_exists` is set.
    #[must_use]
    #[track_caller]
    pub fn with_options(label: &str, options: &TempDirOptions) -> Self {
        let base = options.base.clone().unwrap_or_else(std::env::temp_dir);
        if let Err(error) = std::fs::create_dir_all(&base) {
            panic!(
                "cannot create the base directory {}: {error}",
                base.display()
            );
        }
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let label: String = label
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let path = match &options.exact_name {
            Some(name) => base.join(name),
            None => base.join(format!("{label}-{}-{nanos}-{count}", std::process::id())),
        };
        let mut builder = DirBuilder::new();
        builder.recursive(!options.fail_if_exists);
        #[cfg(unix)]
        if options.private {
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        }
        if let Err(error) = builder.create(&path) {
            panic!("cannot create the directory {}: {error}", path.display());
        }
        Self { path }
    }

    /// The directory path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
