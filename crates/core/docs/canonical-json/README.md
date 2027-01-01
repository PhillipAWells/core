# pawells-core: canonical_json module

## Description

`pawells_core::canonical_json` turns JSON text into its canonical form (RFC 8785, JSON Canonicalization Scheme): one fixed text for equal data, so that it can be hashed or signed. See [`SPEC.md`](./SPEC.md) for the contract.

`StableStringify` of the TypeScript package `@pawells/core` gives the same text for data that came from JSON, so a hash or signature made in one language can be checked in the other.

## Usage

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["canonical-json"] }
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage).

```rust
use pawells_core::canonical_json::{CanonicalJsonError, canonicalize};

let canonical = canonicalize(r#"{ "name": "Zo\u00eb", "id": 7, "score": 1.50 }"#)?;
assert_eq!(canonical, r#"{"id":7,"name":"Zoë","score":1.5}"#);

// Refused, because parsers disagree on what these mean.
assert_eq!(canonicalize(r#"{"a":1,"a":2}"#), Err(CanonicalJsonError::DuplicateKey));
assert_eq!(canonicalize("9007199254740993"), Err(CanonicalJsonError::IntegerOutOfRange));
# Ok::<(), CanonicalJsonError>(())
```

To hash a Rust value, serialize it first. This needs the `digest` and `encoding` features and `serde_json`:

```rust,ignore
let hash = sha256_hex(canonicalize(&serde_json::to_string(&value)?)?.as_bytes());
```

The TypeScript counterpart is `Sha256Hex(StableStringify(value)!)`.

- `serde_json` writes `NaN` and infinities as `null`. Refuse them before serializing if that matters.
- Send an integer that can exceed `2^53 - 1`, such as a 64-bit ID, as a string.

## API

| Item | Description |
|---|---|
| `canonicalize(&str) -> Result<String, CanonicalJsonError>` | The canonical form of a JSON text. |
| `CanonicalJsonError` | `Syntax`, `TooDeep`, `DuplicateKey`, `LoneSurrogate`, `IntegerOutOfRange`, `NumberOutOfRange`. |
| `MAX_DEPTH` | The deepest accepted nesting, 128. |
| `MAX_INTEGER` | The largest accepted magnitude of an integer, `2^53 - 1`. |

## Development

```bash
cargo test -p pawells-core --no-default-features --features canonical-json
cargo clippy -p pawells-core --all-targets --no-default-features --features canonical-json
```

## License

MIT; see [LICENSE](../../LICENSE).
