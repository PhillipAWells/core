# pawells-core-native Specification

Operating-system adapters for `pawells-core`. The crate depends on `pawells-core`; `pawells-core` never depends on it. Items of `pawells-core` are not re-exported.

## Features

| Feature | Enables | Also turns on |
|---|---|---|
| `clock` | `pawells_core_native::clock` | `pawells-core/clock` |
| `entropy` | `pawells_core_native::entropy` | `pawells-core/ids`, `getrandom`, `thiserror` |
| `http-client` | `pawells_core_native::http_client` | `pawells-core/http`, `thiserror` |
| `scratch` | `pawells_core_native::scratch` | none |
| `testing` | `pawells_core_native::testing` | none |
| `tls` | `pawells_core_native::tls` | `rustls` (`ring`), `rustls-native-certs`, `thiserror` |

There are no default features, and every feature builds alone. The crate records no telemetry and prints nothing.

The contracts of `entropy` and `tls` are in [`docs/entropy.md`](docs/entropy.md) and [`docs/tls.md`](docs/tls.md). The `http-client` module is empty so far; its contract will be in [`docs/http-client.md`](docs/http-client.md), which is not written yet. `https` URLs in `http-client` also need `tls`.

## Feature clock (`pawells_core_native::clock`)

```rust
pub struct SystemClock;   // Debug, Clone, Copy, Default; implements pawells_core::clock::Clock
```

- Wall time comes from `SystemTime`, negative before the Unix epoch and saturating at the `i64` bounds.
- The monotonic timeline counts nanoseconds from the first use of any `SystemClock` in the process, so all instances agree.
- `Send + Sync`, so it is a `SharedClock`.
- Tests: `tests/clock.rs`.

## Feature scratch (`pawells_core_native::scratch`)

A self-cleaning scratch directory for tests. No dependencies. It does not depend on `testing`; `testing::TempDir` is the panicking, options-based variant for `testing` users.

```rust
pub struct ScratchDir;   // Debug, AsRef<Path>; removes the directory recursively on drop
impl ScratchDir {
    pub fn new(prefix: &str) -> io::Result<Self>;
    pub fn new_in(base: &Path, prefix: &str) -> io::Result<Self>;
    pub fn path(&self) -> &Path;
    pub fn keep(self) -> PathBuf;   // disables removal
}
```

- The base of `new` is the first non-empty of the `CARGO_TARGET_TMPDIR` and `TMPDIR` environment variables, else `std::env::temp_dir()`. `new_in` creates the base when missing.
- The name is `<sanitized prefix>-<process id>-<nanoseconds>-<counter>`; creation is `create_dir`, retried with a new name on `AlreadyExists` (64 attempts), so a path is never shared. Prefix characters other than ASCII letters, digits, `-` and `_` become `-`.
- Removal on drop ignores errors. `keep` returns the path and leaves the directory. No `unsafe`, no panics.
- Tests: `tests/scratch.rs`.

## Feature testing (`pawells_core_native::testing`)

Test support that needs the operating system. Its `assert_*` helpers and `TempDir` panic on failure by design. It enables no other feature.

```rust
pub struct TempDirOptions { .. }   // Debug, Clone, Default, PartialEq, Eq
impl TempDirOptions { pub fn new() -> Self; base(impl Into<PathBuf>) -> Self; exact_name(impl Into<String>) -> Self; fail_if_exists(bool) -> Self; private(bool) -> Self }
pub struct TempDir { .. }          // Debug; Deref<Target = Path>, AsRef<Path>
impl TempDir { pub fn new(label: &str) -> Self; with_options(label: &str, options: &TempDirOptions) -> Self; path(&self) -> &Path }

pub mod golden {
    pub const UPDATE_ENV: &str = "PAWELLS_UPDATE_GOLDEN";
    #[non_exhaustive] pub enum GoldenOutcome { Matched, Updated }
    pub fn update_requested() -> bool;
    pub fn diff_str(expected: &str, actual: &str) -> Option<String>;
    pub fn diff_bytes(expected: &[u8], actual: &[u8]) -> Option<String>;
    #[non_exhaustive] pub enum GoldenError {   // Debug, Clone, PartialEq, Eq, Display, Error
        Read { path: PathBuf, reason: String }, LfsPointer { path: PathBuf }, NotUtf8 { path: PathBuf },
        Differs { path: PathBuf, diff: String }, Write { path: PathBuf, reason: String },
    }
    pub fn check_str(path: &Path, actual: &str, update: bool) -> Result<GoldenOutcome, GoldenError>;
    pub fn check_bytes(path: &Path, actual: &[u8], update: bool) -> Result<GoldenOutcome, GoldenError>;
    pub fn assert_str(path: impl AsRef<Path>, actual: &str);
    pub fn assert_bytes(path: impl AsRef<Path>, actual: &[u8]);
    pub fn is_lfs_pointer(bytes: &[u8]) -> bool;
}

```

- `golden` reads and writes files and reads the `PAWELLS_UPDATE_GOLDEN` variable. A stored file that is a Git LFS pointer is reported as `GoldenError::LfsPointer` (see `is_lfs_pointer`).
- Golden: when `PAWELLS_UPDATE_GOLDEN` is set to anything but empty or `0`, `assert_*` rewrites the file (creating parent directories) and passes; otherwise the file must exist and match. Text comparison normalises `\r\n` to `\n`, reports the first differing line (clipped to 200 characters) or byte; byte comparison is exact. Paths are relative to the test's working directory. `check_*` return a `GoldenError` (hand-written, `#[non_exhaustive]`) whose `Display` keeps the path, the first difference and the `PAWELLS_UPDATE_GOLDEN=1` hint.
- `TempDir` creates `<base>/<label>-<pid>-<nanos>-<counter>` (label characters other than ASCII letters, digits, `-` and `_` become `-`; base defaults to `std::env::temp_dir()` and is created when missing), so names are unique across threads and runs. By default an existing directory is reused (`create_dir_all`); `fail_if_exists(true)` uses a plain create. Generated names never exist beforehand, so `fail_if_exists` only matters with `exact_name(name)`, which uses `<base>/<name>` instead of the generated name (the label is ignored) and leaves uniqueness to the caller. `private(true)` sets mode `0700` on Unix and does nothing elsewhere. Drop removes the tree and ignores errors, also when the test panics. Creation failures panic.
- Panicking helpers carry `# Panics` sections and `#[track_caller]`.
- Tests: `tests/testing.rs`, with stored files in `tests/data/`. Do not set environment variables in tests; test the golden update path with `check_str(.., update = true)`.
