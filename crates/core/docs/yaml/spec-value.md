# Value model (R20-R39)

Fragment of `SPEC.md`. Source: `src/yaml/value/`. Public items are exported at the module root.

## Types

- R20: `Value` is `Null`, `Bool(bool)`, `Number(Number)`, `String(String)`, `Sequence(Vec<Value>)`, `Mapping(Mapping)` or `Tagged(Box<Tagged>)`. It is a tree; aliases are expanded by the composer, never represented.
- R21: `Value` carries no spans and no source text. Spans come from document lookup by `Path`.
- R22: `Value` implements `Clone`, `PartialEq`, `Eq`, `PartialOrd`, `Ord` and `Hash`; `Number`, `Mapping`, `Tag` and `Tagged` too. `Hash` agrees with `Eq`: a float hashes its bit pattern (the equality of `total_cmp`), a `Mapping` its length and its entries in key order. Variants order as listed in R20. The lazy lookup index of a `Mapping` takes no part in `Hash`, `Eq` or `Ord`, so clippy's `mutable_key_type` on a `HashSet<Value>` is a false positive.

## Number

- R23: `Number` holds a signed integer, an unsigned integer or a float. The representation is canonical: `from_u64` stores a value that fits `i64` as signed, so `UInt` holds only values above `i64::MAX`.
- R24: constructors `from_i64`, `from_u64`, `from_f64` and `From` for those types; accessors `as_i64`, `as_u64` (any integer in range), `as_f64` (floats only, integers are not converted), `is_integer`, `is_float`.
- R25: comparison is total. Floats use `f64::total_cmp`, so `NaN` equals itself and `-0.0` is below `0.0`. An integer never equals a float (`1` differs from `1.0`). Kinds order signed, unsigned, float.

## Mapping

- R26: `Mapping` is insertion ordered. `iter`, `iter_mut` (mutable values), `keys`, `values`, `values_mut`, `into_iter` and `IntoIterator` for `&Mapping` and `&mut Mapping` yield insertion order; this order is deterministic and never depends on hashing.
- R27: keys are `Value`s and are unique under the `Value` total order; sequence keys, mapping keys and `NaN` work.
- R28: `insert` returns the previous value; an existing key keeps its position and gets the new value. `FromIterator` and `Extend` insert in order, so a repeated key keeps its first position and last value.
- R29: lookup (`get`, `get_str`, `get_mut`, `contains_key`) is linear up to 16 entries; `get_str` compares a `&str` against the keys in the `Value` order and allocates nothing. Above that a position index is built lazily on first lookup (one sort, `O(n log n)` comparisons): the entry positions in runs sorted by key, whose lengths strictly decrease, so there are at most `log2(n) + 1` runs. A lookup binary-searches each run, `O(log² n)` comparisons. An insert of a new key after the index exists appends a run of one position and merges the last two runs while the last is not shorter than the one before it, so every position is merged at most `log2(n)` times and the merges cost amortised `O(log n)` comparisons per insert; with its lookup an insert costs `O(log² n)`, and building an n-entry mapping about `5 n log2(n)` comparisons at 2^16 entries. The index is boxed, so on 64-bit targets `Mapping` and `Value` are at most 40 bytes (a compile-time assertion). A clone does not copy the index: the clone builds its own on its first lookup that needs one.
- R30: `remove(&Value)` returns the removed value and `retain(FnMut(&Value, &mut Value) -> bool)` keeps the entries it accepts; both keep the insertion order of the rest (linear cost) and drop the lookup index, which the next lookup that needs it rebuilds. `Mapping` is `Send` and `Sync`.
- R31: equality ignores order (same length, every key present with an equal value); `Ord` compares the entries sorted by key, so it agrees with equality. The key order comes from the lookup index (built by the first comparison when absent, for any size); while the index holds more than one run a comparison merges the runs into a temporary position list, and it never allocates the entries.

## Tag

- R32: `Tag` is the resolved tag text after handle expansion (`!reference` stays, `!!foo` is `tag:yaml.org,2002:foo`). `Tagged` pairs a `Tag` with a `Value`; `Value::Tagged` holds a boxed `Tagged`.

## Path

- R33: `Path` is a list of `Segment` (`Key(String)` or `Index(usize)`) from the root. `Path::root()` is empty; `key` and `index` extend by value; `segments`, `len`, `is_empty` read it.
- R34: `Path` has no `Display`. Error types expose it as structured data.

## Redacted `Debug`

- R35: `Debug` of `Value`, `Mapping`, `Number`, `Tagged`, `Tag`, `Segment` and `Path` never prints content. Forms: `Null`, `Bool(<redacted>)`, `Number(<redacted>)`, `String(<len n>)`, `Sequence(<len n>)`, `Mapping(<len n>)`, `Tagged(<redacted>)`, `Tag(<redacted>)`, `Key(<redacted>)`, `Index(<redacted>)`, `Path(<len n>)`. The alternate form `{:#?}` is the same.
- R36: tests render values through a test-only helper, never through `Debug`.

## Limits of the model

- R37: a user-built deep tree is not depth limited here; the composer enforces `Limits::max_depth`, capped at `Limits::MAX_COMPOSE_DEPTH` (256), for parsed input. Comparing, cloning, hashing and dropping a `Value` recurse once per level (a `Tagged` adds one), so a hand-built tree far deeper than the cap needs a stack to match.

Decisions on the model's size and cost (current state, owner-approved):

- The depth cap stays. `Value` gets no iterative `Drop`, `Clone`, `Ord` or `Hash` and no internal node wrapper; hand-built trees deeper than the cap are the caller's stack risk, and the `mem::forget` guards in the emitter and serde tests stay. The 256-level emitter cap (`Limits::MAX_COMPOSE_DEPTH`) is not lifted, so the 100k/50k-level stack tests are not restored.
- `Value` stays at 40 bytes (asserted in `src/yaml/value/mapping.rs`); the mapping body is not boxed to reach 32.
- `Mapping` keeps its geometric sorted runs (lookup `O(log^2 n)`); no compaction pass is added.
- Tags stay `String`; alias projection copies the tag text.
- `Stream::events` stays eager and documented as such.

## Tests

`tests/yaml_value.rs` covers canonical numbers, total order, complex and `NaN` keys, a 100 000 entry mapping, iteration determinism, tags, paths and a sentinel check that no `Debug` output contains content.
