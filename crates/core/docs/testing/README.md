# pawells-core: testing module

## Description

`pawells_core::testing` is the shared test support: a minimal executor, a fixed-seed generator and property loop, golden-file comparison, secret-leak assertions and a contract-suite report, plus `ManualTimer` when `clock` and `resilience` are also enabled. It has no dependencies and builds for `wasm32-unknown-unknown`, although the golden helpers need a file system to do anything useful. Its helpers panic on failure by design; use it from tests only. See [`SPEC.md`](./SPEC.md) for the contract.

## Usage

```toml
[dev-dependencies]
pawells-core = { git = "https://github.com/PhillipAWells/core", tag = "v4.0.0-dev.2", features = ["testing"] }
```

`v4.0.0-dev.2` is the next dev build and is not tagged yet.

```rust
use pawells_core::testing::{ContractReport, XorShift, assert_no_sentinel, block_on, property};

// Run an async function without a runtime.
assert_eq!(block_on(async { 20 + 22 }), 42);

// A reproducible property loop.
property::check(0x5EED, 200, |rng: &mut XorShift| {
    let n = rng.below(100);
    if n < 100 { Ok(()) } else { Err(format!("out of range: {n}")) }
});

// A secret must not reach rendered text.
assert_no_sentinel("password=[redacted]", "hunter2");

// A contract suite records every check instead of stopping at the first failure.
let mut report = ContractReport::new("example");
report.pass("insert");
report.check("lookup", Ok(()));
report.assert_success();
```

Golden files: `golden::assert_str("tests/data/render.txt", &output)` compares with the stored file. Run the tests with `PAWELLS_UPDATE_GOLDEN=1` to rewrite it after a deliberate change, then review the diff. Text comparison ignores `\r\n` versus `\n`.

## API

| Item | Description |
|---|---|
| `block_on(future)` | Polls with a no-op waker until ready; panics after `MAX_POLLS` polls (`block_on_bounded` takes the budget). Futures that need a real wake-up are not supported. |
| `poll_interleaved(a, b)` | Polls `a` then `b` alternately; returns both outputs. Panics after `MAX_POLLS` rounds (`poll_interleaved_bounded` takes the budget). |
| `XorShift` | xorshift64 with `new(seed)`, `next_u64`, `next_u32`, `below`, `next_f64`, `next_bool`, `fill_bytes`, `bytes`. |
| `property::check(seed, cases, f)` | Runs `f(&mut XorShift) -> Result<(), String>`; the panic names seed and case. |
| `assert_no_sentinel(haystack, sentinel)` | Panics, without printing either string, when the sentinel occurs. |
| `assert_no_sentinels(haystack, &[..])`, `assert_error_no_sentinels(error, &[..])` | The same check for several sentinels; the message names the sentinel's index. |
| `poll_once(future.as_mut())` | One poll of a pinned future with a no-op waker. |
| `TempDir::new(label)`, `TempDir::with_options(label, &TempDirOptions)` (not wasm32) | A unique scratch directory that derefs to `Path` and is removed on drop. Options: `base(dir)`, `exact_name(name)` (fixed directory name), `fail_if_exists(bool)` (default reuse; matters only with `exact_name`), `private(bool)` (Unix mode `0700`). |
| `debug_text`, `assert_debug_no_sentinel` | Both `Debug` renderings of a value. |
| `error_text`, `assert_error_no_sentinel` | `Display` and `Debug` of an error and its `source` chain. |
| `golden::{assert_str, assert_bytes, check_str, check_bytes, diff_str, diff_bytes}` | Stored-output comparison with the `PAWELLS_UPDATE_GOLDEN` opt-in. |
| `ManualTimer` (needs `testing`, `resilience`, `clock`) | A `resilience::Timer` on a shared `ManualClock`: `new(Arc<ManualClock>)`, `advance(by)`, `wake_due()`, `pending()`, `clock()`. Sleepers wake in deadline order, ties in creation order; a dropped sleeper never wakes. |
| `ContractReport`, `ContractOutcome` | Ordered pass/fail list: `pass`, `fail`, `check`, `passed`, `failed`, `is_success`, `assert_success`. |

## Development

```bash
cargo test -p pawells-core --no-default-features --features testing
cargo test -p pawells-core --no-default-features --features testing,clock
cargo test -p pawells-core --no-default-features --features testing,resilience,clock
cargo clippy -p pawells-core --all-targets --no-default-features --features testing
```

## License

MIT; see [LICENSE](../../LICENSE).
