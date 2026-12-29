# pawells-core: bson module Specification

Public-API specification and invariants for `pawells_core::bson`. See `README.md` for usage examples.

## Purpose

`pawells_core::bson` is a strict canonical BSON codec for payloads that cross a process boundary.

- A closed value model (`BsonValue`, `BsonDocument`) with exactly one canonical byte form per document.
- A strict, total decoder and a deterministic encoder.
- Byte-level validation without building a tree (`validate`).
- Byte-level path operations (`retain_paths`, `remove_paths`, `paths`) for hiding fields.

The module performs no I/O and holds no clock or entropy source.

## Contents

- [Feature and dependencies](#feature-and-dependencies)
- [Public API](#public-api)
- [Type table](#type-table)
- [Canonical rules](#canonical-rules)
- [Path operations](#path-operations)
- [Errors](#errors)
- [Resolved points](#resolved-points)
- [Invariants](#invariants)
- [Tests](#tests)
- [Scope](#scope)

## Feature and dependencies

- Feature `bson`, not on by default. It turns on the `thiserror` dependency and no other module.
- Feature `bson-serde` enables `bson` and the `serde` dependency; the typed layer it is meant for is not implemented yet.
- Builds on native targets and on `wasm32-unknown-unknown`.
- No `unsafe`; `clippy::unwrap_used`, `clippy::expect_used` and `clippy::indexing_slicing` are denied outside tests.

## Public API

```rust
pub enum BsonValue {
    Null, Bool(bool), Int(i64), Double(f64), String(String),
    Binary(Vec<u8>), DateTime(i64), Array(Vec<BsonValue>), Document(BsonDocument),
}
pub struct BsonDocument(/* BTreeMap<String, BsonValue> */);

#[non_exhaustive]
pub struct Limits { pub max_bytes: usize /* 1 MiB */, pub max_depth: usize /* 32 */, pub max_elements: usize /* 65 536 */ }
impl Limits {
    pub const DEFAULT: Limits;                                             // same value as Limits::default(), usable in const fn
    pub const fn with_max_bytes(self, max_bytes: usize) -> Self;
    pub const fn with_max_depth(self, max_depth: usize) -> Self;
    pub const fn with_max_elements(self, max_elements: usize) -> Self;
    pub const fn effective_max_depth(&self) -> usize;                      // min(max_depth, MAX_DEPTH_CEILING)
}
// `Limits` is `#[non_exhaustive]`: other crates build it from `Limits::default()` and the `with_*`
// methods (no struct literal, no `..base` update); the public fields stay readable.
pub const MAX_DEPTH_CEILING: usize = 128;

pub fn encode(doc: &BsonDocument, limits: &Limits) -> Result<Vec<u8>, BsonError>;
pub fn decode(bytes: &[u8], limits: &Limits) -> Result<BsonDocument, BsonError>;
pub fn validate(bytes: &[u8], limits: &Limits) -> Result<(), BsonError>;       // no tree allocation

pub struct PathSet;                                                            // set of field paths
pub fn retain_paths(bytes: &[u8], keep: &PathSet, limits: &Limits) -> Result<Vec<u8>, BsonError>;
pub fn remove_paths(bytes: &[u8], drop: &PathSet, limits: &Limits) -> Result<Vec<u8>, BsonError>;
pub fn paths(bytes: &[u8], limits: &Limits) -> Result<Vec<String>, BsonError>;  // every leaf and container path
```

- The listing is indicative of shape; `BsonDocument` and `PathSet` have the accessors and constructors shown in rustdoc.
- `DateTime` is epoch milliseconds.
- Every item has one public path; the module re-exports nothing of another crate. A public path is never renamed or removed after release.

## Type table

| BSON type | Accepted | Notes |
|---|---|---|
| 0x01 double | yes | finite only |
| 0x02 string | yes | valid UTF-8, length prefix and terminator exact |
| 0x03 document, 0x04 array | yes | array keys must be `"0"`, `"1"`, ... in order |
| 0x05 binary | yes | subtype 0x00 only |
| 0x08 boolean | yes | byte must be 0 or 1 |
| 0x09 UTC datetime | yes | epoch milliseconds |
| 0x0A null | yes | |
| 0x10 int32, 0x12 int64 | yes | canonical form is the smallest: an int64 holding an int32-range value is rejected (`NonCanonical`) |
| everything else (ObjectId, Decimal128, regex, JavaScript, timestamp, min/max, undefined, symbol, DBPointer, other binary subtypes) | no | `UnsupportedType`, value-free |

## Canonical rules

The decoder rejects and the encoder never produces any deviation from these rules.

- Document keys are sorted by UTF-8 byte order and contain no duplicates.
- Key rules: non-empty, at most 256 bytes, no NUL, no `.`, not starting with `$`.
- Signed zero: `-0.0` and `0.0` are distinct values with distinct byte forms (the sign bit); both are accepted by the encoder, `decode` and `validate`, and each round-trips to its own bytes. `BsonValue` equality compares `Double` payloads bitwise (`f64::to_bits`), so `Double(0.0) != Double(-0.0)` and equal values always have equal bytes. `BsonValue` and `BsonDocument` implement `PartialEq` only.
- The length prefix equals the slice length and no trailing bytes follow.
- Depth is at most `Limits::effective_max_depth()`: `max_depth` (default 32), clamped to `MAX_DEPTH_CEILING` (128); size is at most `Limits::max_bytes` (default 1 MiB).
- The decoder is strict and total: no input panics, allocates more than in proportion to the input (bounded by `max_bytes` and `max_elements`) or recurses past the depth limit.
- Documents with a fixed key order are outside this module's model: it always sorts keys, and a caller that needs a fixed order owns that schema and uses this module only for validation and scalar encoding.

## Path operations

`retain_paths` and `remove_paths` operate on bytes and re-emit canonical bytes without building a tree. They are the field-hiding primitive: the caller plans the `PathSet` and applies it to the bytes.

- A path uses `.` separators. A path covering a container covers its descendants.
- Array elements are addressed with `[]` (`items[].price`).
- Unlisted paths under `retain_paths` are dropped (fail closed).
- `remove_paths` is a deny list: it removes exactly the listed paths. A path without `[]` does not reach into array elements, so `"a.secret"` leaves a `secret` inside the elements of an array `a` and only `"a[].secret"` removes it. For confidentiality use `retain_paths` (an allow list), not `remove_paths`.
- The result is canonical: running either operation on canonical input yields canonical output; projection is idempotent and the output is a path-subset of the input.

## Errors

`BsonError` is a coded, value-free enum (`#[non_exhaustive]`, `thiserror`). Each error carries a fixed reason; the variants of the byte rules (`Truncated`, `TrailingBytes`, `Malformed`, `UnsupportedType`, `NonCanonical`, `DuplicateKey`, `UnsortedKey`, `InvalidKey`, `InvalidUtf8`, `InvalidValue`, `DepthExceeded`, `SizeExceeded`) carry `offset: Option<usize>`: `Some` byte position, or `None` where no byte position exists. `Display` appends ` at byte N` only for `Some`. An error never carries data, keys or values. Kinds include `UnsupportedType`, `NonCanonical`, `Truncated`, `TrailingBytes`, `DuplicateKey`, `UnsortedKey`, `InvalidKey`, `InvalidUtf8`, `DepthExceeded`, `SizeExceeded` and `Conversion` (a fixed reason, returned, returned by `TryFrom<u64> for BsonValue` for a value above `i64::MAX`). This crate assigns no numeric error codes. `BsonError::kind()` returns the variant name in snake case (`truncated`, `invalid_path`, `unknown_variant` and so on) as a closed, value-free `&'static str` of 21 values.

The enum also has the variants `Custom`, `TypeMismatch`, `InvalidLength`, `MissingField { field: &'static str }`, `DuplicateField { field: &'static str }`, `UnknownField` and `UnknownVariant`. They are value-free, belong to the typed layer and are not produced by the codec.

## Resolved points

Where the contract above leaves a choice open, the implementation takes the most conservative reading:

- **Depth.** The root document is level 1; `max_depth` bounds the number of nested container levels including the root. At the default 32 a document may nest 31 containers inside the root. Arrays count as levels. A `max_depth` above `MAX_DEPTH_CEILING` (128) is clamped to it rather than rejected (`Limits::effective_max_depth`), so every recursive walker (encoder, decoder and `validate`, the path operations) is stack-bounded and returns `DepthExceeded` for deeper input. 128 levels fit the default thread stacks of native targets and `wasm32-unknown-unknown`.
- **`max_elements`.** Counts every element of every document and array, containers included. Default 65 536. `max_bytes` is checked against the whole input first, and against the output as the encoder writes.
- **Key rules.** Exactly the five rules listed under Canonical rules. Names such as `__proto__`, `constructor` and `prototype` are not special to this module.
- **Array keys.** Must be the canonical decimal index (`"0"`, `"1"`, ..., no sign, no leading zero) in order; any deviation is `NonCanonical`.
- **Error kinds.** Besides the kinds listed under Errors (an offset of `None` marks errors that have no byte position): `Malformed` (length prefix, terminator, boolean byte, type byte 0, string length), `InvalidValue` (non-finite double) and `InvalidPath`. An offset is the byte position in the input (the encoder reports its output position; `BsonDocument` key errors report `None`). The encoder checks a string or binary payload against `max_bytes` before copying it: when the output so far plus the payload (length prefix, bytes and terminator or subtype byte) passes `max_bytes`, it is `SizeExceeded` at the offset of the payload's length prefix; otherwise `max_bytes` is checked after each element and container is written, at the output length. A document whose declared length exceeds the slice is `Truncated`; one shorter than the slice is `TrailingBytes`.
- **Path syntax.** A path is `.`-separated segments; a segment is a document key followed by zero or more `[]`. Every key follows the key rules. Paths are at most 33 152 bytes (`MAX_DEPTH_CEILING` levels of a 256-byte key plus a `.` or `[]`, so every path that `paths` returns is accepted) and 512 tokens (at least `MAX_DEPTH_CEILING`) (`InvalidPath` otherwise). A path without `[]` never enters an array.
- **Path operations.** Both validate the input first and add one rule: a document key ending in `[]` is `InvalidKey`, because the path syntax cannot address it (`paths` applies the same rule). `retain_paths` keeps a listed path with its whole subtree, drops everything else, drops any container that ends up empty (array elements included) and renumbers surviving array elements; an empty set yields the empty document. `remove_paths` drops a listed path with its subtree, keeps containers that become empty and renumbers surviving array elements; as a deny list it reaches into array elements only through `[]` (see Path operations).
- **`paths`.** Returns every non-root value path, sorted and deduplicated (array elements share `[]`); every returned path is accepted by `PathSet`. A path is copied only the first time it is found, so the elements of an array cost no allocation after the first. The output is bounded by the input: the summed bytes of the returned paths may not exceed the input length times `Limits::effective_max_depth()`, otherwise `SizeExceeded { offset: None }` (a byte-level error anywhere in the input wins). A chain of 256-byte keys nested to that depth, the densest legitimate shape, stays under half the bound; a wide document under a deep prefix of long keys, whose paths repeat the prefix once per entry, exceeds it.
- **`Debug`.** `BsonValue`, `BsonDocument` and `PathSet` print variant names and lengths only; integers, booleans, doubles and datetimes print `<redacted>`.
- **Integer conversion.** `TryFrom<u64> for BsonValue` carries the value as `Int(i64)`; a value above `i64::MAX` is `BsonError::Conversion`. There are no `From` conversions into `BsonValue` or `BsonDocument`: values are built with the variants.

## Invariants

- `decode(encode(d)) == d` and `encode(decode(b)) == b` for every canonical `b`.
- `a == b` exactly when `encode(a) == encode(b)` for encodable documents (doubles compare bitwise).
- Exactly one byte form exists per document; any other accepted-looking input is rejected, never normalised.
- `validate(b)` succeeds exactly when `decode(b)` succeeds.
- No error or `Debug` output contains a key or a value.

## Tests

- Stored golden vectors: bytes for every accepted type and for every rejection (language-neutral, so a non-Rust codec can run them), including `double_negative_zero` (`-0.0` accepted with its own byte form).
- Mutation-based rejection: single-byte mutations of valid vectors never panic and are either rejected or decode to a different valid document.
- Fixed-seed property tests for round trip, canonical uniqueness and path-operation idempotence (`tests/bson_properties.rs`), using a SplitMix64 generator in `tests/bson_support/`. The golden vectors are `tests/data/bson_vectors.txt`, one `name | accept or reject:<variant> | hex` line each.
- Limits tests at the boundary (depth 32 and 33, `max_bytes`, `max_elements` including its default, zero limits on the encoder, the limits of the path operations), with the exact error of `validate`.
- `tests/bson_adversarial.rs`: nesting past `MAX_DEPTH_CEILING` with `max_depth = usize::MAX` on every entry point (byte-built inputs up to 10 000 levels), the longest paths at the ceiling, the `paths` output bound (a wide leaf under a deep prefix of 256-byte keys, a wide scalar array under the same prefix), 70 000 elements, huge and negative declared lengths, and a fixed-seed differential run of mutated inputs through `decode`, `validate` and the path operations.
- `tests/bson_typed_golden.rs` with `tests/data/bson_typed.txt` (`name | case | hex`): every vector is canonical (`decode` then `encode` equals the bytes) and equals a stored literal tree.
- Sentinel test: a recognisable value pushed through every error path never appears in output.
- A wasm32 build of the feature (`scripts/check.project.sh`).

## Scope

Not provided: BSON types outside the table, a streaming (incremental) decoder, JSON text, a TypeScript implementation (the golden vectors are the interoperability contract).
