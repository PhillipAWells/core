# yaml: maintenance rules

Contract: `SPEC.md`, an index of the `spec-*.md` files beside it; change a fragment with the code it describes. Requirement ids are stable.

- `src/yaml/scanner/`, `parser/`, `cst/`: tokens, structure, lossless tree. `compose/`, `value/`: composition and the value model. `emit/`: emitter. `serde/`: typed layer (`yaml-serde`). `stream.rs`: `Stream`, `Document`, views, `parse`.
- Tests: `tests/yaml_*.rs`, helpers in `tests/yaml/`, data in `tests/data/yaml/`. They are not in the published crate.

## Rules

- All modules are private; `src/yaml/mod.rs` exports each public item once. A new public item also gets a requirement and an entry in `tests/yaml_api.rs`.
- Errors and `Debug` never contain a key, a value or an input byte. `DeError` implements `Display`, `Debug` and `Error` by hand so that it never prints the path. Tests that must see content use `tests/yaml/dump.rs`.
- Use checked arithmetic on offsets; limits are capped at `u32::MAX`.
- Parsing, composing and the emitter's walk stay iterative. Keep composing capped at `Limits::MAX_COMPOSE_DEPTH`, because dropping and comparing a `Value` recurse; do not give `Value` a `Drop` impl.
- In the typed layer every recursive route charges the depth or wrapper budget: derive child serializers and deserializers from their parent, never build them anew.
- Change merge and duplicate-key rules in `merge::resolve` (`compose/merge.rs`). `Document::span_of` states merge precedence again, so a precedence change touches both.
- Inside `src/yaml/serde/`, write the external crate as `::serde::`. Every `de::Error` method stays overridden.
- The `$pawells-yaml::tagged` marker is part of the format that other serde formats see: do not rename it.
- Cost tests count operations through `#[cfg(test)]` counters, never time.
- Goldens in `tests/data/yaml/emit/` are written by hand from `spec-emit.md`; never regenerate them from emitter output.

## Gotchas

- `yaml_compose`, `yaml_merge`, `yaml_cst`, `yaml_resolve` and `yaml_suite_events` compile library modules by `#[path]` inside a module named `yaml`, so those modules and their unit tests use only paths that every such test includes. `tests/yaml/` must exist for these paths to resolve on Linux.
- `yaml-serde` examples in `README.md` are `rust,ignore` blocks mirrored in `tests/yaml_readme_serde.rs`; change both.
- `tests/data/yaml/yaml-test-suite/` is byte-exact upstream data and is never executed. `known-failures.txt` must equal the failing set and only shrinks. To refresh the suite, follow R58 in `spec-conformance.md`.
