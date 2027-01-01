# pawells-core: yaml module

## Description

`pawells_core::yaml` is a strict YAML 1.2.2 core-schema parser with a lossless concrete syntax tree, and an emitter. The contract is in [`SPEC.md`](./SPEC.md).

- Strict parse of YAML text with bounded depth, size, node count and alias expansion.
- Lossless CST: the input text is recoverable byte for byte from the tree, comments and spans included.
- Dynamic value model composed from the tree (aliases, tags and merge keys resolved).
- Emitter: writes a value as new block-style YAML text that parses back to it.
- Optional typed layer behind the `yaml-serde` feature: deserialize text or a `Value` into any type, with path and location in errors, and serialize any type to a `Value` or to text.
- No I/O, clock or entropy; builds on native and `wasm32-unknown-unknown`.

The feature `yaml` adds the module and needs only `thiserror`. `yaml-serde` adds the typed layer below and turns `yaml` on.

## Usage

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.4", registry = "pawells", features = ["yaml"] } # or "yaml-serde"
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage).

Parse one document into a value:

```rust
use pawells_core::yaml::{Number, Options, Value};

let value = pawells_core::yaml::parse("name: demo\nports: [80, 443]\n", &Options::new())?;
let ports = value
    .as_mapping()
    .and_then(|map| map.get_str("ports"))
    .and_then(Value::as_sequence);
assert_eq!(ports.map(<[Value]>::len), Some(2));
let first = ports.and_then(<[Value]>::first).and_then(Value::as_number);
assert_eq!(first.and_then(Number::as_i64), Some(80));
# Ok::<(), pawells_core::yaml::YamlError>(())
```

`parse_all` composes every document of a stream and returns a list; `parse` requires exactly one.

Keep the lossless tree, read spans and compose:

```rust
use pawells_core::yaml::{Options, Path, Stream};

let text = "base: &b {x: 1} # defaults\nuse: *b\n";
let stream = Stream::parse(text, &Options::new())?;
assert_eq!(stream.text(), text);
let doc = stream.documents().next().expect("one document");

// Explicit entries are found in the tree; the span is the written site.
let base = doc.get(&Path::root().key("base")).expect("explicit entry");
assert_eq!(base.text(), "{x: 1}");

// A path through an alias reports the alias as the written site.
let site = doc.span_of(&Path::root().key("use").key("x")).expect("found");
assert_eq!(&text[site.start..site.end], "*b");

assert!(doc.value()?.as_mapping().is_some());
# Ok::<(), pawells_core::yaml::YamlError>(())
```

`Stream::parse` checks syntax only; composing (`Document::value`, `parse`, `parse_all`) adds the schema, alias resolution, merge keys and the duplicate-key check.

Check a file the way a linter would, tolerating repeated keys and reporting the location of a failure:

```rust
use pawells_core::yaml::{DuplicateKeys, Options};

let lenient = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
assert!(pawells_core::yaml::parse_all("a: 1\na: 2\n", &lenient).is_ok());
assert!(pawells_core::yaml::parse_all("a: 1\na: 2\n", &Options::new()).is_err());

match pawells_core::yaml::parse_all("a: [1, 2\nb: 3\n", &lenient) {
    Ok(_) => unreachable!("the flow sequence is never closed"),
    Err(error) => {
        // Errors carry a fixed reason and a location, never input text.
        let at = error.location().expect("syntax errors are located");
        assert!(at.position.line >= 1);
    }
}
```

## Emitting

`emit` writes a `Value` as one YAML document; `emit_all` writes a slice of values as a stream, with a `---` line between documents. No feature is needed.

```rust
use pawells_core::yaml::{EmitOptions, Options, emit, parse};

let value = parse("{name: demo, version: '1.10', ports: [80, 443]}", &Options::new())?;
let text = emit(&value, &EmitOptions::new())?;
assert_eq!(text, "name: demo\nversion: '1.10'\nports:\n  - 80\n  - 443\n");
assert_eq!(parse(&text, &Options::new())?, value);
# Ok::<(), Box<dyn std::error::Error>>(())
```

The emitter writes new text from the value alone: comments, anchors, styles and layout of a source text are not kept. Collections are written in block style (empty ones as `[]` and `{}`), and a string that another type or syntax could claim, under YAML 1.2 or 1.1, is quoted. `EmitOptions` sets the indentation step (`with_indent`, 2 to 8, default 2), whether literal block scalars are written (`with_block_scalars`, on by default) and the limits (`with_limits`).

A value that cannot be written so that it reads back is an `EmitError`, never altered: a tagged null, bool or number, a nested tag, a tag with no written form, or two keys that differ only in `NaN` bits. The one normalisation is that every `NaN` is written `.nan` and reads back as `f64::NAN`. The contract is `spec-emit.md`.

## Typed layer (feature `yaml-serde`)

The feature `yaml-serde` adds `from_str`, `from_str_with`, `from_str_all`, `from_value`, `from_value_with`, `to_value`, `to_value_with`, `to_string`, `to_string_with`, `DocumentDeserializers`, `DocumentDeserializer`, the error types `DeError`, `SerError`, `DataKind`, `SerKind` and `Category`, and `Serialize` and `Deserialize` for `Value` and its parts. The contract is `spec-serde.md`; `to_string` is in `spec-emit.md`. The examples below are compiled by `tests/yaml_readme_serde.rs`, which also checks that they match this file.

Read one document into a struct:

```rust,ignore
use pawells_core::yaml::from_str;
use serde::Deserialize;

#[derive(Debug, Deserialize, PartialEq)]
struct Job {
    image: String,
    script: Vec<String>,
    retry: Option<u8>,
}

let job: Job = from_str("image: rust:1\nscript: [cargo test]\n")?;
assert_eq!(job.image, "rust:1");
assert_eq!(job.script, ["cargo test"]);
assert_eq!(job.retry, None);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Read a stream one document at a time; each document is composed when it is read and dropped afterwards:

```rust,ignore
use pawells_core::yaml::{DocumentDeserializers, Options, Stream};
use serde::Deserialize;
use std::collections::BTreeMap;

let stream = Stream::parse("a: 1\n---\na: 2\n", &Options::new())?;
let mut total = 0;
for document in DocumentDeserializers::new(&stream) {
    let map = BTreeMap::<String, u32>::deserialize(document)?;
    total += map.get("a").copied().unwrap_or(0);
}
assert_eq!(total, 3);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Convert between `Value` and typed data:

```rust,ignore
use pawells_core::yaml::{Value, from_str, from_value, to_value};

let value: Value = from_str("ports: [80, 443]\n")?;
let ports: Vec<u16> = match value.as_mapping().and_then(|map| map.get_str("ports")) {
    Some(found) => from_value(found)?,
    None => Vec::new(),
};
assert_eq!(ports, [80, 443]);
let back = to_value(&ports)?;
assert_eq!(back.as_sequence().map(<[Value]>::len), Some(2));
# Ok::<(), Box<dyn std::error::Error>>(())
```

Write typed data as text; `to_string_with` takes `EmitOptions`:

```rust,ignore
use pawells_core::yaml::{from_str, to_string};
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, PartialEq, Serialize)]
struct Step {
    image: String,
    script: Vec<String>,
}

let step = Step {
    image: "1.10".to_owned(),
    script: vec!["cargo test".to_owned()],
};
let text = to_string(&step)?;
assert_eq!(text, "image: '1.10'\nscript:\n  - cargo test\n");
assert_eq!(from_str::<Step>(&text)?, step);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`to_string` is `to_value` followed by `emit`, so the budgets of both apply, and a failure of the second step is `SerKind::Emit`. Text it returns reads back as an equal value, with the exceptions of R359 (`spec-emit.md`): for example, `Some(())` reads back as `None`.

An error from text carries a location and a path; neither prints a key or a value:

```rust,ignore
use pawells_core::yaml::from_str;

let error = from_str::<Vec<u8>>("- 1\n- 300\n").expect_err("300 does not fit a u8");
let at = error.location().expect("text errors are located");
assert_eq!(at.position.line, 2);
assert_eq!(error.path().len(), 1);
```

A node with a tag the schema does not know (such as `!reference`) is kept as `Value::Tagged`:

```rust,ignore
use pawells_core::yaml::{Value, from_str};

let steps: Vec<Value> = from_str("[!reference [.setup, script], make]\n")?;
let tagged = steps.first().and_then(Value::as_tagged).expect("tagged");
assert_eq!(tagged.tag().as_str(), "!reference");
assert_eq!(steps.get(1).and_then(Value::as_str), Some("make"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

Reads are strict: a plain scalar is typed by the core schema and a request for another type is an error, with these exceptions.

| Request | Behaviour |
| --- | --- |
| a plain scalar read as `String` | its source text, including `1.10`, `~`, `null` and the empty scalar |
| a plain decimal integer (`5`) read as `f32` or `f64` from text | accepted; from a `Value` integer it is a type error |
| a quoted or block scalar read as a number, bool or null | type error, never coerced |
| a tagged node read as a plain type | type error; accepted by `Value`, by `Tagged` and by enums with a local `!Name` tag (see the limitations below) |

Limitations:

- From text, the scalar after a `!Variant` enum tag is always a string, so the tagged form cannot express a unit variant (`!Variant`, `!Variant ~`). No scalar tagged form exists for a bool, number or unit payload, or for an `Option` of one, nor in general for an `Option` other than one that accepts a string. An `Option<String>` payload is never `None`; an `Option` of a collection can be `Some`, from a tagged sequence or mapping, but never `None`. Write `Variant` for a unit variant and `Variant: payload` otherwise. Tagged sequence and mapping payloads work, and `from_value` keeps the type of a tagged value.
- Untagged and internally tagged enums and `#[serde(flatten)]` read through serde's buffer, which types plain scalars by the core schema; a `String` field holding `1.10` fails there. Use concrete types or `Value`.
- Strings are always owned: there is no borrowing reader and no `from_slice` (parse bytes with `Stream::from_slice` and use `DocumentDeserializers`).
- `i128` and `u128` are unsupported.
- A mapping with the key `$pawells-yaml::tagged` is rejected by the typed layer, on read and on write.
- `#[serde(flatten)]` on a `Tagged` field, or on a `Value` field that holds a tagged node, cannot keep the tag: `to_value` and `to_string` fail with `SerKind::ReservedKey`. An internally tagged newtype variant around a tagged node fails with `SerKind::Marker`.
- The typed layer recurses on nesting and on `Option` and newtype structs, and guarantees no stack size: on a small thread, lower `max_depth` or run deep work on a thread with a larger stack. A type that wraps itself, such as `struct R(Option<Box<R>>)`, is a depth error after 1024 wrappers, except when read through serde's buffer (untagged and internally tagged enums, `flatten`, an adjacently tagged enum with the content before the tag), where it is not bounded. The tests that reach the ceiling run on 16 MiB or larger stacks; the 1024 wrappers of a debug build do not fit the default 2 MiB of a test thread.
- Error messages from the target type (`custom`) are discarded, so errors show the kind and the location only.

## Options and limits

`Options` is built with `Options::new()` and `with_limits`, `with_duplicate_keys` (`Error`, the default, or `LastWins`) and `with_merge_keys` (on by default; `<<` merges a mapping or a sequence of mappings, explicit keys win). Defaults are the strict ones.

| Limit | Default | Error |
| --- | --- | --- |
| `max_bytes` | 8 MiB of text; also the bytes (scalar text and tags) that alias expansion copies, per document for `parse` and `Document::value`, across the stream for `parse_all` and `from_str_all` | `Limit(Bytes)`; `Limit(ScalarBytes)` for alias copies |
| `max_depth` | 64 collection levels; composing (to a `Value` or a typed target) and the serde layer (`from_value` included) cap it at 256 (`Limits::MAX_COMPOSE_DEPTH`), because dropping, cloning and comparing a `Value` recurse per level; the emitter caps it at 256 too, so its output composes under the same limits; `Stream::parse` applies it uncapped. Serializing and `from_value` also count a tag directly inside another tag. Serializing, and reading into a type, reject more than 1024 `Some` and newtype structs on one path | `Limit(Depth)` |
| `max_nodes` | 1 000 000 (alias expansions and merged entries counted); per document for `parse` and `Document::value`, across the stream for `parse_all`, `from_str_all` and `DocumentDeserializers` | `Limit(Nodes)` |
| `max_scalar_bytes` | 1 MiB | `Limit(ScalarBytes)` |
| `max_documents` | 10 000 | `Limit(Documents)` |
| `max_anchors` | 10 000 | `Limit(Anchors)` |
| `max_tag_directives` | 64 | `Limit(TagDirectives)` |

The emitter takes its limits from `EmitOptions::with_limits`: `max_bytes` and `max_nodes` bound the whole output (all documents of `emit_all` together, as `parse_all` reads them back), and `max_depth`, `max_scalar_bytes` (written tags included) and `max_documents` apply; the anchor and tag directive limits are not used. A violation is `EmitError::Limit`.

Each limit has a `with_*` builder on `Limits`; values above `u32::MAX` are clamped. Errors never contain input text, keys or values, and `Debug` of the value types is redacted.

## Security notes

- Merge keys (`<<`) are a YAML 1.1 extension, the one 1.1 type the parser keeps. They are on by default because configuration files commonly use them (`<<: *defaults`).
- Merging cannot bypass the limits: the entries a merge copies come from alias expansion, which is charged to `max_nodes` (and the copied bytes to `max_bytes`) before anything is copied, so an alias bomb reached through `<<` fails with `Limit(Nodes)`.
- For untrusted input that does not need merge keys, turn merge keys off with `Options::new().with_merge_keys(false)`; `<<` is then an ordinary key:

```rust
use pawells_core::yaml::Options;

let strict = Options::new().with_merge_keys(false);
let value = pawells_core::yaml::parse("base: &b {x: 1}\nuse: {<<: *b}\n", &strict)?;
let used = value.as_mapping().and_then(|map| map.get_str("use")).and_then(|v| v.as_mapping());
assert!(used.and_then(|map| map.get_str("<<")).is_some());
assert!(used.and_then(|map| map.get_str("x")).is_none());
# Ok::<(), pawells_core::yaml::YamlError>(())
```

## wasm32

The module builds for `wasm32-unknown-unknown` with the same API as on native targets: no clock, threads, I/O or OS dependency.

## Conformance

The module runs the vendored YAML test suite. The cases that do not yet pass are in `tests/data/yaml/yaml-test-suite/known-failures.txt`; a case that starts to pass must be removed from it.

## Development

```bash
cargo test -p pawells-core --no-default-features --features yaml-serde
cargo clippy -p pawells-core --all-targets --no-default-features --features yaml-serde
```

## License

MIT; see [LICENSE](../../LICENSE). The test data in `tests/data/yaml/yaml-test-suite/` is from the YAML test suite, also under the MIT license (see the `LICENSE` file there), and is not in the published crate.
