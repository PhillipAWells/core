# encoding: maintenance rules

Contract: `SPEC.md`. Files: `src/encoding/hex.rs`, `base64.rs`, `base64url.rs`, `error.rs`. Tests: `tests/encoding.rs`, `tests/encoding_base64.rs`, `tests/encoding_base64url.rs`.

- Hand-write errors (no `thiserror`) and keep them free of input values. Keep `EncodingError` `#[non_exhaustive]`.
- Add no third-party encoding crate. A new encoding is a new submodule plus a `SPEC.md` entry.
