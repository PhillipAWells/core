# pawells-core: digest module Specification

Public-API specification and invariants for `pawells_core::digest`. See `README.md` for usage.

## Purpose

In-house SHA-256 and HMAC-SHA-256 for hashing chains, content digests and message authentication. Pure, allocation-free except the hex helpers, and wasm32-compatible. The `sha2` crate is not used. SHA-1 is not provided: a SHA-1 need (such as a WebSocket accept key) belongs to a crate that already depends on `ring`.

## Public API

```rust
pub struct Sha256 { .. }   // Clone, Debug (`Sha256 { .. }`), Default
impl Sha256 {
    pub const OUTPUT_LEN: usize = 32;
    pub const BLOCK_LEN: usize = 64;
    pub fn new() -> Self;
    pub fn update(&mut self, data: &[u8]);
    pub fn finalize(self) -> [u8; 32];
}
pub fn sha256(data: &[u8]) -> [u8; 32];

pub struct HmacSha256 { .. }   // Clone, Debug (`HmacSha256 { .. }`)
impl HmacSha256 { pub fn new(key: &[u8]) -> Self; pub fn update(&mut self, data: &[u8]); pub fn finalize(self) -> [u8; 32]; }
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32];

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool;

#[cfg(feature = "encoding")] pub fn sha256_hex(data: &[u8]) -> String;
#[cfg(feature = "encoding")] pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> String;
```

- `Sha256` follows FIPS 180-4. `update` calls may split the message anywhere; the result equals the one-shot digest. The bit length is taken modulo 2^64, as the standard defines.
- `HmacSha256` follows RFC 2104 with SHA-256: a key longer than 64 bytes is hashed first, a shorter key is zero-padded.
- `ct_eq` returns `false` for different lengths. For equal lengths it ORs all byte differences with no early exit; the loop runs over the longer length. The length itself is not hidden: use it for inputs of equal, public length such as tags. The accumulator passes through `black_box` on every byte (best effort; safe Rust gives no machine-code guarantee).
- `Debug` is hand-written and redacted: `Sha256` prints `Sha256 { .. }` and `HmacSha256` prints `HmacSha256 { .. }`, with no field. Neither the buffered input, the chaining state (which for an HMAC depends on the key), the padded key nor a byte count is printed, so a hasher or MAC can appear in a log line, a tracing field or a panic message.
- The hex helpers are the only coupling to `encoding` and exist only under `cfg(all(feature = "digest", feature = "encoding"))`. The `digest` feature alone has no dependencies.
- State is not zeroized on drop (no `unsafe`, no `zeroize` crate).

## Test vectors

FIPS 180-4 / NIST examples (empty, `abc`, the 448-bit and 896-bit messages, one million `a`) and RFC 4231 section 4 test cases 1 to 7 (including the 131-byte keys) are stored in `tests/digest.rs`; no other library is used as an oracle. `tests/digest_vectors.rs` runs the cases in `testdata/vectors/sha256.json` at the repository root, which the TypeScript package runs too.
