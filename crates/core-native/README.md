# pawells-core-native

## Description

`pawells-core-native` holds the operating-system adapters for [`pawells-core`](https://github.com/PhillipAWells/core/blob/main/crates/core/README.md). Each one is a module behind a Cargo feature; none is on by default.

| Feature | Module | Purpose |
|---|---|---|
| `clock` | `pawells_core_native::clock` | `SystemClock`, the operating-system implementation of `pawells_core::clock::Clock`. |
| `entropy` | `pawells_core_native::entropy` | Operating-system randomness. See [entropy](docs/entropy.md). |
| `http-client` | `pawells_core_native::http_client` | A blocking HTTP client; `https` also needs `tls`. See [http-client](docs/http-client.md). |
| `scratch` | `pawells_core_native::scratch` | `ScratchDir`: a uniquely named directory removed recursively on drop, with `keep`. |
| `testing` | `pawells_core_native::testing` | Golden-file comparison and `TempDir`, for tests. |
| `tls` | `pawells_core_native::tls` | `rustls` configuration builders. See [tls](docs/tls.md). |

See [SPEC.md](SPEC.md) for the contracts.

## Usage

The crate is published to a public Cargo registry, not to crates.io. Add the registry to your project; it needs no token:

```toml
# .cargo/config.toml
[registries.pawells]
index = "sparse+https://cargo-registry.pragma-once.net/"
```

Then add both crates at the same version, because `pawells-core-native` requires exactly its own version of `pawells-core`:

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["resilience"] }
pawells-core-native = { version = "4.0.0-dev.2", registry = "pawells", features = ["clock"] }
```

The requirement accepts later dev builds and releases of the same major version too. Cargo matches a pre-release only when the requirement names one.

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
