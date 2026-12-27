# ids: maintenance rules

Contract: `SPEC.md`. Files: `src/ids/entropy.rs`, `id128.rs`, `uuid.rs`, `time_ordered.rs`, `token.rs`, `error.rs`. Tests and stored vectors: `tests/ids.rs`.

- Give `Entropy` no `Send + Sync` supertraits (`SharedEntropy` carries the bounds; no alias).
- Never read OS entropy here or depend on `getrandom`.
- Never implement `CryptoEntropy` for `SeededEntropy`. Security-relevant generation takes `&dyn CryptoEntropy` and calls `try_fill`.
- Treat `Entropy`, `CryptoEntropy` and `EntropyError` as public ports that code outside this crate implements.
- Do not change the `SeededEntropy` algorithm or byte order, or the `TimeOrderedId` base-32 alphabet: stored ids depend on them.
- Keep `Id128::parse_hex` lowercase-only and `Uuid::parse` lenient.
- Keep `Uuid::parse_rfc9562`, `parse_simple_rfc9562` and `try_from_id128` as the only checked entry points. Do not check in the lenient parsers or `From<Id128> for Uuid`, and do not add `TryFrom<Id128> for Uuid`.
- Hand-write errors and keep them free of input values.
- Index nothing at runtime; constant indices into fixed arrays are fine.
