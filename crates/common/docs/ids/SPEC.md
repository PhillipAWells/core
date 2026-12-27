# pawells-common: ids module Specification

Public-API specification and invariants for `pawells_common::ids`. See `README.md` for usage.

## Purpose

Identifier values, injected randomness and a token grammar. Pure, dependency-free and wasm32-compatible. No operating-system entropy; `getrandom` is not linked.

## Public API

```rust
pub trait Entropy {   // no Send + Sync; impl for &E, Box<E>, Arc<E>
    fn fill(&self, dest: &mut [u8]);
    fn try_fill(&self, dest: &mut [u8]) -> Result<(), EntropyError> { self.fill(dest); Ok(()) }
    fn unit_f64(&self) -> f64 { .. }
}
pub trait SharedEntropy: Entropy + Send + Sync {}   // blanket impl for every Entropy + Send + Sync + ?Sized
pub trait CryptoEntropy: Entropy {}   // marker, implemented by hand for unpredictable sources; forwarded for &E, Box<E>, Arc<E>
#[non_exhaustive] pub struct EntropyError;   // Debug, Clone, Copy, Eq, Hash, Default, Display, Error; new()
pub struct SeededEntropy { .. }   // Debug; new(seed: u64), next_u64(&self)

pub struct Id128([u8; 16]);   // Copy, Eq, Hash, Ord, Default; Display = 32 lowercase hex
pub struct Uuid(Id128);       // Copy, Eq, Hash, Ord, Default; NIL; Display = hyphenated lowercase
pub enum UuidVariant { Ncs, Rfc4122, Microsoft, Future }   // non_exhaustive
// Uuid::v4(&dyn Entropy) -> Uuid; Uuid::try_v4(&dyn CryptoEntropy) -> Result<Uuid, EntropyError>
pub struct TimeOrderedId(Id128);   // Copy, Eq, Hash, Ord, Default; MAX_UNIX_MS = 2^48 - 1

pub struct Class(u8);   // NONE, LOWER, UPPER, DIGIT, UNDERSCORE, HYPHEN, DOT, HEX_LETTER; or(), contains(u8)
pub struct TokenRule { pub first: Class, pub rest: Class, pub min: usize, pub max: usize }   // IDENT, SUBJECT_TOKEN, UUID32
pub fn validate_token(s: &str, rule: TokenRule) -> Result<(), TokenError>;
macro_rules! define_token_type { ($(#[$meta])* $vis struct $name, $rule) }   // exported at the crate root

pub enum IdError { InvalidLength { length }, InvalidCharacter { index }, OutOfRange, TimestampOutOfRange, NilUuid, UnsupportedUuidVariant, UnsupportedUuidVersion }   // non_exhaustive
pub enum TokenError { TooShort { min, length }, TooLong { max, length }, InvalidFirst, InvalidCharacter { index } }   // non_exhaustive
```

Methods are listed in the README table; every public item has rustdoc.

## Behaviour

- `Entropy::fill` overwrites the whole slice. `unit_f64` is `(random 53 bits) / 2^53`, in `[0, 1)`. `Entropy` has no `Send + Sync` supertraits; `SharedEntropy` is the `Send + Sync` form that a native crate takes at its boundary (`Arc<dyn SharedEntropy>`). It exists on every target; a non-`Send` source does not implement it. `Arc<dyn SharedEntropy>` coerces to `Arc<dyn Entropy>` and `Arc<dyn Entropy + Send + Sync>`. There is no `ArcEntropy` alias.
- `SeededEntropy` is SplitMix64: the state advances by `0x9E3779B97F4A7C15` per word. `fill` writes successive words little-endian; a final partial group takes the leading bytes of one more word. Seed 0 yields `e220a8397b1dcdaf`, `6e789e6aa1b965f4`, `06c45d188009454f`, `f88bb8a8724c81ec`. State is atomic (`Send + Sync`); concurrent use is race-free but its interleaving is not deterministic. Not suitable for secrets: it does not implement `CryptoEntropy`.
- `try_fill` is the fallible form of `fill`: the default delegates to `fill` and returns `Ok(())`; a source that can fail (such as an OS source) overrides it and returns `EntropyError` instead of aborting. On `Err` the buffer contents are unspecified. Key, nonce and token code calls `try_fill` on a `&dyn CryptoEntropy`, so a deterministic source cannot be passed. `Uuid::try_v4` is that path for UUIDs; `Uuid::v4` keeps the infallible `fill` for any `Entropy`.
- `Id128`: `to_hex` / `Display` is 32 lowercase digits; `parse_hex` accepts exactly that text and nothing else. `Ord` is big-endian byte order, equal to `u128` order. `to_u128` / `From<u128>` are big-endian.
- `Uuid::parse` accepts the 8-4-4-4-12 form or 32 digits, hex digits of either case; `Uuid::parse_simple` accepts only 32 lowercase digits (the subject-token form). `v4` sets version `4` and variant `10`; `version` and `variant` read the bits without validating them. The 32-digit form is the only form valid in a subject token.
- Strict RFC 9562 forms sit next to the lenient ones; they accept only a UUID that is not nil, has variant bits `10xx` and a version in 1 to 8:

  | Entry point | Text accepted | Checked afterwards |
  |---|---|---|
  | `Uuid::parse` | 8-4-4-4-12 or 32 digits, either case | nothing |
  | `Uuid::parse_simple` | 32 lowercase digits | nothing |
  | `Uuid::parse_rfc9562` | 8-4-4-4-12 only, either case | nil, variant, version |
  | `Uuid::parse_simple_rfc9562` | 32 lowercase digits | nil, variant, version |
  | `Uuid::try_from_id128(Id128)` | (bytes) | nil, variant, version |
  | `From<Id128> for Uuid`, `from_id128` | (bytes) | nothing |

  Text errors of the lenient parsers (`InvalidLength`, `InvalidCharacter`) come first; a wrong length for the form is `InvalidLength`. Then the checks run in this order: `NilUuid`, `UnsupportedUuidVariant` (variant not `10xx`), `UnsupportedUuidVersion` (version 0 or 9 to 15). The max UUID has variant bits `111x` and is reported as `UnsupportedUuidVariant`. No `TryFrom<Id128> for Uuid` exists: it would conflict with `From<Id128> for Uuid` through the standard blanket `TryFrom` impl.
- `TimeOrderedId`: bytes 0..6 hold Unix milliseconds big-endian, bytes 6..16 are random. `Display` is 26 characters of the alphabet `0123456789abcdefghjkmnpqrstvwxyz` (ASCII-ordered, so text order equals id order); the value is read as 130 bits with two leading zero bits, so the first character is at most `7`. `parse` is lowercase only and rejects a first character above `7` with `OutOfRange`. Ids in the same millisecond order by their random part. The hex form also sorts by time. A timestamp above `MAX_UNIX_MS` is `TimestampOutOfRange`.
- `validate_token`: checks length (`TooShort`, `TooLong`), then the first character (`InvalidFirst`), then the rest (`InvalidCharacter` with the byte offset). Characters are ASCII; any non-ASCII byte is outside every class. An empty token is valid only when `min` is 0.
  - `IDENT` is `[a-z][a-z0-9_]{0,63}`; `SUBJECT_TOKEN` is `[a-z0-9_]{1,64}`; `UUID32` is `[0-9a-f]{32}`.
- `define_token_type!` generates a `String` newtype with `RULE`, `new(impl Into<String>)`, `as_str`, `into_string`, `Display`, `FromStr`, `AsRef<str>` and derived `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`, `PartialOrd`, `Ord`. The only constructor validates.
- `Id128` offers `From<u128>` / `to_u128` only; a consumer keeps its own integer entity id types.
- Errors are hand-written and never contain the rejected text.

## Not provided

No `Corr` type (a correlation id belongs to the consumer, built with `define_token_type!` or `Uuid`), no OS entropy (OS and browser entropy adapters belong to the consumer), no UUID generator other than version 4 (the strict parsers accept versions 1 to 8).
