# http: maintenance rules

Contract: `SPEC.md`. Files: `src/http/head.rs`, `headers.rs`, `body.rs`, `decoder.rs`, `upgrade.rs`, `limits.rs`, `error.rs`, `observer.rs`. Tests: unit tests beside the code and `tests/http_*.rs` with the helpers in `tests/http_support/`.

- Stay sans-io: no sockets, timers, threads or async runtime.
- Every parser and decoder takes `Limits`; reject an excess before buffering it.
- Decoding must not depend on how the input is split. Cover a new rule in `tests/http_split.rs`.
- A change to a framing or smuggling guard needs a rejection test through both `parse` and the decoders.
- Errors are fixed reasons: never put input bytes into an `Error`, and keep credential fields redacted in `Debug`.
- A new `Error` variant also needs its entry in `observer.rs` (`KINDS`, `kind_index`, `KIND_COUNT`) and in the SPEC.
- Do not add SHA-1 or base64 code for the upgrade handshake; the caller computes the accept key.
- The golden literals in `tests/http_golden.rs` are wire bytes: change one only with a deliberate format change.
