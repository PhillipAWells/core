# pawells-core: ids module

## Description

`pawells_core::ids` holds identifier types, the injected randomness port and a token grammar: `Id128`, `Uuid` (RFC 4122 v4), the sortable `TimeOrderedId`, `Entropy` with the deterministic `SeededEntropy`, and `TokenRule` / `validate_token` with the `define_token_type!` macro for validated newtypes. There is no OS entropy and `getrandom` is not linked; native and browser adapters implement `Entropy` elsewhere. See [`SPEC.md`](./SPEC.md) for the contract.

## Usage

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["ids"] }
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage). `4.0.0-dev.2` is the next dev build and is not published yet.

```rust
use pawells_core::ids::{SeededEntropy, TimeOrderedId, Uuid};

// Inject entropy: a seeded source in tests, an OS source in production.
let entropy = SeededEntropy::new(1);

let uuid = Uuid::v4(&entropy);
assert_eq!(uuid.version(), 4);
let token = uuid.simple(); // 32 lowercase hex digits, valid in a subject token
assert_eq!(Uuid::parse_simple(&token)?, uuid);

// Strict RFC 9562 parsing rejects the nil UUID, other variants and versions outside 1 to 8.
assert_eq!(Uuid::parse_rfc9562(&uuid.to_string())?, uuid);
assert_eq!(Uuid::try_from_id128(uuid.as_id128())?, uuid);
assert!(Uuid::parse_rfc9562("00000000-0000-0000-0000-000000000000").is_err());

let run = TimeOrderedId::new(1_700_000_000_000, &entropy)?;
assert_eq!(run.to_string().len(), 26);
assert_eq!(run.unix_ms(), 1_700_000_000_000);
# Ok::<(), pawells_core::ids::IdError>(())
```

Token newtypes:

```rust
use pawells_core::ids::TokenRule;

pawells_core::define_token_type! {
    /// A plugin identifier: `[a-z][a-z0-9_]{0,63}`.
    pub struct PluginId, TokenRule::IDENT
}

let id: PluginId = "image_resize".parse()?;
assert_eq!(id.as_str(), "image_resize");
assert!(PluginId::new("Image").is_err());
# Ok::<(), pawells_core::ids::TokenError>(())
```

## API

| Item | Description |
|---|---|
| `Id128` | 16 bytes; `from_bytes`, `as_bytes`, `to_bytes`, `to_u128`, `to_hex`, `parse_hex` (lowercase only); `From<[u8;16]>`, `From<u128>`. |
| `Uuid`, `UuidVariant` | `parse` (hyphenated or 32 digits, either case), `parse_simple` (32 lowercase), `parse_rfc9562` and `parse_simple_rfc9562` (strict: not nil, variant `10xx`, version 1 to 8), `try_from_id128` (same checks), `from_id128`, `from_bytes`, `as_id128`, `as_bytes`, `simple`, `Display` (hyphenated), `version`, `variant`, `v4(&dyn Entropy)`, `try_v4(&dyn CryptoEntropy)`, `NIL`. |
| `TimeOrderedId` | 48-bit Unix ms + 80 random bits; `new`, `from_parts`, `from_id128`, `as_id128`, `unix_ms`, `to_hex`, `parse`, `parse_hex`; `Display` is 26 lowercase base-32 characters. Sorts by time. |
| `Entropy`, `SeededEntropy` | `fill(&self, &mut [u8])`, the fallible `try_fill` (default: `fill`, then `Ok`), `unit_f64`; SplitMix64 source for tests (not for secrets). No `Send + Sync` supertraits. |
| `CryptoEntropy`, `EntropyError` | Marker for sources fit for keys, nonces and tokens (`SeededEntropy` is not one); the value-free error of `try_fill`. |
| `SharedEntropy` | Marker trait `Entropy + Send + Sync` with a blanket impl; take `Arc<dyn SharedEntropy>` to share a source across threads. |
| `TokenRule`, `Class`, `validate_token` | Grammar with `IDENT`, `SUBJECT_TOKEN`, `UUID32` constants. |
| `define_token_type!` | Macro generating a validated newtype (`new`, `as_str`, `Display`, `FromStr`). |
| `IdError`, `TokenError` | `#[non_exhaustive]`, never contain the input. |

## Development

```bash
cargo test -p pawells-core --no-default-features --features ids
cargo clippy -p pawells-core --all-targets --no-default-features --features ids
```

## License

MIT; see [LICENSE](../../LICENSE).
