# pawells-core: bson module

Strict canonical BSON codec for payloads that cross a process boundary, in `pawells_core::bson` behind the `bson` feature. The contract is in [`SPEC.md`](./SPEC.md).

- Closed value model (`BsonValue`, `BsonDocument`) with exactly one canonical byte form per document: sorted keys, smallest integer form, bounded depth, size and element count. `Limits` sets the bounds; nesting never goes deeper than `MAX_DEPTH_CEILING` (128), whatever `max_depth` says, so deep input is an error and never a stack overflow.
- Strict, total decoder; deterministic encoder; `validate` without building a tree.
- Byte-level `paths`, `retain_paths` and `remove_paths` for hiding fields.
- No I/O, clock or entropy; builds on native and `wasm32-unknown-unknown`.

The `bson` feature adds one dependency, `thiserror`. The `bson-serde` feature (off by default) enables `bson` and adds a typed layer that maps Rust types to the same closed value model. The codec does not depend on `serde`.

## Usage

```rust
use pawells_core::bson::{decode, encode, BsonDocument, BsonValue, Limits};

let limits = Limits::default();
let document = BsonDocument::new()
    .with_field("name", BsonValue::String("ada".to_owned()))?
    .with_field("age", BsonValue::Int(36))?;
let bytes = encode(&document, &limits)?;
assert_eq!(decode(&bytes, &limits)?, document);
# Ok::<(), pawells_core::bson::BsonError>(())
```

Hiding fields. `remove_paths` is a deny list: it removes exactly the listed paths, and a path reaches into array elements only through `[]` (`"a.secret"` leaves a `secret` inside the elements of an array `a`; `"a[].secret"` removes it). For confidential data prefer `retain_paths`, an allow list that drops everything not listed. `paths` lists every path once and bounds its output by the input: the listed paths together may not exceed the input length times `Limits::effective_max_depth()` bytes (`SizeExceeded` otherwise), and every listed path is accepted by `PathSet`.

```rust
use pawells_core::bson::{encode, paths, remove_paths, BsonDocument, BsonValue, Limits, PathSet};

let limits = Limits::default();
let document = BsonDocument::new()
    .with_field("public", BsonValue::Int(1))?
    .with_field("secret", BsonValue::Int(2))?;
let bytes = encode(&document, &limits)?;
let hidden = remove_paths(&bytes, &PathSet::from_paths(["secret"])?, &limits)?;
assert_eq!(paths(&hidden, &limits)?, ["public"]);
# Ok::<(), pawells_core::bson::BsonError>(())
```

## Typed layer (feature `bson-serde`)

Enable it in the dependency entry:

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["bson-serde"] }
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage). `4.0.0-dev.2` is the next dev build and is not published yet. Deriving `Serialize` and `Deserialize`, as the example below does, also needs your own `serde` dependency with its `derive` feature.

`to_vec`, `to_document` and `to_value` serialize any `Serialize` type; `from_slice` deserializes straight from the bytes, validating while it reads and borrowing `&str` and `&[u8]` fields from the input; `from_value` and `from_document` read from a tree. The encoder still produces the one canonical form, so struct field order and `HashMap` iteration order never reach the output.

The example is not run by `cargo test --doc` because it needs the feature; `tests/bson_readme_serde.rs` runs it under `--features bson-serde` and checks that this block is exactly the body it runs.

```rust,ignore
use pawells_core::bson::{DateTime, Limits, from_slice, to_vec};
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Event<'a> {
    name: &'a str,
    at: DateTime,
    #[serde(with = "pawells_core::bson::bytes")]
    payload: Vec<u8>,
    retries: u32,
}

let limits = Limits::default();
let event = Event {
    name: "login",
    at: DateTime::from_millis(1_700_000_000_000),
    payload: vec![1, 2, 3],
    retries: 2,
};
let bytes = to_vec(&event, &limits)?;
let back: Event<'_> = from_slice(&bytes, &limits)?;
assert_eq!(back, event);
# Ok::<(), pawells_core::bson::BsonError>(())
```

- Numeric typing is strict: an `Int` never fills a float field and a `Double` never fills an integer field.
- `u64`, `u128` and `i128` values outside the `i64` range are `BsonError::Conversion`.
- A plain `Vec<u8>` or `&[u8]` is written as an Array of Int. To write a Binary use `#[serde(with = "pawells_core::bson::bytes")]` on a `Vec<u8>` or `#[serde(serialize_with = "pawells_core::bson::bytes::serialize")]` on a `&[u8]`. On read, a borrowed `&'de [u8]` target of `from_slice` is filled from a Binary.
- `DateTime` is the epoch-millisecond type for BSON datetime values.
- Map keys must be strings and follow the key rules; BSON types outside the type table (ObjectId, Decimal128, regex and others) are not representable.
- `from_slice` returns `Ok` only for fully validated input, whatever the target does: a container a seed left unread or partly read is validated and skipped, and when the target swallowed an error the whole input is validated before `Ok`.
- Serde error messages are dropped: `BsonError::Custom` carries no text, so errors stay `Copy` and value-free. Errors without a byte position (tree and write paths, and integer range errors such as `300` into a `u8`) carry `offset: None`.

Errors never carry keys or values, and neither does `Debug` output.
