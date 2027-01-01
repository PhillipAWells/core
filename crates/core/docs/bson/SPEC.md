# pawells-core: bson module Specification

Public-API specification and invariants for `pawells_core::bson`. See `README.md` for usage examples.

## Purpose

`pawells_core::bson` is a strict canonical BSON codec for payloads that cross a process boundary.

- A closed value model (`BsonValue`, `BsonDocument`) with exactly one canonical byte form per document.
- A strict, total decoder and a deterministic encoder.
- Byte-level validation without building a tree (`validate`).
- Byte-level path operations (`retain_paths`, `remove_paths`, `paths`) for hiding fields.
- An optional typed layer behind the `bson-serde` feature that maps Rust types to the same closed value model, with one canonical byte form.

The module performs no I/O and holds no clock or entropy source.

## Contents

- [Features and dependencies](#features-and-dependencies)
- [Public API](#public-api)
- [Type table](#type-table)
- [Canonical rules](#canonical-rules)
- [Path operations](#path-operations)
- [Typed (serde) layer](#typed-serde-layer)
- [Errors](#errors)
- [Resolved points](#resolved-points)
- [Invariants](#invariants)
- [Tests](#tests)
- [Scope](#scope)

## Features and dependencies

- Feature `bson`, not on by default. It turns on the `thiserror` dependency and no other module.
- Feature `bson-serde` is the typed layer. It enables `bson` and the `serde` dependency (without `derive`). It only adds items (the functions, `DateTime`, `bytes` and trait impls below); every `BsonError` variant exists with or without it.
- Builds on native targets and on `wasm32-unknown-unknown` with the same public surface.
- Library code never uses serde derive.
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

With feature `bson-serde`:

```rust
pub fn to_value<T: Serialize + ?Sized>(value: &T, limits: &Limits) -> Result<BsonValue, BsonError>;
pub fn to_document<T: Serialize + ?Sized>(value: &T, limits: &Limits) -> Result<BsonDocument, BsonError>;
pub fn to_vec<T: Serialize + ?Sized>(value: &T, limits: &Limits) -> Result<Vec<u8>, BsonError>;
pub fn from_value<'de, T: Deserialize<'de>>(value: &'de BsonValue, limits: &Limits) -> Result<T, BsonError>;
pub fn from_document<'de, T: Deserialize<'de>>(doc: &'de BsonDocument, limits: &Limits) -> Result<T, BsonError>;
pub fn from_slice<'de, T: Deserialize<'de>>(bytes: &'de [u8], limits: &Limits) -> Result<T, BsonError>;

pub struct DateTime(/* i64 epoch milliseconds */);   // Copy, Eq, Ord, Hash; from_millis, millis
pub mod bytes { /* serialize, deserialize for #[serde(with = "pawells_core::bson::bytes")] */ }
// Serialize + Deserialize for BsonValue, BsonDocument, DateTime;
// serde::ser::Error + serde::de::Error for BsonError
```

- Every entry point takes `&Limits` as its last argument.
- The `Serializer`, `Deserializer` and the byte cursor are private; only the functions, `DateTime` and `bytes` are public.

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
- Signed zero: `-0.0` and `0.0` are distinct values with distinct byte forms (the sign bit); both are accepted by the encoder, `decode`, `validate` and `from_slice`, and each round-trips to its own bytes. `BsonValue` equality compares `Double` payloads bitwise (`f64::to_bits`), so `Double(0.0) != Double(-0.0)` and equal values always have equal bytes. `BsonValue` and `BsonDocument` implement `PartialEq` only.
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

## Typed (serde) layer

Feature `bson-serde`. Strict canonical BSON is the contract: `tests/data/bson_vectors.txt` is the interoperability contract and needs no typed layer. BSON types outside the type table are not representable on the typed path: there is no marker or serde type for them.

### Paths

- Write: `to_value`, `to_document` and `to_vec` build a `BsonValue` tree (struct fields arrive in declaration order and output is sorted, so buffering is required), then the existing `encode` produces every byte. There is one byte writer. Each map key is checked against the key rules once, before its value is serialized.
- Tree read: `from_value` and `from_document` deserialize from a borrowed `&BsonValue`; strings and bytes are borrowed from the tree.
- Borrowing read: `from_slice` deserializes straight from the input bytes through a pull cursor that validates while it reads and hands serde borrowed `&'de str` and `&'de [u8]`. No tree is built. Owned targets work unchanged.

### Mapping

| serde | BSON value |
|---|---|
| bool | Bool |
| i8..i64, u8..u32 | Int (the encoder picks int32 or int64, smallest form) |
| u64, u128, i128 | Int when within `i64`; otherwise `Conversion { reason: "integer does not fit in i64" }` (the rule of `TryFrom<u64> for BsonValue`) |
| f32, f64 | Double (`f32` widened exactly); a non-finite value is `InvalidValue { offset: None }` on write |
| char, str, String | String |
| bytes (`serialize_bytes`) | Binary subtype 0 |
| none, unit, unit struct | Null (`Option<Option<T>>` collapses) |
| some(x), newtype struct | x (transparent) |
| seq, tuple, tuple struct | Array |
| map, struct | Document (struct field order is irrelevant; keys are sorted) |
| unit variant | String (the variant name) |
| newtype, tuple, struct variant | Document with exactly one key, the variant name (externally tagged) |
| map keys | strings only: `str`, `char`, a unit-variant name or a newtype of those; any other key is `Conversion { reason: "map key must be a string" }` |

- `Vec<u8>` and `&[u8]` are serde sequences, so on write they map to an Array of Int. A Binary write needs `#[serde(with = "pawells_core::bson::bytes")]` on a `Vec<u8>` or `#[serde(serialize_with = "pawells_core::bson::bytes::serialize")]` on a `&[u8]`. On read, a borrowed `&'de [u8]` target of `from_slice` is filled from a Binary (zero-copy), and `#[serde(with = "pawells_core::bson::bytes")]` copies a Binary into a `Vec<u8>`.
- Internally tagged, adjacently tagged, untagged and `flatten` representations work through serde's own buffering over the self-describing input.
- `is_human_readable()` is `false` on every serializer and deserializer.

### Strictness

Deserialization hints are strict and identical on both read paths (one hint table): `deserialize_i*`/`u*` accept only Int; `deserialize_f*` only Double (no integer-to-float or float-to-integer coercion); `deserialize_str`, `string`, `char` and `identifier` only String (`char` exactly one scalar value); `deserialize_bytes` and `byte_buf` only Binary; `deserialize_option` treats Null as none and anything else as some; `deserialize_unit*` only Null; `deserialize_seq` and `tuple*` only Array; `deserialize_map` and `struct` only Document; `deserialize_enum` a String (unit variant) or a Document with exactly one entry (newtype, tuple and struct variants; a unit variant given the Document form is `TypeMismatch`, whatever the payload, `{"U": null}` included). `deserialize_any` delivers each value as its natural kind (Binary as borrowed bytes, DateTime as the marker map). A mismatch is `TypeMismatch`; nothing is repaired. An integer outside the target's range (an Int of 300 into a `u8`, a negative Int into any unsigned type) is reported by serde's primitive visitor through `invalid_value`, so it is `InvalidValue { offset: None }` on both paths: a type-range error carries no byte position, also on the borrowing path.

`MapAccess` protocol, identical on both paths and for every map the deserializers present (documents, the root document and the DateTime marker map):

- After a visitor returns from a sequence or map, entries it did not consume are `InvalidLength` (a tuple of the wrong length is caught here). A key whose value is never read (the visitor returns, or asks for the next key) is such an entry: `InvalidLength`. Asking for the next key with a value unread fails the map: that call and every later `next_key` or `next_value` call is `InvalidLength`, and so is the map when the visitor returns, even if it swallowed the error. On the borrowing path the unread value is validated first, and the rest of the map when the visitor returns, so a byte error in them wins.
- `size_hint` of a sequence is exact on the tree path. On the borrowing path it is an upper bound from the bytes and element budget left in the array, at most 256, so it may overstate the length.
- A value requested without a key (before the first key, or twice for one key) is `Conversion { reason: "map value requested without a key" }`.
- A root document is never a DateTime: `deserialize_struct` under the DateTime marker name is `TypeMismatch` on `from_slice`, `from_document` and `from_value` of a Document.

Enum documents are read in one order on every path (`from_slice`, `from_document` and `from_value`, at the root and nested): the wrapper document is entered as a level, the first entry counted as an element (an empty document is `InvalidLength`), the variant name read (`UnknownVariant` for an unknown name), the payload read (`TypeMismatch` for the wrong kind), and only then a further entry counted and reported as `InvalidLength`. So `{"Z": 1, "N": 1}` is `UnknownVariant` and `{"N": null, "T": 1}` (with `N` a newtype of `i64`) is `TypeMismatch` on every path. A target that drops the variant (it never reads the name or the payload) still gets the payload validated and counted, and a further entry is still `InvalidLength`, on every path.

### DateTime marker

`DateTime` (epoch milliseconds) is the only type outside serde's data model that the type table accepts. It serializes as a struct named `$pawells-bson::DateTime` with one `i64` field `$date`; the serializer emits `BsonValue::DateTime`. Both deserializers present a DateTime value to `deserialize_struct` and `deserialize_any` as a single-entry map `("$date", i64)`. A `DateTime` target given any other value (including Int) is `TypeMismatch`, and an `i64` target given a DateTime is `TypeMismatch`. `Deserialize for BsonValue` treats a first key `"$date"` as a DateTime, otherwise builds a Document with key validation. It holds the value model's rules for any input format: a non-finite float is rejected through `invalid_value`, an invalid document key through `invalid_value` and a repeated key through `custom` (through `BsonError`: `InvalidValue { offset: None }`, `InvalidValue { offset: None }` and `Custom`). It counts neither depth nor elements: deserializing a `BsonValue` from a foreign format is bounded only by that format's own limits, while this crate's read paths bound it by `Limits`. Keys starting with `$` are invalid in a `BsonDocument`, so `{"$date": n}` can never be user data. Through a foreign self-describing format, a `BsonValue::DateTime` is `{"$date":N}` and returns as a DateTime. The reserved namespace scheme is `$pawells-<module>::<Type>`.

### Canonical rules on the typed path

| Rule | Enforcement |
|---|---|
| Key order | the serializer builds a `BTreeMap` (UTF-8 byte order); `HashMap` iteration order never reaches the output |
| Duplicate keys | write: a repeated key (reachable through `flatten` or a custom `Serialize`) is `DuplicateKey { offset: None }`; read: bytes with duplicates are rejected with `DuplicateKey` at the real offset |
| Key rules | every map key, struct field name and variant name used as a key follows the key rules: `InvalidKey { offset: None }` on write |
| Map entries | write: a `serialize_key` without its `serialize_value` (at `end` or before the next key) is `Conversion { reason: "map key without a value" }`; a value without a key is `Conversion { reason: "map value without a key" }` |
| Numeric widths | every integer becomes `Int(i64)`; the encoder picks the smallest width, so the typed path cannot produce a non-canonical width |
| Depth | write side and tree read side count container levels (the root document is level 1); entering a container beyond `effective_max_depth()` is `DepthExceeded { offset: None }`; the borrowing path counts exactly as `walk` does, with the real offset. An externally tagged enum's one-key document is a level and its entry an element on every path, the root enum of `from_document` included |
| Element count | every value placed in a document or array counts (containers included, root not); over `max_elements` is `SizeExceeded { offset: None }` while building; the borrowing path counts as `walk` does, at the element's type offset. Ignored values (unknown fields, `IgnoredAny`) count on both read paths: the borrowing path validates and counts the skipped bytes, the tree path counts the ignored subtree's levels and elements without visiting it. Entries a visitor leaves unread count too (see "Limits on the tree path" under Error precedence) |
| Byte size | the serializer keeps a running lower bound of the encoded size (5 bytes per container, 2 per element plus its document key, 5 plus the length per string and byte payload) and fails with `SizeExceeded { offset: None }` before copying a string, byte payload or key that takes it past `max_bytes`, on `to_value`, `to_document` and `to_vec`; the bound never exceeds the real size, so nothing `encode` would accept is rejected. `encode` then enforces the exact `max_bytes` while writing (`to_vec`); `from_slice` checks the input length first |
| Root | `to_document` and `to_vec` need a document root, otherwise `Conversion { reason: "root must be a document" }`; read side: a document-shaped target is required, otherwise `TypeMismatch` |
| Normalisation | accepted input is never repaired on any path |
| Recursion | bounded by `effective_max_depth()` (at most `MAX_DEPTH_CEILING`) in every direction |

Errors without a byte position (tree-side and write-side typed errors, and serde's `invalid_value`) report `offset: None`; errors from `encode`, `decode` and the borrowing path keep their real offsets (`Some`).

### Borrowing path: rules and equivalence

`from_slice` re-implements the acceptance rules of the byte walker as a pull cursor, in the walker's order, with the same variant and offset at the first failing point:

1. Input longer than `max_bytes` is `SizeExceeded { offset: Some(0) }`; a declared length below 5 or negative is `Malformed { offset: Some(0) }`; a declared length above the input is `Truncated`; below it, `TrailingBytes`.
2. Per container: depth above `effective_max_depth()` is `DepthExceeded` (the root at offset 0, a nested container at its element's type offset, checked before the container is entered); length below 5 is `Malformed`; an end beyond the outer limit is `Truncated`; a missing NUL terminator is `Malformed`.
3. Per element: type byte 0 is `Malformed`; the key is a NUL-terminated UTF-8 string inside the container (`Truncated`, `InvalidUtf8`); array keys must be the canonical decimal index (`NonCanonical`); document keys pass the key rules (`InvalidKey`) and are strictly ascending (`DuplicateKey` for equal, `UnsortedKey` for lower); the element counter is incremented and checked (`SizeExceeded`) before the value is read.
4. Per value: a double must be finite (`InvalidValue`); string length, NUL and UTF-8 (`Malformed`, `InvalidUtf8`); binary subtype 0 only (`UnsupportedType`); a boolean byte is 0 or 1 (`Malformed`); an int64 holding an int32-range value is `NonCanonical`; an unknown type is `UnsupportedType`.

Error precedence: `from_slice` returns the target only after the root container is closed. On any error from the typed deserialization it runs the byte-level check and returns the check's error when that fails, otherwise the typed error. The check starts again at offset 0 rather than resuming where the typed pass stopped, so a failing call reads the input twice (linear, bounded by `max_bytes`, on the error path only); a successful call reads the input once, unless the target swallowed an error: then the subtree it left partly read is validated again and the whole input is checked once more before `Ok`.

Container entries stay in step with the input whatever the target does. When a seed or visitor returns from a Document or Array entry (a map value, a sequence element, a variant payload, at the root or nested), the cursor must stand exactly at the end the container's length prefix declares, which it reaches only by reading the container to its end. Otherwise (a seed that never used its deserializer, a hint error before the container opened, an error inside it) the element count is reset to its value when the entry was handed over and the whole subtree is validated and skipped again from its start, on success and on failure, so no byte of it is read as a sibling. A target may swallow an error and still succeed (a seed that discards a failed `deserialize`): when any error was raised during the typed pass, `from_slice` validates the whole input before it returns `Ok`, so that call reads the input twice as well. Consequently:

- an input that `validate` rejects is rejected by `from_slice` with the error `decode` reports, whatever the target type; a typed `TypeMismatch` never masks a canonical error;
- `Ok` is only possible when the whole input was validated, including skipped subtrees (unknown fields and ignored values are validating skips), containers a seed left unread or partly read, entries a visitor left unread (which are `InvalidLength`) and inputs on which the target swallowed an error;
- the tree path has the same precedence because `decode` runs before any typed code.

Limits on the tree path (`from_document`, `from_value`) follow the same precedence. The depth and element limits are the only checks of the byte-level pass a `BsonDocument` can fail, and the tree path counts them in the order `walk` does. When the target fails, swallowed an error (any error raised by a tree accessor, a container visit or the budget) or never opened the root, the whole value is counted again from the root against a fresh budget, and a `DepthExceeded` or `SizeExceeded` from that count wins over the target's error. A container entry handed to a seed that returns without opening it (it never used its deserializer, or swallowed a hint error) is counted when the seed returns, as the borrowing path skips it. So the three read paths report the same error variant for the same target and input, and `Ok` only within the depth and element limits. Two differences remain by design: tree-path errors carry `offset: None` where `from_slice` reports the byte offset, and `max_bytes` bounds only `from_slice` (its input length), because a tree has no encoded size.

Equivalence with `validate` and `decode` is established by tests (see Tests), not by sharing code: every golden vector and typed vector, and seeded byte mutants, give the same verdict through `from_slice` as through `decode`.

## Errors

`BsonError` is a coded, value-free enum (`#[non_exhaustive]`, `thiserror`). Each error carries a fixed reason; the variants of the byte rules (`Truncated`, `TrailingBytes`, `Malformed`, `UnsupportedType`, `NonCanonical`, `DuplicateKey`, `UnsortedKey`, `InvalidKey`, `InvalidUtf8`, `InvalidValue`, `DepthExceeded`, `SizeExceeded`) carry `offset: Option<usize>`: `Some` byte position, or `None` where no byte position exists. `Display` appends ` at byte N` only for `Some`. An error never carries data, keys or values. Kinds include `UnsupportedType`, `NonCanonical`, `Truncated`, `TrailingBytes`, `DuplicateKey`, `UnsortedKey`, `InvalidKey`, `InvalidUtf8`, `DepthExceeded`, `SizeExceeded` and `Conversion` (a fixed reason, returned by `TryFrom<u64> for BsonValue` for a value above `i64::MAX` and by the typed layer for unrepresentable inputs). The module assigns no numeric error codes. `BsonError::kind()` returns the variant name in snake case (`truncated`, `invalid_path`, `unknown_variant` and so on) as a closed, value-free `&'static str` of 21 values.

The typed layer adds seven value-free variants, present with and without feature `bson-serde` (the enum stays `Copy`, `Eq` and `#[non_exhaustive]`):

| Variant | Raised by |
|---|---|
| `Custom` | `ser::Error::custom` and `de::Error::custom`; the message is discarded because an arbitrary `Display` can carry a key or value |
| `TypeMismatch` | `de::Error::invalid_type` and a strict hint mismatch |
| `InvalidLength` | `de::Error::invalid_length`; entries a visitor left unread; a one-key enum document with another length |
| `MissingField { field: &'static str }` | `de::Error::missing_field` (the static name comes from the target type) |
| `DuplicateField { field: &'static str }` | `de::Error::duplicate_field` |
| `UnknownField` | `de::Error::unknown_field` (the input name is dropped) |
| `UnknownVariant` | `de::Error::unknown_variant` (the input name is dropped) |

`de::Error::invalid_value` maps to `InvalidValue { offset: None }`. `BsonError` overrides `custom` and every provided `de::Error` method, because each default builds a message containing the offending value or name. Messages of user `Deserialize` impls are therefore not carried.

## Resolved points

Where the contract above leaves a choice open, the implementation takes the most conservative reading:

- **Depth.** The root document is level 1; `max_depth` bounds the number of nested container levels including the root. At the default 32 a document may nest 31 containers inside the root. Arrays count as levels. A `max_depth` above `MAX_DEPTH_CEILING` (128) is clamped to it rather than rejected (`Limits::effective_max_depth`), so every recursive walker (encoder, decoder and `validate`, the path operations, the typed serializer and both typed deserializers) is stack-bounded and returns `DepthExceeded` for deeper input. 128 levels fit the default thread stacks of native targets and `wasm32-unknown-unknown`.
- **`max_elements`.** Counts every element of every document and array, containers included. Default 65 536. `max_bytes` is checked against the whole input first, and against the output as the encoder writes.
- **Key rules.** Exactly the five rules listed under Canonical rules. Names such as `__proto__`, `constructor` and `prototype` are not special to this module.
- **Array keys.** Must be the canonical decimal index (`"0"`, `"1"`, ..., no sign, no leading zero) in order; any deviation is `NonCanonical`.
- **Error kinds.** Besides the kinds listed under Errors (an offset of `None` marks errors that have no byte position): `Malformed` (length prefix, terminator, boolean byte, type byte 0, string length), `InvalidValue` (non-finite double) and `InvalidPath`. An offset is the byte position in the input (the encoder reports its output position; `BsonDocument` key errors report `None`). The encoder checks a string or binary payload against `max_bytes` before copying it: when the output so far plus the payload (length prefix, bytes and terminator or subtype byte) passes `max_bytes`, it is `SizeExceeded` at the offset of the payload's length prefix; otherwise `max_bytes` is checked after each element and container is written, at the output length. A document whose declared length exceeds the slice is `Truncated`; one shorter than the slice is `TrailingBytes`.
- **Path syntax.** A path is `.`-separated segments; a segment is a document key followed by zero or more `[]`. Every key follows the key rules. Paths are at most 33 152 bytes (`MAX_DEPTH_CEILING` levels of a 256-byte key plus a `.` or `[]`, so every path that `paths` returns is accepted) and 512 tokens (at least `MAX_DEPTH_CEILING`) (`InvalidPath` otherwise). A path without `[]` never enters an array.
- **Path operations.** Both validate the input first and add one rule: a document key ending in `[]` is `InvalidKey`, because the path syntax cannot address it (`paths` applies the same rule). `retain_paths` keeps a listed path with its whole subtree, drops everything else, drops any container that ends up empty (array elements included) and renumbers surviving array elements; an empty set yields the empty document. `remove_paths` drops a listed path with its subtree, keeps containers that become empty and renumbers surviving array elements; as a deny list it reaches into array elements only through `[]` (see Path operations).
- **`paths`.** Returns every non-root value path, sorted and deduplicated (array elements share `[]`); every returned path is accepted by `PathSet`. A path is copied only the first time it is found, so the elements of an array cost no allocation after the first. The output is bounded by the input: the summed bytes of the returned paths may not exceed the input length times `Limits::effective_max_depth()`, otherwise `SizeExceeded { offset: None }` (a byte-level error anywhere in the input wins). A chain of 256-byte keys nested to that depth, the densest legitimate shape, stays under half the bound; a wide document under a deep prefix of long keys, whose paths repeat the prefix once per entry, exceeds it.
- **`Debug`.** `BsonValue`, `BsonDocument` and `PathSet` print variant names and lengths only; integers, booleans, doubles and datetimes print `<redacted>`.
- **Integer conversion.** `TryFrom<u64> for BsonValue` carries the value as `Int(i64)`; a value above `i64::MAX` is `BsonError::Conversion`. There are no `From` conversions into `BsonValue` or `BsonDocument`: values are built with the variants.
- **Typed layer.** Strict numeric typing (no int/float coercion either way); plain `Vec<u8>` is an Array of Int unless `bytes` is used; serde `custom` messages are dropped so `BsonError` stays `Copy` and value-free.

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
- `tests/bson_adversarial.rs`: nesting past `MAX_DEPTH_CEILING` with `max_depth = usize::MAX` on every entry point (byte-built inputs up to 10 000 levels), the longest paths at the ceiling, the `paths` output bound (a wide leaf under a deep prefix of 256-byte keys, a wide scalar array under the same prefix), 70 000 elements, huge and negative declared lengths, a target that reads nothing, and a fixed-seed differential run of mutated inputs through `decode`, `validate`, the path operations and (with `bson-serde`) `from_slice::<BsonValue>`.
- `tests/bson_allocations.rs`, with the `allocation-counter` dev-dependency as the allocator of that binary: `validate` allocates nothing, on rejected input too; the memory `decode` holds stays under a fixed number of bytes per input byte for the densest shapes at several sizes, and each payload is copied once; a declared length that the input does not have is not allocated; `encode` allocates only its output buffer and rejects an oversized payload before copying it; the projections allocate one buffer of the input size, and nothing for invalid input; `paths` allocates the same for 1 and 1000 equal array elements and stops at its output bound. With `bson-serde`: `from_slice` allocates nothing for a borrowed or ignored target and only the target itself for an owned one, and `to_vec` rejects an oversized payload before copying it.
- A wasm32 build of both features (`scripts/check.project.sh`).
- Sentinel test: a recognisable value pushed through every error path never appears in output.

Typed layer (gated on feature `bson-serde` except the first):

- `tests/bson_typed_golden.rs` with `tests/data/bson_typed.txt` (`name | case | hex`): every typed vector is canonical under the core codec (`decode` then `encode` equals the bytes) and equals a stored literal tree; needs no serde.
- `tests/bson_serde_wire.rs`: each typed case through `to_value`, `to_vec`, `from_slice` and `from_document` against the stored tree and bytes; the two cross-format tests with `serde_json` use stored literal strings only.
- `tests/bson_serde_errors.rs`: every `accepts`/`rejects` case runs on three paths (`from_slice`, `from_document` and `from_value` of the document as a value) and asserts the same result; root-level enums of all four variant kinds and their rejections (unknown variant, empty document, two keys, wrong payload, the unit variant's document form), root-level DateTime targets, strictness (including integer range errors on every path), unsupported serialize inputs, limits at the boundary on both read paths (including ignored subtrees, the root enum entry, and entries a target leaves unread or reads while swallowing errors, with the same variant on all three paths), the `MapAccess` protocol errors, and `from_slice` rejecting exactly what `validate` rejects on every `reject:` vector with the same variant and offset.
- `src/bson/typed/coverage.rs` (unit test): every `BsonError` variant is produced, checked against a `cfg(test)` list built on an exhaustive match in `src/bson/error.rs`, and no key or value reaches `Display` or `Debug` on either read path.
- `tests/bson_serde_properties.rs`: fixed-seed round trips (`to_vec` equals `encode`, `from_slice` equals `decode`, typed samples round-trip, `HashMap` and `BTreeMap` give equal bytes) and byte mutations that never panic.
- `tests/bson_slice_differential.rs`: every line of `bson_vectors.txt` and `bson_typed.txt` plus seeded mutants through `from_slice` into `BsonDocument`, `BsonValue`, `IgnoredAny`, derived targets, a root-level enum and a root-level `DateTime`, compared with `decode`, `validate`, and `decode` plus `from_document` and `from_value`.
- `tests/bson_slice_resync.rs`: targets that leave a container unread or partly read (a seed that never uses its deserializer, a swallowed hint error before the container opens, a swallowed error inside it, in map values, sequence elements and variant payloads), a crafted input whose child bytes would parse as siblings ending at the parent's end, and a root map visitor that asks for two keys in a row; `from_slice` agrees with `from_document` on valid input and returns the error of `validate` on invalid input.
- `tests/bson_readme_serde.rs`: runs the typed example of `README.md` and checks that the block equals the body it runs.
- Inline tests: budget counters, the hint table, the cursor against `validate` on a mutant corpus and limit boundaries.
- No other library is an oracle: `serde_json` appears only in the two cross-format tests with literal expected strings.

## Scope

Provided: a typed serde layer over the closed value model, including a direct-bytes borrowing deserializer (`from_slice`).

Not provided: BSON types outside the table (also not on the typed path), a streaming (incremental) decoder, a direct byte serializer (`to_vec` builds the value tree and `encode` writes it), JSON text, a TypeScript implementation (the golden vectors are the interoperability contract).
