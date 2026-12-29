# bson: maintenance rules

Contract: `SPEC.md`. Files: `src/bson/codec.rs`, `walk.rs`, `paths.rs`, `value.rs`, `limits.rs`, `error.rs`; typed layer (`bson-serde`): `typed/`, `bytes.rs`. Tests: unit tests beside the code and `tests/bson_*.rs` with the helpers in `tests/bson_support/` and the vectors in `tests/data/bson_*.txt`.

- Keep exactly one canonical byte form per document. Reject every other input; never repair it.
- `validate` and `decode` share one walker (`walk.rs`); add a byte rule there, with accept and reject vectors.
- A stored vector is part of the format: change one only with a deliberate format change.
- Every recursive walker stays bounded by `Limits::effective_max_depth()`, and every entry point takes `&Limits`.
- Errors and `Debug` output never contain a key, a value or an input byte.
- A new `BsonError` variant also needs its place in `variant_names` and in `kind()`.
- Keep the three read paths (`from_slice`, `from_document`, `from_value`) reporting the same error variant and accepting the same input; the differential tests compare them.
- Every `de::Error` method stays overridden, so no serde message can carry a key or a value.
- The `DateTime` marker name is repeated in `typed/marker.rs` and in the `serde(rename)` attributes of `typed/ser.rs`: change them together.
