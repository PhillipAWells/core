# pawells-core

## Description

`pawells-core` holds small, dependency-light building blocks. Each one is a module behind a Cargo feature of the same name (`-` becomes `_`). No feature is on by default, so a consumer compiles only what it asks for. The crate runs on every target, `wasm32-unknown-unknown` included; code that needs the operating system is in [`pawells-core-native`](https://github.com/PhillipAWells/core/blob/main/crates/core-native/README.md). And the modules do not depend on one another, except that `resilience` enables `clock`.

| Feature | Module | Purpose | Docs |
|---|---|---|---|
| `bson` | `pawells_core::bson` | A strict BSON codec. | [README](docs/bson/README.md), [SPEC](docs/bson/SPEC.md) |
| `bson-serde` | `pawells_core::bson` | `serde` support for `bson`, which it enables. | [README](docs/bson/README.md), [SPEC](docs/bson/SPEC.md) |
| `http` | `pawells_core::http` | A sans-io HTTP/1.1 codec. | [README](docs/http/README.md), [SPEC](docs/http/SPEC.md) |
| `resilience` | `pawells_core::resilience` | Retry backoff, a runtime-free retry runner, a circuit breaker that reads an injected `Clock` and the runtime-free `Timer` sleep port. | [README](docs/resilience/README.md), [SPEC](docs/resilience/SPEC.md) |
| `secrets` | `pawells_core::secrets` | Secret and sensitive-content detection, store gating and redaction. | [README](docs/secrets/README.md), [SPEC](docs/secrets/SPEC.md) |
| `uri` | `pawells_core::uri` | Transport-security URI policy: HTTPS/WSS enforcement, plaintext rules and private-host blocking. | [README](docs/uri/README.md), [SPEC](docs/uri/SPEC.md) |
| `clock` | `pawells_core::clock` | Injected time: `Clock`, its `Send + Sync` form `SharedClock`, the deterministic `ManualClock` and `format_iso8601_millis` (Unix milliseconds to an ISO-8601 UTC string). | [README](docs/clock/README.md), [SPEC](docs/clock/SPEC.md) |
| `digest` | `pawells_core::digest` | In-house SHA-256, HMAC-SHA-256 and a constant-time comparison. | [README](docs/digest/README.md), [SPEC](docs/digest/SPEC.md) |
| `encoding` | `pawells_core::encoding` | Strict hex, base64 and base64url encoding and decoding. | [README](docs/encoding/README.md), [SPEC](docs/encoding/SPEC.md) |
| `canonical-json` | `pawells_core::canonical_json` | Canonical JSON (RFC 8785): one fixed text for equal data, for hashing and signing. | [README](docs/canonical-json/README.md), [SPEC](docs/canonical-json/SPEC.md) |
| `ids` | `pawells_core::ids` | `Id128`, `Uuid`, sortable `TimeOrderedId`, the `Entropy` port (with `SharedEntropy`) and the token grammar. | [README](docs/ids/README.md), [SPEC](docs/ids/SPEC.md) |
| `version` | `pawells_core::version` | Semantic version and requirement parsing, matching and precedence as free functions over strings. | [SPEC](SPEC.md) |
| `yaml` | `pawells_core::yaml` | A strict YAML 1.2 parser with a lossless syntax tree, and an emitter. | [README](docs/yaml/README.md), [SPEC](docs/yaml/SPEC.md) |
| `yaml-serde` | `pawells_core::yaml` | `serde` support for `yaml`, which it enables. | [README](docs/yaml/README.md), [SPEC](docs/yaml/SPEC.md) |
| `sync` | `pawells_core::sync` | Poison-tolerant `lock`, `read` and `write` over `Mutex` and `RwLock`. | [SPEC](SPEC.md) |
| `testing` | `pawells_core::testing` | `block_on`, `poll_once`, seeded generator, sentinel assertions and `ContractReport`; with `clock` and `resilience` also `ManualTimer`. | [README](docs/testing/README.md), [SPEC](docs/testing/SPEC.md) |

## Usage

The crate is published to a public Cargo registry, not to crates.io. Add the registry to your project; it needs no token:

```toml
# .cargo/config.toml
[registries.pawells]
index = "sparse+https://cargo-registry.pragma-once.net/"
```

Then add the crate and name the features you need:

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["secrets", "uri"] }
```

The requirement accepts later dev builds and releases of the same major version too. Cargo matches a pre-release only when the requirement names one.

```rust,ignore
use pawells_core::secrets::redact_string;
use pawells_core::uri::secure_ws_uri;
```

The example below needs the `version` feature and is compiled only when it is on.

```rust
# #[cfg(not(feature = "version"))]
# fn main() {}
# #[cfg(feature = "version")]
# fn main() -> Result<(), Box<dyn std::error::Error>> {
use std::cmp::Ordering;
use pawells_core::version;

assert!(version::satisfies("1.4.0", "^1.2")?);
assert_eq!(version::compare("1.0.0-rc.1", "1.0.0")?, Ordering::Less);
let parts = version::parse("2.1.0-beta+7")?;
assert_eq!((parts.major, parts.pre.as_str()), (2, "beta"));
# Ok(())
# }
```

Each module's README holds its usage examples; `version` is documented in `SPEC.md` and its rustdoc.

## Upgrading from pawells-common

`pawells-core` is the new name of `pawells-common`. Change the dependency name and every `pawells_common::` path. Then:

| Previously | Now |
|---|---|
| `clock::SystemClock` | `pawells_core_native::clock::SystemClock` (feature `clock`) |
| `scratch::ScratchDir` (feature `scratch`) | `pawells_core_native::scratch::ScratchDir` (feature `scratch`) |
| `testing::golden`, `testing::TempDir`, `testing::TempDirOptions` | `pawells_core_native::testing` (feature `testing`) |
| `CircuitBreaker::new(config)`, `with_clock`, `with_external_time`, `Default` | `CircuitBreaker::new(config, clock)`; pass `Arc::new(SystemClock)` for real time |
| `CircuitBreaker::*_at(Instant)` | The plain forms with an injected `Clock`, or the `*_at_nanos` forms |

Depend on both crates at the same version: `pawells-core-native` requires exactly its own version of `pawells-core`.

## Development

```bash
sh scripts/check.sh   # from the repository root: all features, then each feature set and wasm32
```

The integration tests of a module are `tests/<module>.rs` or `tests/<module>_*.rs` (`bson_*`, `canonical_json`, `canonical_json_vectors`, `clock`, `clock_vectors`, `digest`, `digest_vectors`, `encoding`, `encoding_base64`, `encoding_base64url`, `http_*`, `ids`, `resilience_backoff`, `resilience_breaker`, `resilience_breaker_clock`, `resilience_breaker_nanos`, `resilience_retry`, `resilience_timer`, `resilience_vectors`, `secrets_api`, `secrets_bearer`, `secrets_confidence_override`, `secrets_placeholders`, `secrets_scaling`, `secrets_scan_limit`, `sync`, `testing`, `uri_api`, `uri_vectors`, `version`, `version_vectors`, `yaml_*`) and are compiled only with that module's feature. The `*_vectors` tests read `testdata/vectors` of the repository. They and the `yaml_*` tests are not in the published crate. Each module's `README.md` is compiled as doctests.

## License

MIT; see [LICENSE](./LICENSE).
