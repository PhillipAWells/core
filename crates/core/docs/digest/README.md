# pawells-core: digest module

## Description

`pawells_core::digest` provides SHA-256, HMAC-SHA-256 and a constant-time byte comparison, implemented in-house with no third-party crypto crate. See [`SPEC.md`](./SPEC.md) for the contract.

SHA-1 is not provided. The types do not wipe their state on drop, because the crate forbids `unsafe` and has no `zeroize` dependency; keep keys in short-lived values.

## Usage

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["digest"] }
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage). `4.0.0-dev.2` is the next dev build and is not published yet.

```rust
use pawells_core::digest::{HmacSha256, Sha256, ct_eq, hmac_sha256, sha256};

// One shot.
let digest = sha256(b"abc");
assert_eq!(digest[..4], [0xba, 0x78, 0x16, 0xbf]);

// Incremental; the split points do not matter.
let mut hasher = Sha256::new();
hasher.update(b"a");
hasher.update(b"bc");
assert_eq!(hasher.finalize(), digest);

// Message authentication, compared in constant time.
let tag = hmac_sha256(b"secret key", b"payload");
let mut mac = HmacSha256::new(b"secret key");
mac.update(b"pay");
mac.update(b"load");
assert!(ct_eq(&mac.finalize(), &tag));
```

With the `encoding` feature also enabled, `sha256_hex` and `hmac_sha256_hex` return lowercase hex strings.

## API

| Item | Description |
|---|---|
| `Sha256` | Incremental hasher: `new`, `update(&[u8])`, `finalize() -> [u8; 32]`; `OUTPUT_LEN`, `BLOCK_LEN`. |
| `sha256(&[u8]) -> [u8; 32]` | One-shot digest. |
| `HmacSha256` | Incremental MAC: `new(key)`, `update`, `finalize() -> [u8; 32]`. Any key length. |
| `hmac_sha256(key, data) -> [u8; 32]` | One-shot tag. |
| `ct_eq(&[u8], &[u8]) -> bool` | Constant time over the longer length; `false` on a length mismatch. |
| `sha256_hex`, `hmac_sha256_hex` | Hex forms; only with `encoding` also enabled. |

## Development

```bash
cargo test -p pawells-core --no-default-features --features digest
cargo test -p pawells-core --no-default-features --features digest,encoding
cargo clippy -p pawells-core --all-targets --no-default-features --features digest
```

## License

MIT; see [LICENSE](../../LICENSE).
