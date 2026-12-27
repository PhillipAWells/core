# pawells-common Specification

`pawells-common` is a feature-gated collection of independent modules. Its own contract is the feature set; each module's public API contract is its own specification.

## Features

| Feature | Enables | Optional dependencies it turns on |
|---|---|---|
| `resilience` | `pawells_common::resilience` | `thiserror` |
| `secrets` | `pawells_common::secrets` | `regex`, `serde_json`, `thiserror` |
| `uri` | `pawells_common::uri` | `thiserror`, `url` |
| `clock` | `pawells_common::clock` | none |
| `digest` | `pawells_common::digest` | none |
| `encoding` | `pawells_common::encoding` | none |
| `ids` | `pawells_common::ids` | none |
| `version` | `pawells_common::version` | `semver` |
| `sync` | `pawells_common::sync` | none |
| `testing` | `pawells_common::testing` | none |
| `scratch` | `pawells_common::scratch` (native only) | none |

- There are no default features. With none enabled the crate is empty.
- Features are additive and independent: enabling one never changes another module's behaviour, and every combination must build. The only cross-feature items are `digest::{sha256_hex, hmac_sha256_hex}` (present when `digest` and `encoding` are both on); `CircuitBreaker::with_clock` (present when `resilience` and `clock` are both on); and `testing::ManualTimer` (present when `testing`, `resilience` and `clock` are all on). `resilience::Timer` needs no other feature.
- `resilience` also compiles the `sync` module privately (not exported unless `sync` is on) for its breaker locks.
- `clock`, `digest`, `encoding`, `ids`, `sync` and `testing` have no dependencies and build for `wasm32-unknown-unknown` alone (`SystemClock` is compiled out there). They do no I/O, with three exceptions: `SystemClock` reads the OS clock; `testing::golden` reads and writes golden files (a stored fixture that is a Git LFS pointer is reported as `GoldenError::LfsPointer`, see `is_lfs_pointer`) and reads the `PAWELLS_UPDATE_GOLDEN` environment variable; and `testing::TempDir` (native only) creates and removes directories and reads `SystemTime`. `version` has one dependency (`semver`, without its `std` feature) and also builds for `wasm32-unknown-unknown` alone. `clock`, `ids`, `encoding`, `digest`, `version` and `testing` also build together on `wasm32-unknown-unknown`; wasm32 checks name an explicit feature set.
- Public enums that may grow are `#[non_exhaustive]`. Error messages never carry secrets; each module specification states which values its errors carry. The `resilience`, `secrets` and `uri` errors derive `thiserror`; the `encoding`, `ids`, `testing` and `version` errors are hand-written (`Display` and `std::error::Error`), `clock` and `digest` have no error type, and none of `clock`, `digest`, `encoding`, `ids`, `testing` and `version` enables `thiserror`.
- Placement rule: a primitive is a feature of this crate when it is pure and sans-io, needs at most one optional third-party crate, is used by at least two crates and is not much more than about 2,500 lines with tests. Native pieces (TLS, OS entropy, sockets, threads) and protocol codecs belong in separate crates. The crate is split by theme when it passes about 12 modules.

## Output

The crate records no telemetry and prints nothing (`#![cfg_attr(not(test), deny(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro))]`).

## Design notes

- Small primitives are duplicated on purpose: hex digit handling (`ids::id128`, `encoding::hex`), xorshift and SplitMix generators (`resilience::backoff`, `testing::rng`, `ids::entropy` and some tests). Modules never depend on one another and each feature builds alone, so a shared private module would be dead code under most feature sets.
- `scratch::ScratchDir` and `testing::TempDir` are independent: the first returns `io::Result`, the second panics and takes options.
- `uri` and `resilience` share behaviour with the TypeScript package `@pawells/typescript-common`. `tests/uri_vectors.rs` and `tests/resilience_vectors.rs` run the cases in `testdata/vectors/` at the repository root, which that package's tests run too. The files are read at run time, so building the crate does not need them.

## Module specifications

- `resilience`: [`docs/resilience/SPEC.md`](docs/resilience/SPEC.md)
- `secrets`: [`docs/secrets/SPEC.md`](docs/secrets/SPEC.md)
- `uri`: [`docs/uri/SPEC.md`](docs/uri/SPEC.md)
- `clock`: [`docs/clock/SPEC.md`](docs/clock/SPEC.md)
- `digest`: [`docs/digest/SPEC.md`](docs/digest/SPEC.md)
- `encoding`: [`docs/encoding/SPEC.md`](docs/encoding/SPEC.md)
- `ids`: [`docs/ids/SPEC.md`](docs/ids/SPEC.md)
- `testing`: [`docs/testing/SPEC.md`](docs/testing/SPEC.md)
- `version`: specified below.
- `sync`: specified below.
- `scratch`: specified below.

### Feature scratch (`pawells_common::scratch`)

A self-cleaning scratch directory for tests. No dependencies; the module is compiled out on `wasm32` (it creates and removes directories and reads `SystemTime`). It does not depend on `testing`; `testing::TempDir` is the panicking, options-based variant for `testing` users.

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

### Feature sync (`pawells_common::sync`)

Poison-tolerant access to `std::sync` locks. A poisoned lock yields its guard instead of an error or a panic. No dependencies; builds for `wasm32-unknown-unknown`.

```rust
pub fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T>;
pub fn read<T: ?Sized>(rwlock: &RwLock<T>) -> RwLockReadGuard<'_, T>;
pub fn write<T: ?Sized>(rwlock: &RwLock<T>) -> RwLockWriteGuard<'_, T>;
```

- Behaviour on a healthy lock is that of `Mutex::lock`, `RwLock::read` and `RwLock::write`; on a poisoned lock the inner guard is returned via `PoisonError::into_inner`. The lock stays poisoned.
- Use only for state that stays valid after a panic mid-update.
- Tests: `tests/sync.rs` and the unit tests in `src/sync.rs`.

### Feature version (`pawells_common::version`)

Free functions over strings; no `semver` type is public and the crate does not re-export `semver`. Versions follow Semantic Versioning 2.0.0; requirements follow the Cargo syntax (`^`, `~`, `=`, `>`, `>=`, `<`, `<=`, `*` wildcards and comma lists). Input is at most `MAX_LEN` (256) bytes and has no leading or trailing whitespace.

```rust
pub const MAX_LEN: usize = 256;

#[non_exhaustive] pub struct VersionParts { pub major: u64, pub minor: u64, pub patch: u64, pub pre: String, pub build: String }
// Display is the canonical text; pre and build are empty strings when absent.

pub fn parse(input: &str) -> Result<VersionParts, VersionError>;
pub fn parse_req(input: &str) -> Result<String, VersionError>; // canonical requirement text
pub fn satisfies(version: &str, req: &str) -> Result<bool, VersionError>;
pub fn compare(a: &str, b: &str) -> Result<core::cmp::Ordering, VersionError>;

#[non_exhaustive]
pub enum VersionError { Empty, TooLong, Whitespace, InvalidVersion, InvalidRequirement }
```

- `compare` uses semantic version precedence: build metadata is ignored, a pre-release sorts before its release, numeric identifiers compare numerically.
- `satisfies` follows Cargo matching: a pre-release version matches only when a comparator of the requirement names a pre-release of the same `major.minor.patch`.
- Leading zeros in numeric fields, missing fields (`1.0`), a `v` prefix and empty identifiers are rejected.
- `VersionError` is `Copy`, hand-written (`Display` and `std::error::Error`), carries no value, and `Display` and `Debug` never echo the input.
- Consumers that must forbid pre-release or build metadata check `VersionParts::pre` and `build` after `parse`.
- Tests: `tests/version.rs` (precedence chain, build metadata, requirement table, pre-release rules, rejection tables, value-free errors).
