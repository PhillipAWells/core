# pawells-core: canonical_json module Specification

Public-API specification and invariants for `pawells_core::canonical_json` (feature `canonical-json`). See `README.md` for usage.

## Purpose

The canonical form of RFC 8785 (JSON Canonicalization Scheme) for JSON that is hashed or signed, byte for byte the same as `StableStringify` of the TypeScript package `@pawells/core`. Pure, without dependencies and wasm32-compatible.

## Public API

```rust
pub const MAX_DEPTH: usize = 128;
pub const MAX_INTEGER: u64 = (1 << 53) - 1;

pub fn canonicalize(json: &str) -> Result<String, CanonicalJsonError>;

#[non_exhaustive]
pub enum CanonicalJsonError { Syntax, TooDeep, DuplicateKey, LoneSurrogate, IntegerOutOfRange, NumberOutOfRange }
```

### Output

- No whitespace. Array order is kept. Object members are sorted by the UTF-16 code units of their keys, after resolving escapes.
- Strings escape only `"`, `\` and U+0000 to U+001F: `\b`, `\t`, `\n`, `\f` and `\r` in the short form, the others as `\u` with four lowercase hex digits. All other characters are written as they are, without Unicode normalization.
- Numbers have the form of `Number::toString` in ECMAScript: the shortest digits that read back as the same 64-bit float and, of two equally close forms, the one with an even last digit. The exponent form is used from `1e+21` up and below `0.000001`. Both zeros are `0`.

### Input

- Strict RFC 8259: no comments, trailing commas, leading zeros, byte order mark or text after the value. Any value may be at the top level.
- `TooDeep`: arrays and objects nested deeper than `MAX_DEPTH`. The parser never overflows the stack.
- `DuplicateKey`: two equal keys in one object, compared after resolving escapes.
- `LoneSurrogate`: a `\u` escape for half of a surrogate pair.
- `IntegerOutOfRange`: a number without a fraction and exponent whose magnitude exceeds `MAX_INTEGER`. A float cannot hold every such integer, so JavaScript would round it.
- `NumberOutOfRange`: a number with a fraction or exponent that overflows a 64-bit float. A number too small for one becomes `0`.
- With several problems in one text, any of their errors can be returned.
- `CanonicalJsonError` is `Copy`, hand-written (`Display` and `std::error::Error`), carries no value and never echoes the input.

### Large floats

A float from `2^53` up to `1e21` has a canonical form without an exponent, which looks like an integer. `canonicalize("1e20")` gives `100000000000000000000`, and passing that text in again is `IntegerOutOfRange`. So text from `StableStringify` is refused when it holds such a number; it is never accepted with another value. Output without such numbers canonicalizes to itself.

## Tests

- `tests/canonical_json_vectors.rs` runs `testdata/vectors/canonical-json.json` at the repository root, with the examples of RFC 8785. The TypeScript package runs the accepted cases.
- `tests/canonical_json.rs`: depth and integer limits, truncated input, control characters, serialized Rust values, value-free errors.
