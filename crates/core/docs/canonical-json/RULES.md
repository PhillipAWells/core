# canonical_json: maintenance rules

Contract: `SPEC.md`. Files: `src/canonical_json/parse.rs`, `number.rs`, `write.rs`, `error.rs`. Tests: `tests/canonical_json.rs`, `tests/canonical_json_vectors.rs`.

- The output is a fixed format that stored hashes and signatures depend on. Never change it for accepted input.
- Keep the output equal to `StableStringify` of the TypeScript package. Add a case to `testdata/vectors/canonical-json.json` for every change, and run both test suites.
- Keep the number literal until its range has been checked: a parser that returns floats has already rounded it.
- Take the digits of a float from `shortest`. `{:e}` alone rounds ties up, where RFC 8785 rounds to even.
- Add no dependency. A feature of `serde_json` that another crate turns on must not change the output.
