# pawells-core-native: entropy module

Random bytes from the operating system, in `pawells_core_native::entropy` behind the `entropy` feature. `OsEntropy` implements the `Entropy` and `CryptoEntropy` ports of `pawells_core::ids`. The feature turns on `pawells-core/ids`, `getrandom` and `thiserror`.

## Usage

```rust
use pawells_core::ids::{Entropy, Uuid};
use pawells_core_native::entropy::OsEntropy;

// Probe the operating-system source once at start-up. `new` is the only constructor.
let entropy = OsEntropy::new()?;

// Fallible form.
let mut key = [0u8; 16];
entropy.try_fill(&mut key)?;

// Trait form, shared across threads. `fill` aborts the process if the operating system keeps
// failing; it never panics and never returns zeros.
let shared: Box<dyn Entropy + Send + Sync> = Box::new(entropy);
let mut id = [0u8; 8];
shared.fill(&mut id);

// Code that needs a source fit for secrets accepts `OsEntropy`.
let uuid = Uuid::try_v4(&entropy);
assert!(uuid.is_ok());
# Ok::<(), pawells_core_native::entropy::EntropyError>(())
```

## Contract

All items are exported from `pawells_core_native::entropy`.

- `OsEntropy`: a stateless, `Copy`, `Send + Sync` handle over `getrandom::fill`. The `Entropy` trait has no `Send + Sync` supertrait, so hold it as `dyn Entropy + Send + Sync` to share it.
- `OsEntropy::new() -> Result<OsEntropy, EntropyError>`: probes the operating-system source once. It is the only constructor; there is no `Default`, because a default could not probe. Call `new` at start-up so that a broken source is reported there as an error, before `Entropy::fill` would have to abort the process.
- `OsEntropy::try_fill(&self, &mut [u8]) -> Result<(), EntropyError>`: fills the whole slice or reports failure, with one attempt and no retry. An empty slice succeeds. After an error the slice contents are unspecified.
- `Entropy::try_fill` is overridden: the same single attempt, with the error mapped to `pawells_core::ids::EntropyError`. Through the trait (`&dyn Entropy`, `&dyn CryptoEntropy`, `Arc<dyn SharedEntropy>`) a failing source is returned as an error and never aborts. Method-call syntax on an `OsEntropy` value picks the inherent method; a trait object or generic code picks the trait method.
- `CryptoEntropy`: the operating-system source is fit for keys, nonces and tokens.
- `Entropy::fill` cannot report failure. It tries the operating system up to three times; if all fail it calls `std::process::abort`. It never panics, never leaves zeros as random bytes and never falls back to a weaker source.
- `EntropyError`: `#[non_exhaustive]`, `Debug + Clone + Copy + PartialEq + Eq`; one variant, `Unavailable`, with a fixed message and no operating-system detail.

## Tests

Unit tests in `src/entropy.rs` cover the trait contract (distinct fills, the whole slice filled, the empty slice, a shared trait object). The retry and failure paths are tested with an injected failing source.
