# pawells-core

## Description

`pawells-core` holds small, dependency-light building blocks. Each one is a module behind a Cargo feature of the same name. No feature is on by default, so a consumer compiles only what it asks for, and the modules do not depend on one another, except that `resilience` enables `clock`.

| Feature | Module | Purpose | Docs |
|---|---|---|---|
| `resilience` | `pawells_core::resilience` | Retry backoff, a runtime-free retry runner, a circuit breaker that reads an injected `Clock` and the runtime-free `Timer` sleep port. | [README](docs/resilience/README.md), [SPEC](docs/resilience/SPEC.md) |
| `secrets` | `pawells_core::secrets` | Secret and sensitive-content detection, store gating and redaction. | [README](docs/secrets/README.md), [SPEC](docs/secrets/SPEC.md) |
| `uri` | `pawells_core::uri` | Transport-security URI policy: HTTPS/WSS enforcement, plaintext rules and private-host blocking. | [README](docs/uri/README.md), [SPEC](docs/uri/SPEC.md) |
| `clock` | `pawells_core::clock` | Injected time: `Clock`, its `Send + Sync` form `SharedClock`, the native `SystemClock`, the deterministic `ManualClock` and `format_iso8601_millis` (Unix milliseconds to an ISO-8601 UTC string). | [README](docs/clock/README.md), [SPEC](docs/clock/SPEC.md) |
| `digest` | `pawells_core::digest` | In-house SHA-256, HMAC-SHA-256 and a constant-time comparison. | [README](docs/digest/README.md), [SPEC](docs/digest/SPEC.md) |
| `encoding` | `pawells_core::encoding` | Strict hex, base64 and base64url encoding and decoding. | [README](docs/encoding/README.md), [SPEC](docs/encoding/SPEC.md) |
| `ids` | `pawells_core::ids` | `Id128`, `Uuid`, sortable `TimeOrderedId`, the `Entropy` port (with `SharedEntropy`) and the token grammar. | [README](docs/ids/README.md), [SPEC](docs/ids/SPEC.md) |
| `version` | `pawells_core::version` | Semantic version and requirement parsing, matching and precedence as free functions over strings. | [SPEC](SPEC.md) |
| `sync` | `pawells_core::sync` | Poison-tolerant `lock`, `read` and `write` over `Mutex` and `RwLock`. | [SPEC](SPEC.md) |
| `scratch` | `pawells_core::scratch` | `ScratchDir`: a uniquely named directory removed recursively on drop, with `keep` (native only). | [SPEC](SPEC.md) |
| `testing` | `pawells_core::testing` | `block_on`, `poll_once`, seeded generator, golden files, sentinel assertions, `TempDir` (not wasm32) and `ContractReport`; with `clock` and `resilience` also `ManualTimer`. | [README](docs/testing/README.md), [SPEC](docs/testing/SPEC.md) |

## Usage

The crate is not published to crates.io. Add it as a Git dependency, pinned to a release tag, and name the features you need:

```toml
[dependencies]
pawells-core = { git = "https://github.com/PhillipAWells/core", tag = "v4.0.0-dev.2", features = ["secrets", "uri"] }
```

`v4.0.0-dev.2` is the next dev build and is not tagged yet.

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

## Development

```bash
sh scripts/check.sh   # from the repository root: all features, then each feature set and wasm32
```

The integration tests of a module are `tests/<module>.rs` or `tests/<module>_*.rs` (`clock`, `digest`, `encoding`, `encoding_base64`, `encoding_base64url`, `ids`, `resilience_backoff`, `resilience_breaker`, `resilience_breaker_clock`, `resilience_breaker_nanos`, `resilience_retry`, `resilience_timer`, `secrets_api`, `secrets_bearer`, `secrets_confidence_override`, `secrets_placeholders`, `secrets_scaling`, `secrets_scan_limit`, `sync`, `testing`, `uri_api`, `version`) and are compiled only with that module's feature. Each module's `README.md` is compiled as doctests.

## License

MIT; see [LICENSE](./LICENSE).
