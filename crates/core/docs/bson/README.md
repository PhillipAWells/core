# pawells-core: bson module

Strict canonical BSON codec for payloads that cross a process boundary, in `pawells_core::bson` behind the `bson` feature. The contract is in [`SPEC.md`](./SPEC.md).

- Closed value model (`BsonValue`, `BsonDocument`) with exactly one canonical byte form per document: sorted keys, smallest integer form, bounded depth, size and element count. `Limits` sets the bounds; nesting never goes deeper than `MAX_DEPTH_CEILING` (128), whatever `max_depth` says, so deep input is an error and never a stack overflow.
- Strict, total decoder; deterministic encoder; `validate` without building a tree.
- Byte-level `paths`, `retain_paths` and `remove_paths` for hiding fields.
- No I/O, clock or entropy; builds on native and `wasm32-unknown-unknown`.

The feature adds one dependency, `thiserror`. Typed conversion to and from `serde` types (feature `bson-serde`) is not implemented yet.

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

Errors never carry keys or values, and neither does `Debug` output.
