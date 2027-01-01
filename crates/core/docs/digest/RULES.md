# digest: maintenance rules

Contract: `SPEC.md`. Files: `src/digest/sha256.rs`, `hmac.rs` (also `ct_eq`), `mod.rs` (hex helpers). Tests: `tests/digest.rs`, `tests/digest_vectors.rs`.

- Index nothing: read the message schedule through `get` and take blocks with `as_chunks`.
- Add no crypto crate and no SHA-1.
- Keep `digest` independent of `encoding`: the hex helpers stay behind `cfg(feature = "encoding")`.
- Keep `black_box` on the `ct_eq` accumulator; never return early from the comparison.
