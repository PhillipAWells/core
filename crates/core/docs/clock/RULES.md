# clock: maintenance rules

Contract: `SPEC.md`. Files: `src/clock/mod.rs` (trait, pointer impls), `manual.rs`, `system.rs`, `iso.rs`. Tests: `tests/clock.rs`.

- Give `Clock` no `Send + Sync` supertraits. `SharedClock` is the marker trait for native boundaries; add no type alias for it.
- Keep `std::time::Instant` and `SystemTime` inside `system.rs`, compiled only when `target_arch != "wasm32"`. Use no threads.
- Keep `ManualClock` arithmetic saturating. Keep both of its timelines in one `Mutex`.
- Add no dependencies.
