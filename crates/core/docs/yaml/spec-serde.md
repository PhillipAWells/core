# yaml: serde layer

Fragment of `SPEC.md` (requirements `R300` to `R339`; the ids R327 to R329 are not assigned). Sources: `src/yaml/serde/{mod,error,marker,source,from_tree,from_value,de,access,de_enum,ser,value_impls,entry,to_string}.rs`, all behind the feature `yaml-serde`. Tests: `tests/yaml_serde_wire.rs`, `tests/yaml_serde_value.rs`, `tests/yaml_serde_errors.rs`, `tests/yaml_serde_limits.rs`, `tests/yaml_serde_properties.rs`, `tests/yaml_serde_to_string.rs`, `tests/yaml_readme_serde.rs`, `tests/yaml_api.rs`, stored vectors in `tests/data/yaml/serde/`.

The typed layer reads a `Stream` or a `Value` into any `DeserializeOwned` type and writes any `Serialize` type to a `Value` or to YAML text. The text functions `to_string` and `to_string_with` are specified with the emitter in `spec-emit.md` (R358, R359).

## Surface

- **R300** Surface. All items exist only with feature `yaml-serde`; each has one path at the module root; the module `src/yaml/serde/` is private; no serde item is re-exported. Features are additive and each builds alone (`--no-default-features`, `--features serde`, `--all-features`).

The public items are:

| Item | Kind |
| --- | --- |
| `from_str`, `from_str_with`, `from_str_all` | functions |
| `from_value`, `from_value_with` | functions |
| `to_value`, `to_value_with` | functions |
| `to_string`, `to_string_with` | functions (`spec-emit.md`, R358) |
| `DocumentDeserializers`, `DocumentDeserializer` | types |
| `DeError`, `SerError`, `DataKind`, `SerKind`, `Category` | error types (all `#[non_exhaustive]`) |
| `Serialize` and `Deserialize` for `Value`, `Number`, `Mapping`, `Tag`, `Tagged` | trait impls |

The library implements every serde trait by hand; no derive is used in library code and no third-party crate is added.

## Entry points

- **R301** Entry points. `from_str`/`from_str_with` parse and compose exactly one document under the options (none or several: `Semantic(ExpectedOneDocument)` as R229, wrapped in `DeError::Yaml`). `from_str_all` reads every document in order (an empty list for a text without documents). `from_value`/`from_value_with` read a `Value` under `Limits`. Plain functions use default `Limits`/`Options`.
- **R302** Multi-document. `DocumentDeserializers::new(&Stream)` iterates `DocumentDeserializer`s in order. A document is composed when its deserializer is used, one at a time and dropped afterwards. The deserializers of one iterator share the node budget and the alias copy budget (`spec-compose.md`, R203, R204), so the documents they compose together stay within `max_nodes` and `max_bytes`; `from_str_all` reads through one iterator and so counts across the stream, and `from_str`/`from_str_with` count their one document. Composition and syntax errors of a document surface from its deserialize call as `DeError::Yaml` with the same `YamlError` as `parse_all` for that document. A `DocumentDeserializer` is consumed by one call. The options of the stream apply. There is no `from_slice` (parse bytes with `Stream::from_slice` and use `DocumentDeserializers`).
- **R303** Equivalence with the composer. For every document, `Value::deserialize(DocumentDeserializer)` equals `Document::value()`, and when the composer fails the typed layer fails with the identical `YamlError` (variant, kind, location). This covers aliases, merge keys, duplicate-key policies, tags, empty nodes and complex keys. The one exception is the reserved key of R311, which the composer does not know. An error raised while the node tree of the document is built (syntax, scalars, tags, aliases, limits), before any mapping is resolved, is the composer's. Mappings are then resolved one at a time, each after the mappings inside it and otherwise in document order; within a mapping the explicit entries come first, in source order, and its merge sources after them. The typed layer returns the first error in that order, so a mapping that holds the reserved key gives `DataKind::ReservedKey` where the composer accepts the document, or where the composer's error comes later in that order: a `DuplicateKey` at a key written after the reserved key in the same mapping; a `BadMerge` of the same mapping, wherever its merge key is written; or a `DuplicateKey` or `BadMerge` of a mapping resolved later. A `DuplicateKey` at an earlier key of the same mapping, and a `DuplicateKey` or `BadMerge` of a mapping resolved earlier, are returned as the composer returns them. Test: `reserved_key_follows_source_order_and_precedes_merges` in `src/yaml/serde/from_tree.rs`. Alias expansion is shared, not copied; work is bounded by the composer's node budget.
- **R304** Value origin. `from_value` converts the `Value` into the same internal arena iteratively under `Limits`: more than `max_nodes` values is `Limit(Nodes)`, nesting beyond `min(max_depth, MAX_RECURSION)` is `Limit(Depth)` (a tag directly inside another tag is one level of it, R315), a string longer than `max_scalar_bytes` is `Limit(ScalarBytes)`. Value-origin numbers, booleans and null have no source text. The arena borrows the strings and tags of the `Value` and walks each mapping's entries in place; it copies no string (the text origin likewise borrows from the composed tree).

## Deserializer

A text-origin read keeps the decoded text of every scalar, so a plain scalar can be requested as a string with its source text. Hints are strict: a scalar is typed by the core schema (`spec-resolve.md`) and a request for another type is a type error, with the two exceptions in R305 and R306.

- **R305** Hint table (strict). The rules per request:

  | Request | Accepts |
  | --- | --- |
  | `deserialize_bool` | a bool-typed scalar only |
  | `deserialize_i*`, `deserialize_u*` | an int-typed scalar, range-checked by the target's visitor (`InvalidValue`); float, string and bool are type errors |
  | `deserialize_f32`, `deserialize_f64` | a float-typed scalar, and a text-origin plain decimal integer (`5`, `-3`, `+7`) parsed from its text; never a value-origin integer, never a quoted or block scalar. For `deserialize_f32` a finite value that rounds to an infinity in `f32` (magnitude at or beyond `f32::MAX` plus half an ulp, 2^128 - 2^103) is `InvalidValue` (found `Float`, or `Integer` for a decimal integer), never an infinity; a value that rounds to `f32::MAX`, such as `3.4028235e38`, is read as it; infinities and `NaN` pass |
  | `deserialize_char` | a string of exactly one scalar value |
  | `deserialize_str`, `deserialize_string`, `deserialize_identifier` | R306 |
  | `deserialize_bytes`, `deserialize_byte_buf` | a sequence of integers (`visit_seq`), never `!!binary` |
  | `deserialize_option` | null-typed is none, anything else is some |
  | `deserialize_unit`, `deserialize_unit_struct` | null-typed only |
  | `deserialize_newtype_struct` | transparent |
  | `deserialize_seq`, `deserialize_tuple`, `deserialize_tuple_struct` | a sequence |
  | `deserialize_map`, `deserialize_struct` | a mapping |
  | `deserialize_enum` | R313 |
  | `deserialize_ignored_any` | any node, `visit_unit` |
  | `deserialize_any` | R316 |
  | `deserialize_i128`, `deserialize_u128` | `Unsupported` |

- **R306** Strings. A plain scalar requested as a string yields its decoded source text whatever its core-schema typing, including null forms, `1.10` and the empty scalar; quoted, literal and folded scalars are strings; a value-origin `String` is itself; value-origin number, bool and null are type errors; collections and tagged nodes are type errors.
- **R307** Numbers. `Int` and `UInt` deliver `visit_i64`/`visit_u64`; floats deliver `visit_f64` including `.inf`, `-.inf`, `.nan`; `1` and `1.0` stay different (the float rule of R305 applies to text origin only). A literal outside `i64`/`u64` never reaches serde (composer error `IntegerOutOfRange`).
- **R308** Null, option, unit. Null-typed means `~`, `null`, `Null`, `NULL` (plain) and the empty node. `key:` is none for `Option<T>`; the quoted `"~"` is `Some("~")`.
- **R309** Sequences and tuples. Items in order. A visitor that returns without consuming every item gets `InvalidLength { len }` (a tuple of the wrong length).
- **R310** Mappings and structs. Entries in document order after merges (explicit keys first in source order, then merged keys in merge order, as the composer). Keys are deserialized by the same rules: `deserialize_identifier`/`str` on a scalar key returns its text (so `1:` names field `"1"`); integer keys work for integer key types. A visitor that returns without consuming every entry gets `InvalidLength`.
- **R311** Reserved key. A mapping with the exact key `$pawells-yaml::tagged` is rejected with `DataKind::ReservedKey` on both origins (from text, R303 states its precedence over the composer's errors); `parse` and `Stream` are unaffected. The key is reserved because `$`-prefixed keys are legal YAML, so the tagged marker (R314) needs an exact key that data cannot use.
- **R312** Newtype, unit struct and `Option<Option<T>>` collapse as in every serde format.
- **R313** Enums. A scalar is a unit variant (its text names the variant; value-origin needs a string); a one-entry mapping is `Variant: payload` (a unit variant payload must be null-typed; newtype, tuple and struct payloads by kind); a tagged node whose tag is a local `!Name` (no further `!` or `:`) is `!Name payload` (the path gets no segment for the tag), limited to the payloads its origin can express (below); a mapping with other than one entry is `InvalidLength`; anything else is a type error. Untagged, internally tagged, adjacently tagged and `flatten` use serde's own buffering over `deserialize_any`; plain scalars reach the buffer typed by R316, so a flattened or untagged `String` field written as `1.10` receives a float and fails (documented limitation, tested).
  The payloads of the `!Name payload` form:
  - From text, a sequence or mapping payload is read by kind (tuple, struct or newtype variant), and its items are typed as usual.
  - From text, a scalar payload, the empty one included, is always a string, whatever its style or text (R196 of `spec-compose.md`). It reads only into a payload that accepts a string: `!Name 3` reads into a `String` payload as `"3"`, and an `Option<String>` payload is always `Some` (`!Name ~` is `Some("~")`).
  - Text therefore has no tagged form for a unit variant (`!Name`, `!Name ~` and `!Name null` are `TypeMismatch { expected: Null, found: String }`). No scalar tagged form exists for a bool, number or unit payload, or for an `Option` of one; in general none exists for an `Option` other than one that accepts a string. Such a scalar is `TypeMismatch { expected, found: String }`, where `expected` is the category of the payload type, of the inner type for an `Option`, and `Null` for a unit. An `Option` of a collection (`Option<Vec<u8>>`, an `Option` of a struct) is read by kind from a tagged sequence or mapping: it can be some, never none. Write the scalar `Variant` for a unit variant and `Variant: payload` for the others.
  - From a `Value`, the inner value of a tagged node keeps its type and is read by kind: a null inner value serves a unit variant or a none `Option`, and a tagged number reads into a numeric payload.
  Test: `a_tagged_scalar_enum_payload_is_a_string` in `tests/yaml_api.rs`.
- **R314** Tagged nodes. Only tags the composer keeps (`Value::Tagged`; core tags are consumed). `deserialize_any` presents a tagged node as the marker map `{"$pawells-yaml::tagged": [tag, value]}`. `deserialize_struct("$pawells-yaml::Tagged", ["$pawells-yaml::tagged"])` accepts a tagged node, and a marker map from a foreign deserializer; every other request for a tagged node is a type error except R313 (tags are never silently dropped).
- **R315** Recursion on read. Depth is counted in containers with the root container as level 1. The composer (text input, which caps `max_depth` at `Limits::MAX_COMPOSE_DEPTH`, 256) and R304 (`from_value` input) reject nesting beyond `max_depth` with `Limit(Depth)`, and `deserialize_*` into a container beyond 256 is `Limit(Depth)` too, so containers are limited to `min(max_depth, 256)`. The recursion of the serializer is R333.
  - **Tags.** Except as an enum (R313), a tagged node adds no level to the typed read, and reading it as the marker map (R314) recurses once more. A parsed document never nests tags. A caller-built `Value` can: in `from_value` a tag directly inside another tag is one level of the R304 depth, shared with the containers around and inside it, so `k` tags around a scalar use `k - 1` levels, as R333 counts them. A chain beyond the ceiling is `DataKind::Limit(Depth)` before the target type sees anything. Whatever `to_value_with` accepts under some `Limits`, `from_value_with::<Value>` reads back under the same `Limits`.
  - **Wrappers.** A `deserialize_option` that is not null, and a `deserialize_newtype_struct`, read the same node again, so the target type alone drives that recursion: `struct R(Option<Box<R>>)` reading any node but a null would never end. More than 1024 of the two on one path from the root is `DataKind::Limit(Depth)`, on both origins and whatever `max_depth` is. Containers, enum payloads and tags do not restart the count; the wrappers of siblings do not add up; a null read as an `Option` adds none. For a derived type, reading what `to_value` wrote counts no more wrappers than writing it did.
  - **Not bounded.** Untagged and internally tagged enums, `flatten`, and an adjacently tagged enum whose content key comes before its tag key read from serde's buffer through serde's own deserializer, which counts no wrapper. A type that wraps itself and is read from that buffer can still overflow the stack. With the tag key first, the wrappers in the content of an adjacently tagged enum are counted.
  - **Stack.** The ceilings bound how often the reader recurses, not the stack that this takes; as in R333, no stack size is guaranteed.

  Tests: `a_very_deep_tag_chain_is_a_depth_error_on_read`, `what_is_written_reads_back_under_the_same_limits` and `a_self_wrapping_target_is_a_depth_error` and `adjacently_tagged_content_before_the_tag_is_not_counted` in `tests/yaml_serde_limits.rs`; `wrapper_budget_boundary` and `containers_and_variants_do_not_restart_the_wrapper_budget` in `src/yaml/serde/de.rs`.
- **R316** `deserialize_any`. Null-typed: `visit_unit`; bool: `visit_bool`; int: `visit_i64` (`UInt`: `visit_u64`); float: `visit_f64`; string: `visit_string`; sequence: `visit_seq`; mapping: `visit_map`; tagged: the marker map (R314). Plain scalars are typed by the core schema.
- **R317** `is_human_readable()` is `true` for the deserializer and the value serializer.
- **R318** No borrowing: every string is delivered by `visit_string`/`visit_str` from owned data; targets are `DeserializeOwned`. Scalars are decoded (escapes, folding), so a borrowing `from_str<'de>` is not offered.
- **R319** Determinism. No `HashMap`/`HashSet` is iterated or used for key identity; the duplicate-key index is a `BTreeMap` over a key view that orders exactly as the key's `Value` (a scalar key is viewed in place, a collection or tagged key is built as a `Value` once per arena node); results do not depend on platform word size.

## Errors

- **R320** `DeError`. `#[non_exhaustive]`, `Clone`, `PartialEq`, `Eq`, `thiserror`. Variants: `Yaml(YamlError)` (parse, compose and limits of the text layer; `Display` is the inner `Display`) and `Data { kind: DataKind, at: Option<Location>, path: Vec<Segment> }` (private path storage; accessors `kind()`, `location()`, `path() -> Path`). `From<YamlError>`.
- **R321** `DataKind` (`#[non_exhaustive]`, `Copy`, fixed `Display`):

  | Variant | Meaning |
  | --- | --- |
  | `TypeMismatch { expected: Option<Category>, found: Category }` | the node kind does not fit the request |
  | `InvalidValue { found: Category }` | right kind, value rejected (for example out of range) |
  | `InvalidLength { len: usize }` | wrong number of items or entries |
  | `MissingField { field: &'static str }` | a required struct field is absent |
  | `DuplicateField { field: &'static str }` | a struct field appears twice |
  | `UnknownField { expected: &'static [&'static str] }` | a field the type does not know |
  | `UnknownVariant { expected: &'static [&'static str] }` | a variant the enum does not know |
  | `Unsupported { what: &'static str }` | a request outside what the layer supports |
  | `ReservedKey` | the reserved key of R311 |
  | `Limit(LimitKind)` | a budget of R304, R315 or R333 |
  | `Custom` | a message from the target type, discarded |

  `Category` (`Copy`): `Null`, `Boolean`, `Integer`, `Float`, `Char`, `String`, `Bytes`, `Option`, `Newtype`, `Sequence`, `Mapping`, `Enum`, `Tagged`, `Other`.
- **R322** Value-free. `ser::Error::custom` and `de::Error::custom` discard their message; `invalid_type` and `invalid_value` keep only the `Category` of `Unexpected`; `invalid_length` keeps the number; `unknown_field` and `unknown_variant` drop the input name and keep the static expected list; `missing_field` and `duplicate_field` keep the static name; every provided `de::Error` method is overridden (the defaults format the offending value). `Display` and `Debug` of every error show kind and numeric location only; the path is structured data, never printed (`Debug` of `Segment` is redacted). A sentinel test proves it. The mapping of the `de::Error` methods:

  | Method | Result |
  | --- | --- |
  | `custom` | `Custom` |
  | `invalid_type` | `TypeMismatch { expected: None, found: Category of Unexpected }` |
  | `invalid_value` | `InvalidValue { found: Category of Unexpected }` |
  | `invalid_length` | `InvalidLength { len }` |
  | `unknown_variant` | `UnknownVariant { expected }` |
  | `unknown_field` | `UnknownField { expected }` |
  | `missing_field` | `MissingField { field }` |
  | `duplicate_field` | `DuplicateField { field }` |

- **R323** Path. Built from the root. A mapping step is `Segment::Key(text)` for a scalar key (decoded text, also for non-string scalars), a sequence step is `Segment::Index`. A key that is a collection or tagged node cannot be addressed: the path stops at the mapping that holds it. A tagged-enum tag adds no segment. Path steps are added only when an error passes a container accessor (no cost on success).
- **R324** Location. From text, `at` is the location of `Document::span_of(&path)`, falling back to the longest addressable prefix and finally to the document start; an error inside an alias or merge points at the alias or merge source (outermost written site). `missing_field` and `InvalidLength` point at the mapping or sequence; `unknown_field` at the entry's value. `from_value` errors have `at: None`. `DeError::Yaml` keeps the `Location` of its `YamlError`.
- **R325** `YamlError` passthrough. Errors of parsing and composing are never reclassified or changed.

## Serializer

- **R326** `SerError`. `#[non_exhaustive]`, `Clone`, `PartialEq`, `Eq`, `thiserror`, value-free. `SerKind` variants:

  | Variant | Meaning |
  | --- | --- |
  | `Custom` | a message from the source type, discarded |
  | `Unsupported { what }` | a request outside the layer (`i128`, `u128`) |
  | `DuplicateKey` | an equal map key was serialized twice |
  | `Limit(LimitKind)` | `Depth`, `Nodes` or `ScalarBytes` (R333) |
  | `Marker` | a malformed `$pawells-yaml::Tagged` (R332) |
  | `ReservedKey` | a mapping key or variant key is the reserved key (R331) |
  | `Emit(EmitError)` | the serialized `Value` could not be written as text: outside the emit domain or beyond a limit of the emitter; from `to_string` and `to_string_with` only (`spec-emit.md`, R357, R358) |

- **R330** Mapping serde to `Value`:

  | serde | `Value` |
  | --- | --- |
  | `bool` | `Bool` |
  | `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32` | `Number`, signed |
  | `u64` | `Number` signed, or `UInt` above `i64::MAX` |
  | `f32` | `Number` float, widened exactly |
  | `f64` | `Number` float as is, non-finite kept |
  | `char`, `str`, `String` | `String` |
  | bytes | `Sequence` of integers |
  | none, unit, unit struct | `Null` |
  | `Some(x)`, newtype struct | transparent |
  | seq, tuple, tuple struct | `Sequence` |
  | map, struct | `Mapping` (struct fields in declaration order) |
  | unit variant | `String(variant)` |
  | newtype, tuple, struct variant | one-entry `Mapping` `Variant: payload` |
  | `i128`, `u128` | `Unsupported` |

- **R331** Keys and duplicates. Any serialized value may be a key (`Mapping` has `Value` keys, so a complex key survives); an equal key twice is `SerKind::DuplicateKey`. A key equal to the reserved key `$pawells-yaml::tagged` (R311) is `SerKind::ReservedKey`, since a typed read would reject the result. The key is checked before its value is serialized, so a reserved key wins over any error of the value; a duplicate key is raised after the value. This covers map keys, struct and struct variant fields and the key of a newtype, tuple or struct variant (through `rename`). Only keys are reserved: the same text as a value, a unit variant included, is written. `to_value` of a caller-built `Value` that holds such a mapping fails, as `from_value` of it does; `emit` writes it. `#[serde(flatten)]` on a `Tagged` field, on an `Option<Tagged>` field that is `Some`, or on a `Value` field that holds a tagged node makes serde write the field of the marker (R332) as an entry of the enclosing mapping, so it is this error and the tag is not silently turned into data. Through `flatten` the serializer receives an ordinary map entry, so it cannot tell this case from data with that key. Tests: `the_reserved_key_is_not_written` and `a_flattened_tagged_node_is_a_reserved_key_error` in `tests/yaml_serde_to_string.rs`.
- **R332** Tagged marker on write. `Tagged::serialize` calls `serialize_struct("$pawells-yaml::Tagged", 1)` with one field `$pawells-yaml::tagged` holding the tuple `(tag, value)`; `ValueSerializer` turns exactly that shape into `Value::Tagged`; any other shape under that struct name is `SerKind::Marker`. The pair is written with `serialize_tuple`: a sequence or a tuple struct is not the pair, while `Some` and newtype structs around the tuple are allowed. An internally tagged newtype variant around a `Tagged`, or around a `Value` that holds a tagged node, is `SerKind::Marker` too: serde passes the marker struct on with the enum's tag as a second field.
- **R333** Budgets on write. `to_value_with` counts depth against `min(max_depth, 256)` (root container level 1), every produced value against `max_nodes` and scalar strings against `max_scalar_bytes`.
  - **Tags.** A single tag adds no level, so a parsed `Value`, which never nests tags, is measured by its containers alone. A tag directly inside another tag is one level, shared with the containers around and inside it: `k` tags around a scalar use `k - 1` levels. A tag is directly inside another when it is the marker field (R332) or an element of the `(tag, value)` pair with nothing but `Some` and newtype structs in between. A level beyond the ceiling is `SerKind::Limit(Depth)`, returned before anything below it is serialized.
  - **Wrappers.** `Some` and newtype structs add no level. More than 1024 of them on one path from the root is `SerKind::Limit(Depth)`, whatever `max_depth` is. Containers, variants and tags do not restart the count; the wrappers of siblings do not add up. The ceiling leaves four wrappers for each of 256 levels. Only the wrappers that reach `ValueSerializer` are counted. Serde's adapters for `flatten` and for internally tagged newtype variants pass some on to themselves (`flatten`: `Some` and newtype structs; internally tagged: newtype structs), so such a run is neither counted nor bounded.
  - **Recursion.** These two ceilings bound how often the serializer recurses on one path; the only steps that count against neither are the two of a single tag (marker to pair, pair to element). Recursion that makes no call on `ValueSerializer` is not visible to it and is not bounded: a `Serialize` implementation that delegates directly (an untagged newtype variant), the serde adapters named above, and serde's buffering of content that an adapter replays later, which recurses while it fills the buffer, before any ceiling applies. Test: `wrappers_behind_serde_adapters_are_not_counted` in `src/yaml/serde/ser.rs`.
  - **Stack.** No stack size is guaranteed to be enough for every accepted value, and none is a target of the ceilings: the size of a frame depends on the build and on the `Serialize` implementations. Observed on Windows only, and no guarantee: a debug build needs about 1.7 to 2.4 MiB for 256 levels, about 6 to 8.4 MiB for 1024 wrappers through large hand-written implementations and for the longest accepted path, while a release build needs up to about 1.3 MiB; 64 levels without wrappers stay under 1 MiB, and a derived chain of newtype structs and `Option`s that uses the whole wrapper budget converts on 1 MiB. Other targets, wasm32 included, are not measured. A caller on a small stack lowers `max_depth` and runs deep work on a thread of its own size; the wrapper ceiling cannot be lowered.

## Value impls

- **R334** `Value`, `Number`, `Mapping`, `Tag` and `Tagged` implement `Serialize` and `Deserialize`: `Value` as unit, bool, number, string, sequence, map, marker; `Number` keeps integer versus float; `Mapping` as a map with `Value` keys (a duplicate key from a foreign source is a `de::Error::custom` failure); `Tag` as a string.
- **R335** Foreign transport. `Value::deserialize` on any serde deserializer recognizes the marker map only as the single first key `$pawells-yaml::tagged` with a `(string, value)` pair; other maps are mappings. A foreign serializer sees a struct named `$pawells-yaml::Tagged`.

## Laws, limits, platforms and documentation

- **R336** Laws, each a test: `to_value(&v) == v` for every `Value` within the budgets of R333 that holds no mapping with the reserved key (R331); `from_value::<Value>(&v) == v` for every `Value` within the budgets of R304 without that key; what `to_value_with` accepts, `from_value_with::<Value>` reads back under the same `Limits` (R315); `from_str::<Value>(t) == parse(t)` and per document `== parse_all(t)`; `from_value(to_value(x)) == x` for derived types except the lossy serde cases (`Option<Option<T>>`, `f32` NaN payloads). R359 states the law of `to_string` followed by `from_str`.
- **R337** Limits. Text origin inherits the composer's `Limit(...)` errors unchanged; value origin (R304, nested tags of R315 included) and the serializer (R333) add `Limit(Depth)`, `Limit(Nodes)` and `Limit(ScalarBytes)`; the wrapper ceiling of R315 adds `DataKind::Limit(Depth)` on both origins; the depth ceiling of serde code is `min(max_depth, 256)` (R315); what the serializer counts against it, and its separate wrapper ceiling, are in R333.
- **R338** wasm32. Same surface and behaviour; no thread, clock or `Instant`; arena ids are `usize` bounded by `max_nodes` (at most `u32::MAX`).
- **R339** Documentation and tests. README serde examples are fenced `rust,ignore` and mirrored verbatim in `tests/yaml_readme_serde.rs` (a test checks the mirror); test files `serde_wire`, `serde_value`, `serde_errors`, `serde_limits`, `serde_properties`, `serde_to_string`, all `#![cfg(feature = "serde")]`; stored vectors in `tests/data/yaml/serde/`.

## Limitations

- Serde's buffering for untagged enums, internally tagged enums and `flatten` reads through `deserialize_any`, which types plain scalars by the core schema; a `String` field holding `1.10` read through that buffer fails (R313). Use concrete types or `Value`.
- No borrowing reader (R318) and no `from_slice` (R302).
- `i128` and `u128` are unsupported (R305, R330).
- The key `$pawells-yaml::tagged` cannot appear in typed data, neither read (R311) nor written (R331). So `#[serde(flatten)]` on a `Tagged` field, or on a `Value` field holding a tagged node, is an error of `to_value` and `to_string`, and an internally tagged newtype variant around a tagged node is `SerKind::Marker` (R332).
- A type that wraps itself and is read from serde's buffer (untagged and internally tagged enums, `flatten`, an adjacently tagged enum with the content before the tag) is not bounded (R315).
- A `custom` message and the text of `expecting` are discarded, so errors from `FromStr`-based fields carry the kind and the location but not the target's message (R322).
