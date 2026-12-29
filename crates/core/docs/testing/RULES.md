# testing: maintenance rules

Contract: `SPEC.md`. Files: `src/testing/block_on.rs`, `rng.rs`, `property.rs`, `sentinel.rs`, `report.rs`, `manual_timer.rs`. Tests: `tests/testing.rs`, and `tests/resilience_timer.rs` for `ManualTimer`.

- The helpers are assertions and panic by design. Document each panicking public function under `# Panics`.
- Depend on no other feature. The exception is `ManualTimer`, compiled only with `testing`, `resilience` and `clock`.
- `ManualTimer` wakes sleepers in deadline order, ties in creation order. A dropped sleeper never wakes.
- Put nothing here that needs a file system or the environment; it belongs in `crates/core-native`.
- A sentinel failure never prints the sentinel or the haystack.
