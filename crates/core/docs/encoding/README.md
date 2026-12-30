# pawells-core: encoding module

## Description

`pawells_core::encoding` converts bytes to text and back. It provides `hex`, `base64` (standard alphabet, padded) and `base64url` (URL-safe alphabet, unpadded); there is no base32 here and no third-party encoding crate. Decoding is strict and errors never carry the input. See [`SPEC.md`](./SPEC.md) for the contract.

## Usage

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["encoding"] }
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage). `4.0.0-dev.2` is the next dev build and is not published yet.

```rust
use pawells_core::encoding::{EncodingError, base64, base64url, hex};

assert_eq!(hex::encode(&[0xde, 0xad, 0xbe, 0xef]), "deadbeef");
assert_eq!(hex::encode_upper(&[0xde, 0xad]), "DEAD");
assert_eq!(hex::decode("DEADbeef")?, [0xde, 0xad, 0xbe, 0xef]);
assert_eq!(hex::decode("zz"), Err(EncodingError::InvalidCharacter { index: 0 }));
assert_eq!(base64::encode(b"fooba"), "Zm9vYmE=");
assert_eq!(base64::decode("Zm9vYmE=")?, b"fooba");
assert_eq!(base64::decode("Zm9vYmE"), Err(EncodingError::InvalidLength { length: 7 }));
assert_eq!(base64url::encode_unpadded(&[0xfb, 0xff]), "-_8");
assert_eq!(base64url::decode("-_8")?, [0xfb, 0xff]);
assert_eq!(base64url::decode_bounded("Zm9vYg", 3), Err(EncodingError::TooLarge { max: 3 }));
# Ok::<(), EncodingError>(())
```

## API

| Item | Description |
|---|---|
| `hex::encode(&[u8]) -> String` | Lowercase hex. |
| `hex::encode_upper(&[u8]) -> String` | Uppercase hex. |
| `hex::decode(&str) -> Result<Vec<u8>, EncodingError>` | Strict decode; either case accepted. |
| `base64::encode(&[u8]) -> String` | Standard alphabet with `=` padding. |
| `base64::decode(&str) -> Result<Vec<u8>, EncodingError>` | Strict RFC 4648 decode. |
| `base64url::encode_unpadded(&[u8]) -> String` | URL-safe alphabet, no padding. |
| `base64url::decode(&str) -> Result<Vec<u8>, EncodingError>` | Strict decode; rejects padding and non-zero trailing bits. |
| `base64url::decode_bounded(&str, usize) -> Result<Vec<u8>, EncodingError>` | As `decode`, but `TooLarge` before allocating when the decoded length would exceed the bound. |
| `EncodingError` | `InvalidLength { length }`, `InvalidCharacter { index }`, `InvalidPadding { index }`, `NonCanonical { index }`, `TooLarge { max }`; `#[non_exhaustive]`, value-free. |

## Development

```bash
cargo test -p pawells-core --no-default-features --features encoding
cargo clippy -p pawells-core --all-targets --no-default-features --features encoding
```

## License

MIT; see [LICENSE](../../LICENSE).
