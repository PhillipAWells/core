# testing: maintenance rules

Contract: `SPEC.md`. Files: `src/testing/block_on.rs`, `temp_dir.rs`, `rng.rs`, `property.rs`, `sentinel.rs`, `golden.rs`, `report.rs`, `manual_timer.rs`. Tests: `tests/testing.rs`, and `tests/resilience_timer.rs` for `ManualTimer`.

- The helpers are assertions and panic by design. Document each panicking public function under `# Panics`.
- Depend on no other feature. The exception is `ManualTimer`, compiled only with `testing`, `resilience` and `clock`.
- `ManualTimer` wakes sleepers in deadline order, ties in creation order. A dropped sleeper never wakes.
- Keep `TempDir` dependency-free and behind `cfg(not(target_arch = "wasm32"))`.
- A sentinel failure never prints the sentinel or the haystack.
- Do not set environment variables in tests; test the golden update path with `check_str(.., update = true)`.
- Do not regenerate `tests/data/testing_golden.{txt,bin}` without a reason.
