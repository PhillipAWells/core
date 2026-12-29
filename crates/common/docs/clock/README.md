# pawells-common: clock module

## Description

`pawells_common::clock` is injected time. Code that reads the time takes a `Clock` rather than calling `std::time`, so tests control time and the same code builds for `wasm32-unknown-unknown`. See [`SPEC.md`](./SPEC.md) for the contract.

`Clock` has no `Send + Sync` supertraits. `SharedClock` is `Clock + Send + Sync`, implemented automatically for every clock that has the bounds; a native crate that shares one clock across threads takes `Arc<dyn SharedClock>`. It coerces to `Arc<dyn Clock>` and `Arc<dyn Clock + Send + Sync>`. A clock that is not `Send + Sync` does not implement it.

## Usage

```toml
[dependencies]
pawells-common = { git = "https://github.com/PhillipAWells/foundation", tag = "v4.0.0", features = ["clock"] }
```

```rust
use std::time::Duration;
use pawells_common::clock::{Clock, ManualClock};

let clock = ManualClock::new(2_000_000_000);
let started = clock.monotonic_nanos();
clock.advance(Duration::from_secs(3));
assert_eq!(clock.monotonic_nanos() - started, 3_000_000_000);
assert_eq!(clock.now_millis(), 5_000);

// Wall time can be set; the monotonic timeline never goes back.
clock.set_unix_nanos(0);
assert_eq!(clock.monotonic_nanos() - started, 3_000_000_000);
```

On native targets `SystemClock` reads the operating system:

```rust
# #[cfg(not(target_arch = "wasm32"))] {
use pawells_common::clock::{Clock, SystemClock};
assert!(SystemClock.now_millis() > 0);
# }
```

## API

| Item | Description |
|---|---|
| `Clock` | `now_unix_nanos() -> i64`, `monotonic_nanos() -> u64`, default `now_millis() -> i64`. Object safe; also implemented for `&C`, `Box<C>` and `Arc<C>`. |
| `SharedClock` | Marker trait `Clock + Send + Sync` with a blanket impl; exists on every target. |
| `ManualClock` | Deterministic, atomic, `Send + Sync`: `new(unix_nanos)`, `advance(Duration)`, `set_unix_nanos(i64)`. |
| `SystemClock` | The OS clock; not compiled on wasm32. |

## Development

```bash
cargo test -p pawells-common --no-default-features --features clock
cargo clippy -p pawells-common --all-targets --no-default-features --features clock
```

## License

MIT; see [LICENSE](../../LICENSE).
