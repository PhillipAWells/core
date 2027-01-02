# pawells-core: yaml module Specification

This document is the contract the implementation follows. It is an index: the requirements are in the fragments beside this file, listed in "Contents". Requirement ids are `R<n>`.

See `README.md` for usage and `RULES.md` for the module map and maintenance rules.

## Purpose

`pawells_core::yaml` is a strict YAML 1.2.2 core-schema parser with a lossless concrete syntax tree, and an emitter.

- Parses YAML text into a lossless CST and composes a dynamic value.
- Writes a dynamic value as new YAML text that parses back to it (`spec-emit.md`).
- Security limits bound input and output size, nesting depth, node count (alias expansion included), scalar size and the number of documents, anchors and `%TAG` directives.
- Optional typed (serde) layer behind the `yaml-serde` feature (`spec-serde.md`).

The module performs no I/O and holds no clock or entropy source. The algorithms that parse and compose the input, and the emitter's walk, are iterative, so the nesting of a text never becomes native recursion there. The exceptions recurse under stated bounds: the emitter's `NaN` key collision check, on keys that have passed the depth check of at most 256 levels (R356), and the typed layer, under its depth and wrapper ceilings (R315, R333, which also name what they do not bound). No stack size is guaranteed. Comparing, cloning, hashing and dropping a `Value` recurse on its depth; composing caps the depth at `Limits::MAX_COMPOSE_DEPTH` (256) whatever `max_depth` says, so every composed value is bounded (R205, R213, R37).

## Kind, features and dependencies

- Feature `yaml`; native and `wasm32-unknown-unknown`.
- Feature `yaml-serde` enables `yaml` and `dep:serde` without `derive`; the library implements `Serialize` and `Deserialize` by hand.
- Dependencies: `thiserror`; optional `serde`.
- No other crate is used, and no other YAML library serves as a test oracle: the vendored yaml-test-suite is data.

## Contents

| Fragment | Requirements | Content |
| --- | --- | --- |
| `spec-source.md` | R1-R19 | `Span`, `Position`, `Location`, `LineIndex`, encodings, line breaks, `Limits`, `Options`, error enums and kinds |
| `spec-value.md` | R20-R37 | `Value`, `Number`, `Mapping`, `Tag`, `Path`, order and equality, redacted `Debug` |
| `spec-resolve.md` | R40-R49 | core-schema scalar typing and tag coercion |
| `spec-conformance.md` | R50-R59 | vendored yaml-test-suite, known-failures ratchet, test support code, dump helper |
| `spec-corpus.md` | R60-R64 | configuration corpus contract |
| `spec-scanner.md` | R70-R89 | token model, contiguity, indentation, simple keys, flow context |
| `spec-plain.md` | R90-R99 | plain scalars |
| `spec-quoted.md` | R100-R109 | single- and double-quoted scalars |
| `spec-block-scalar.md` | R110-R119 | literal and folded block scalars |
| `spec-props.md` | R120-R129 | anchors, aliases, tags, directives |
| `spec-cst.md` | R130-R149 | arena, node and token kinds, invariants I1-I3, navigation, comment attachment |
| `spec-parser.md` | R150-R166 | parser core: documents, directives, tree shape, limits, contract for the collection drivers |
| `spec-parser-block.md` | R167-R179 | block sequences and mappings |
| `spec-parser-flow.md` | R230-R239 | flow collections |
| `spec-events.md` | R180-R189 | event projection and the event-golden harness |
| `spec-compose.md` | R190-R214 | composer: typing, tags, anchors, aliases, budgets, duplicates |
| `spec-merge.md` | R215-R219 | merge keys |
| `spec-document.md` | R220-R229 | `Stream`, `Document`, `NodeRef` and the other views |
| `spec-serde.md` | R300-R339 | typed layer (feature `yaml-serde`): entry points, deserializer hints, errors, `to_value`, `Value` impls |
| `spec-emit.md` | R340-R379 | emitter: `emit`, `emit_all`, `EmitOptions`, `EmitError`, layout, quoting, tags, budgets; `to_string` (feature `yaml-serde`) |

## Public API

Every public item has exactly one path, at the module root; the modules are private (R220). The rustdoc of each item is the detailed contract.

Source, options and errors (`spec-source.md`):

- `Span` (byte range, half-open), `Position` (1-based line and column in Unicode scalar values), `Location` (a span with the position of its start), `LineIndex`.
- `Limits` (`#[non_exhaustive]`, `Copy`): `max_bytes` 8 MiB (a parsed `Stream` takes about 6 bytes of syntax tree per input byte for block-style text, up to about 80 for dense flow text; the tree stores `u32` offsets), `max_depth` 64, `max_nodes` 1 000 000, `max_scalar_bytes` 1 MiB, `max_documents` 10 000, `max_anchors` 10 000, `max_tag_directives` 64; one `with_*` builder and one getter per field; values are clamped to `u32::MAX`. `Limits::MAX_COMPOSE_DEPTH` (256) caps `max_depth` for composing to a `Value` or a typed target; emitting applies the same cap, so emitted text composes under the same limits (R355); parsing to a `Stream` applies `max_depth` alone. `parse`, `Document::value` and `from_str` apply `max_nodes` and the alias copy budget per document; `parse_all`, `from_str_all` and `DocumentDeserializers` apply them to the whole stream (R203, R204).
- `Options` (`#[non_exhaustive]`, `Copy`): `Options::new()` with `with_limits`, `with_duplicate_keys` and `with_merge_keys`. `DuplicateKeys` is `Error` (default) or `LastWins`; merge keys (a YAML 1.1 extension, R215) are applied by default for configuration-file compatibility, their copies are charged to `max_nodes` through alias expansion (R219), and untrusted input that does not need them should be read with `with_merge_keys(false)`.
- `YamlError` (`#[non_exhaustive]`): `Syntax { kind, at }`, `Limit { limit, at }`, `Semantic { kind, at }` and `Encoding { kind }`, with `SyntaxKind`, `LimitKind`, `SemanticKind` and `EncodingKind`; `location()` returns the `Location` or `None`.

Lossless layer (`spec-document.md`, `spec-cst.md`, `spec-events.md`):

- `Stream::parse(&str, &Options)` and `Stream::from_slice(&[u8], &Options)` build the CST and check syntax only: no schema, no duplicate keys, no alias resolution. `Stream::text` is the input byte for byte; `documents` (returns the `Documents` iterator), `events` (eager, `Result` of the `Events` iterator) and `position` read it; the line index is built on first use.
- `Document`: `root`, `directives`, `value` (composes under the stream's options), `get(&Path)` and `span_of(&Path)`.
- Views: `NodeRef`, `TokenRef`, `MappingRef`, `SequenceRef`, `ScalarRef`, `EntryRef`, with `NodeKind`, `ScalarStyle` and `TokenKind`. Comments are tokens, reachable through `leading_comments` and `trailing_comment`.
- `Documents` (iterator over the `Document`s of a `Stream`, from `Stream::documents`) and `Events` (iterator over the `Event`s, from `Stream::events`) are public iterator types exported from the module root.
- `Event` and `EventKind`: the event vocabulary of the YAML test suite, with spans and no text.

Semantic layer (`spec-value.md`, `spec-compose.md`):

- `Value` (`Null`, `Bool`, `Number`, `String`, `Sequence`, `Mapping`, `Tagged`; `Hash` agrees with `Eq`), `Number` (signed, unsigned above `i64::MAX`, float), `Mapping` (insertion ordered, equality and hashing ignore order; `remove`, `retain`, `iter_mut`, `values_mut`), `Tagged`, `Tag`, `Path` and `Segment`.
- `parse(&str, &Options)` composes exactly one document; `parse_all` composes every document.

Typed layer, feature `yaml-serde` (`spec-serde.md`), one path each at the module root:

- `from_str`, `from_str_with` (exactly one document), `from_str_all` (every document), `from_value`, `from_value_with` (under `Limits`), `to_value`, `to_value_with`; the plain forms use default `Options` and `Limits`.
- `to_string` (default `EmitOptions`) and `to_string_with` write one document: `to_value_with` followed by `emit` (`spec-emit.md`).
- `DocumentDeserializers` (iterates the documents of a `Stream`, composing each when used) and `DocumentDeserializer`.
- `Serialize` and `Deserialize` for `Value`, `Number`, `Mapping`, `Tag` and `Tagged`; `Value::Tagged` crosses foreign formats as the marker struct `$pawells-yaml::Tagged`.
- Errors: `DeError` (`Yaml(YamlError)` unchanged, or `Data { kind, at, path }`) with `DataKind` and `Category`; `SerError` with `SerKind` (`SerKind::Emit` wraps the `EmitError` of the writing step of `to_string`). All are `#[non_exhaustive]` and value-free: they show a kind and a numeric location, and the path is structured data that is never printed (R322).
- Reads are strict with two documented exceptions (a plain scalar read as a string yields its source text; a text-origin decimal integer reads as a float); tagged nodes are never silently dropped; the key `$pawells-yaml::tagged` is reserved, and the typed layer rejects it on read and on write.

Emitting (`spec-emit.md`), without a feature:

- `emit(&Value, &EmitOptions)` writes one document and `emit_all(&[Value], &EmitOptions)` a stream of documents. The text is block style with LF line breaks and parses back to the values under the same limits; a value that cannot be written so is an error, never altered (every `NaN` reads back as `f64::NAN`).
- `EmitOptions` (`#[non_exhaustive]`, `Copy`): `with_indent` (2 to 8), `with_block_scalars` and `with_limits`.
- `EmitError` (`#[non_exhaustive]`, `Copy`): `UnsupportedTag`, `TaggedScalar`, `NestedTag`, `DuplicateKey`, `Limit(LimitKind)` and `Internal`.
- With feature `yaml-serde`, `to_string` and `to_string_with` write any `Serialize` type (typed layer above).

Not declared: editing (`Stream::apply`).

## Errors

- `YamlError::kind()` (`syntax`, `limit`, `semantic`, `encoding`) and `EmitError::kind()` (the variant name in snake case, `limit` for every `Limit`) return closed, value-free `&'static str` labels, for example for metrics.
- Errors are `thiserror` enums, `#[non_exhaustive]`, with fixed reasons. No `Display` or `Debug` output of an error contains input text, a key or a value (R18).
- `EmitError` follows the same rule and carries no location and no path (R357).
- `Debug` of `Value`, `Mapping`, `Number`, `Tagged`, `Tag`, `Path` and `Segment` is redacted (R35); `Debug` of `Stream` and of every view shows counts, kinds and spans only (R221).
- An invariant violation inside the module is `SyntaxKind::Internal`, never a panic (R19). Library code uses no `unwrap`, `expect` or indexing.

## Invariants

The CST invariants (`spec-cst.md`, R136 to R139), checked by `Cst::verify` and by the conformance harness for every accepted input:

- I1: the token texts, in order, concatenate to the source text.
- I2: a node's span runs from the start of its first token to the end of its last token; a node without tokens is an empty span at its position.
- I3: trivia (whitespace, line breaks, comments, the byte order mark) is never dropped.

Accepted input is never normalised.

## Resolved points

How the module settles points that YAML or its users could read two ways, each stated as a requirement in the fragment named.

- Typing (`spec-resolve.md`, `spec-compose.md`): plain scalars follow the YAML 1.2.2 core schema (null, bool, `0o` and `0x` integers, floats, `.inf`, `.nan`); quoted and block scalars are strings. An integer outside `i64` and `u64` is `Semantic(IntegerOutOfRange)`, never a float. A `%YAML 1.1` document is typed under the 1.2 core schema (R194).
- Tags (R195 to R197): handles expand under the `%TAG` directives of the document; `!!str`, `!!int`, `!!float`, `!!bool`, `!!null`, `!!map` and `!!seq` coerce or validate (`Semantic(TagMismatch)`); `!` forces a string or keeps the collection; every other tag, including `!reference`, is kept as `Value::Tagged`.
- Merge keys (`spec-merge.md`): the plain `<<` key with a mapping, an alias to one, or a sequence of those; explicit keys win, earlier sources win; off with `with_merge_keys(false)`. The one YAML 1.1 type kept.
- Duplicate keys: `Stream::parse` never checks them; the composer rejects them under `DuplicateKeys::Error` and keeps the first position with the last value under `LastWins`.
- Positions (R2 to R4): line breaks are LF, CR and CRLF; NEL, LS and PS are content; a leading byte order mark is zero-width; a tab is one column; offsets are byte offsets into the original text.
- Documents (R229): `parse` needs exactly one document (`Semantic(ExpectedOneDocument)` otherwise); a text of only comments has no documents.
- Encodings (R7, R222): UTF-8 only; a UTF-8 byte order mark is kept as the first token; UTF-16 and UTF-32 byte order marks and invalid UTF-8 are `Encoding` errors.
- Tabs: forbidden as indentation, allowed as separation and inside scalars, per the spec; the conformance data decides the edge cases.
- Comments (`spec-cst.md`): leading comments are the run of comment-only lines directly above an entry or item with no blank line between; the trailing comment is the one on the same line after the entry's last token.
- Aliases (R200, R201, R203): an alias refers to the latest anchor of its name written before it in the same document; a recursive alias and an unknown alias are semantic errors; alias expansion is counted against `max_nodes` before anything is copied.

## Deviations

Where the default behaviour differs from what the vendored yaml-test-suite lists as valid.

- Duplicate keys: the suite lists cases `2JQS` (two entries with an empty key) and `X38W` (an alias key equal to an earlier key of the same flow mapping) as valid. `Stream::parse` accepts both. The composer rejects both under the default `DuplicateKeys::Error` with `Semantic(DuplicateKey)`, because YAML 1.2 requires unique keys and the default stays strict. To accept them, opt in with `Options::new().with_duplicate_keys(DuplicateKeys::LastWins)`. `tests/yaml_suite_values.rs` checks the two cases under `LastWins` and pins them as the only valid cases the default rejects (`DUPLICATE_KEY_CASES`).

## Behaviour to note

Behaviour that callers may not expect and that is intended. The requirement named is the normative statement.

- Alias copy budget (R204, `spec-compose.md`): the scalar text and resolved tag bytes that alias expansion would copy count against `Limits::max_bytes`, the same limit that bounds the input size: per document for `parse` and `Document::value`, across the stream for `parse_all` and the typed stream readers. Exceeding it is `Limit(ScalarBytes)`, not `Limit(Bytes)`; raising `max_scalar_bytes` does not change this budget. Tests: `copied_scalar_bytes_are_limited` in `tests/yaml_compose.rs`, `tag_bytes_count_against_the_copy_budget` in `tests/yaml_budgets.rs`.
- Stream-wide node budget (R203): `parse_all`, `from_str_all` and the deserializers of one `DocumentDeserializers` count `max_nodes` across every document, so a stream whose documents each fit can still be `Limit(Nodes)`. Test: `the_node_budget_spans_the_documents_of_a_stream` in `tests/yaml_budgets.rs`.
- Composition depth cap (R205, R213): composing rejects nesting beyond 256 levels (`Limits::MAX_COMPOSE_DEPTH`) with `Limit(Depth)` even when `max_depth` is raised, so dropping, cloning and comparing a composed `Value` stay within a small stack; `Stream::parse` accepts deeper text. Test: `depth_over_the_cap_is_rejected_whatever_max_depth_says` in `tests/yaml_budgets.rs`.
- Unknown tags (R196, `spec-compose.md`): a scalar under a tag that is neither `!` nor one of the core tags is kept as `Value::Tagged` around a string, whatever its style or text; there is no implicit typing, so `!x 3`, `!x true` and `!x null` hold the strings `3`, `true` and `null`. The items of a tagged collection are typed as usual. For this reason the tagged enum form of the typed layer reads from text only the payloads a string or a collection can express; unit variants, and bool, number, unit or `Option` payloads that would be a scalar (unless the `Option` accepts a string), use the other enum forms; an `Option` of a collection is never none in the tagged form (R313, `spec-serde.md`). Test: `a_scalar_under_an_unknown_tag_is_a_string` in `tests/yaml_api.rs`.
- Empty root (R224, `spec-document.md`): `Document::root` is `None` for a document with no content and no properties (`---` alone); `Document::value` of that document is `Value::Null`. An empty node with a property (`--- &a`) is a root. The lookups are the exception: for the empty path, `Document::get` of `---` is its empty node and `Document::span_of` that node's zero-width span (R225, R226). Tests: `root_directives_and_value` and `the_empty_path_of_a_document_without_a_root_is_its_empty_node` in `tests/yaml_api.rs`.
- Event projection (R223, `spec-document.md`): `Stream::events` projects the whole stream before it returns the iterator, so its cost does not depend on how much of the iterator is read. A parser-built tree always projects; a tree of a shape the parser never builds is `Syntax(Internal)`, never a partial list. Test: `a_tree_that_does_not_project_is_an_internal_error` in `src/yaml/stream.rs`.
- Path keys (R225, `spec-document.md`): a `Key` segment prefers a string key of its text over a non-string scalar key written the same way (`"1"` over `1`), and a plain `<<` is never an entry while merge keys are on. Test: `a_key_segment_prefers_a_string_key_and_skips_merge_keys` in `tests/yaml_api.rs`.
- `f32` reads (R305, `spec-serde.md`): a finite value outside the `f32` range is `InvalidValue`, not an infinity.

## Tests

- Unit tests sit beside the code; integration tests are `tests/yaml_*.rs`; those named `yaml_serde_*` need `yaml-serde`.
- Test support: `tests/yaml_harness_selftest.rs` checks the vendored suite data layout, the `test.event` notation, the minimal JSON reader, the generator and the dump helper.
- Emitter (`spec-emit.md`, R361): `tests/yaml_emit.rs` compares the output byte for byte with the hand-written files in `tests/data/yaml/emit/`; `tests/yaml_emit_properties.rs` checks fixed-seed generated values (`tests/yaml/gen_value.rs`); `tests/yaml_emit_suite.rs` round-trips every valid suite case and corpus file; `tests/yaml_serde_to_string.rs` covers `to_string`.
- Conformance (`spec-conformance.md`, `spec-events.md`): the vendored yaml-test-suite runs through `tests/yaml_suite_events.rs` under a ratchet; the cases that do not yet conform are listed in `tests/data/yaml/yaml-test-suite/known-failures.txt` and nowhere else. Conformance is what that file says.
- `tests/yaml_suite_values.rs`: over every suite case, valid inputs compose to the values of `in.json`, `out.yaml` and `emit.yaml` where present, and invalid inputs are rejected; an unlisted failing case fails the test.
- `tests/yaml_malformed.rs`: the outcome and error position of every table row, generated limit and long-input cases, value-free errors and error locations inside the input.
- `tests/data/yaml/malformed/cases.tsv`: the table of malformed and boundary inputs (name, mode, outcome, position, escaped input).
- `tests/yaml_mutation.rs`: fixed-seed mutants of the configuration corpus and every prefix of one corpus file never panic; verdicts are deterministic, accepted input keeps text identity and error locations stay inside the input.
- The configuration corpus (`spec-corpus.md`): `tests/yaml_gitlab_corpus.rs` checks that every case composes to its expected values and keeps text identity.
- `tests/yaml_allocation.rs`: allocation guards (peak memory of `parse` and `Stream::parse` within fixed multiples of the input, bounded alias expansion, no allocation per trailing byte of input refused at a limit).
- README examples run as doctests; the serde examples are `rust,ignore` blocks mirrored verbatim in `tests/yaml_readme_serde.rs`, which fails when the README drifts.

## Wasm32

The module builds for `wasm32-unknown-unknown` with the same surface: it uses no `Instant`, `SystemTime`, thread or OS dependency, and limits are capped at `u32::MAX` so a 32-bit `usize` behaves like a 64-bit one.
