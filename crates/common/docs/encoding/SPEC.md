# pawells-common: encoding module Specification

Public-API specification and invariants for `pawells_common::encoding`. See `README.md` for usage.

## Purpose

Strict, dependency-free byte-to-text encodings (hex, base64 and base64url). The module is pure and builds for `wasm32-unknown-unknown`.

## Public API

```rust
pub mod hex {
    pub fn encode(bytes: &[u8]) -> String;          // lowercase
    pub fn encode_upper(bytes: &[u8]) -> String;
    pub fn decode(text: &str) -> Result<Vec<u8>, EncodingError>;
}
pub mod base64 {
    pub fn encode(bytes: &[u8]) -> String;          // standard alphabet, '=' padded
    pub fn decode(text: &str) -> Result<Vec<u8>, EncodingError>;
}
pub mod base64url {
    pub fn encode_unpadded(bytes: &[u8]) -> String;  // URL-safe alphabet, no padding
    pub fn decode(text: &str) -> Result<Vec<u8>, EncodingError>;
    pub fn decode_bounded(text: &str, max_decoded: usize) -> Result<Vec<u8>, EncodingError>;
}
#[non_exhaustive] pub enum EncodingError {
    InvalidLength { length: usize },
    InvalidCharacter { index: usize },
    InvalidPadding { index: usize },
    NonCanonical { index: usize },
    TooLarge { max: usize },
}   // Debug, Clone, Copy, PartialEq, Eq, Hash, Display, Error
```

- `hex::decode` accepts upper and lower case digits and nothing else: no whitespace, no `0x` prefix, no separators. An odd length is `InvalidLength` (reported before any character check); otherwise the first non-digit byte is `InvalidCharacter` with its byte offset. A non-ASCII character is invalid at the offset of its first byte.
- `base64::decode` is strict RFC 4648 section 4: the standard alphabet only (`A-Za-z0-9+/`), so the URL-safe `-` and `_`, whitespace and line breaks are `InvalidCharacter` at the byte offset. A length that is not a multiple of 4 is `InvalidLength` (checked first, so unpadded input is a length error). `=` is allowed only as the last one or two bytes; any other `=`, or a lone `=` before a symbol, is `InvalidPadding` at its offset. The unused trailing bits of the last group must be zero, otherwise `NonCanonical` at the offset of the symbol that carries them. `encode` always pads and `decode(encode(x)) == x`.
- `base64url::decode` is strict RFC 4648 section 5 without padding: the alphabet is `A-Za-z0-9-_`, so `+`, `/` and whitespace are `InvalidCharacter`, and any `=` is `InvalidPadding` at its offset. A length of 1 modulo 4 is `InvalidLength`. The unused trailing bits of the last group must be zero, otherwise `NonCanonical`. `encode_unpadded` never pads and `decode(encode_unpadded(x)) == x`.
- `base64url::decode_bounded(text, max)` behaves as `decode` but returns `TooLarge { max }` when the decoded length (computed from the input length) exceeds `max`. The check runs after the length check and before any allocation or character check, so oversized input is refused without decoding.
- `InvalidPadding` and `NonCanonical` are base64-only (both alphabets); `TooLarge` is `base64url::decode_bounded`-only; the enum stays `non_exhaustive`.
- `EncodingError` never contains the input.
- Neither codec is constant-time: both branch on and index tables by the data, and decode errors carry the offset of the first bad byte. They are not meant for secret key material where timing can be observed.

## Not provided

`base32` is not implemented; the `ids` module carries its own private base32 for `TimeOrderedId`. The module list grows additively.
