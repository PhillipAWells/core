# pawells-core-native

## Description

`pawells-core-native` holds the operating-system adapters for [`pawells-core`](../core/README.md). Each one is a module behind a Cargo feature; none is on by default.

| Feature | Module | Purpose |
|---|---|---|
| `clock` | `pawells_core_native::clock` | `SystemClock`, the operating-system implementation of `pawells_core::clock::Clock`. |
| `entropy` | `pawells_core_native::entropy` | Operating-system randomness. See [entropy](docs/entropy.md). |
| `http-client` | `pawells_core_native::http_client` | A blocking HTTP client; `https` also needs `tls`. See [http-client](docs/http-client.md). |
| `scratch` | `pawells_core_native::scratch` | `ScratchDir`: a uniquely named directory removed recursively on drop, with `keep`. |
| `testing` | `pawells_core_native::testing` | Golden-file comparison and `TempDir`, for tests. |
| `tls` | `pawells_core_native::tls` | `rustls` configuration builders. See [tls](docs/tls.md). |

The `entropy`, `http-client` and `tls` features are declared but not implemented yet; their documents do not exist yet either.

See [SPEC.md](SPEC.md) for the contracts.

## Usage

The crate is not published to crates.io. Add it as a Git dependency, with the same tag as `pawells-core`, or Cargo builds two copies of `pawells-core` whose traits do not match:

```toml
[dependencies]
pawells-core = { git = "https://github.com/PhillipAWells/core", tag = "v4.0.0-dev.2", features = ["resilience"] }
pawells-core-native = { git = "https://github.com/PhillipAWells/core", tag = "v4.0.0-dev.2", features = ["clock"] }
```

`v4.0.0-dev.2` is the next dev build and is not tagged yet.

```rust
# #[cfg(not(feature = "clock"))]
# fn main() {}
# #[cfg(feature = "clock")]
# fn main() {
use pawells_core::clock::Clock;
use pawells_core_native::clock::SystemClock;

assert!(SystemClock.now_millis() > 0);
# }
```

## Development

```bash
sh scripts/check.sh   # from the repository root
```

## License

MIT; see [LICENSE](./LICENSE).
