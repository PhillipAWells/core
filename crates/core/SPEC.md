# pawells-core Specification

`pawells-core` is a feature-gated collection of independent modules. Its own contract is the feature set; each module's public API contract is its own specification.

## Features

| Feature | Enables | Optional dependencies it turns on |
|---|---|---|
| `bson` | `pawells_core::bson` | `thiserror` |
| `bson-serde` | `serde` support in `pawells_core::bson`; turns on `bson` | `serde` |
| `http` | `pawells_core::http` | `httparse`, `thiserror` |
| `resilience` | `pawells_core::resilience` | `thiserror` |
| `secrets` | `pawells_core::secrets` | `regex`, `serde_json`, `thiserror` |
| `uri` | `pawells_core::uri` | `thiserror`, `url` |
| `clock` | `pawells_core::clock` | none |
| `digest` | `pawells_core::digest` | none |
| `encoding` | `pawells_core::encoding` | none |
| `canonical-json` | `pawells_core::canonical_json` | none |
| `ids` | `pawells_core::ids` | none |
| `version` | `pawells_core::version` | `semver` |
| `yaml` | `pawells_core::yaml` | `thiserror` |
| `yaml-serde` | `serde` support in `pawells_core::yaml`; turns on `yaml` | `serde` |
| `sync` | `pawells_core::sync` | none |
| `testing` | `pawells_core::testing` | none |

- There are no default features. With none enabled the crate is empty.
- Features are additive: enabling one never changes another module's behaviour, and every combination must build. The only cross-feature items are `digest::{sha256_hex, hmac_sha256_hex}` (present when `digest` and `encoding` are both on); and `testing::ManualTimer` (present when `testing`, `resilience` and `clock` are all on). `resilience::Timer` needs no other feature.
- `bson-serde` enables `bson`, and `yaml-serde` enables `yaml`.
- `resilience` enables `clock`, because `CircuitBreaker` reads its time from a `Clock`.
- `resilience` also compiles the `sync` module privately (not exported unless `sync` is on) for its breaker locks.
- `canonical-json`, `clock`, `digest`, `encoding`, `ids`, `sync` and `testing` have no dependencies, do no I/O and build for `wasm32-unknown-unknown`. `version` has one dependency (`semver`, without its `std` feature).
- Every feature builds for `wasm32-unknown-unknown`, alone and together. The library holds no target-specific code and makes no direct call to a clock, file system, socket, process, thread or environment variable; `clippy.toml` denies them, and the project checks build and lint the crate for wasm32. The guard sees direct calls only, not what a dependency does.
- Public enums that may grow are `#[non_exhaustive]`. Error messages never carry secrets; each module specification states which values its errors carry. The `resilience`, `secrets`, `uri` and most `yaml` errors derive `thiserror`; the `canonical-json`, `encoding`, `ids`, `testing` and `version` errors are hand-written (`Display` and `std::error::Error`), `clock` and `digest` have no error type, and none of `canonical-json`, `clock`, `digest`, `encoding`, `ids`, `testing` and `version` enables `thiserror`.
- Placement rule: a primitive or protocol codec is a feature of this crate when it is pure and sans-io and builds for `wasm32-unknown-unknown`. Anything that needs the operating system (the system clock, files, TLS, OS entropy, sockets, threads) belongs to `pawells-core-native`, which depends on this crate and never the reverse.

## Output

The crate records no telemetry and prints nothing (`#![cfg_attr(not(test), deny(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro))]`).

## Design notes

- Small primitives are duplicated on purpose: hex digit handling (`ids::id128`, `encoding::hex`), xorshift and SplitMix generators (`resilience::backoff`, `testing::rng`, `ids::entropy` and some tests). Modules never depend on one another and each feature builds alone, so a shared private module would be dead code under most feature sets.
- `canonical-json`, `clock`, `digest`, `resilience`, `uri` and `version` share behaviour with the TypeScript package `@pawells/core`. Their `tests/*_vectors.rs` run the cases in `testdata/vectors/` at the repository root, which that package's tests run too. The files are read at run time, so building the crate does not need them.

## Module specifications

- `bson`, `bson-serde`: [`docs/bson/SPEC.md`](docs/bson/SPEC.md)
- `http`: [`docs/http/SPEC.md`](docs/http/SPEC.md)
- `resilience`: [`docs/resilience/SPEC.md`](docs/resilience/SPEC.md)
- `secrets`: [`docs/secrets/SPEC.md`](docs/secrets/SPEC.md)
- `uri`: [`docs/uri/SPEC.md`](docs/uri/SPEC.md)
- `clock`: [`docs/clock/SPEC.md`](docs/clock/SPEC.md)
- `digest`: [`docs/digest/SPEC.md`](docs/digest/SPEC.md)
- `encoding`: [`docs/encoding/SPEC.md`](docs/encoding/SPEC.md)
- `canonical-json`: [`docs/canonical-json/SPEC.md`](docs/canonical-json/SPEC.md)
- `yaml`, `yaml-serde`: [`docs/yaml/SPEC.md`](docs/yaml/SPEC.md)
- `ids`: [`docs/ids/SPEC.md`](docs/ids/SPEC.md)
- `testing`: [`docs/testing/SPEC.md`](docs/testing/SPEC.md)
- `version`: specified below.
- `sync`: specified below.

### Feature sync (`pawells_core::sync`)

Poison-tolerant access to `std::sync` locks. A poisoned lock yields its guard instead of an error or a panic. No dependencies; builds for `wasm32-unknown-unknown`.

```rust
pub fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T>;
pub fn read<T: ?Sized>(rwlock: &RwLock<T>) -> RwLockReadGuard<'_, T>;
pub fn write<T: ?Sized>(rwlock: &RwLock<T>) -> RwLockWriteGuard<'_, T>;
```

- Behaviour on a healthy lock is that of `Mutex::lock`, `RwLock::read` and `RwLock::write`; on a poisoned lock the inner guard is returned via `PoisonError::into_inner`. The lock stays poisoned.
- Use only for state that stays valid after a panic mid-update.
- Tests: `tests/sync.rs` and the unit tests in `src/sync.rs`.

### Feature version (`pawells_core::version`)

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
- Tests: `tests/version.rs` (precedence chain, build metadata, requirement table, pre-release rules, rejection tables, value-free errors) and `tests/version_vectors.rs` (the cases shared with TypeScript).
