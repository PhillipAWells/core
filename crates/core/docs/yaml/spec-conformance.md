# yaml: conformance data and test support

Fragment of `SPEC.md` (requirements `R50` to `R59`). Data: `tests/data/yaml/yaml-test-suite/`; support code: `tests/yaml/`; self-test: `tests/yaml_harness_selftest.rs`.

## R50 Vendored suite

`tests/data/yaml/yaml-test-suite/` holds the data of one release tag of the yaml-test-suite, byte-exact, with its MIT license text in `LICENSE`. `README.txt` there records the tag, the commit sha, the case count, the download date and the commands used. Only the case directories are vendored; the tag's `name/` and `tags/` directories (symbolic links into the cases) are not, because links do not survive a Windows checkout and hold no data. No script is kept in the repository and nothing from the downloaded data is executed.

## R51 Case layout

A directory holding `in.yaml` is a case with id `ID`; a directory without one holds numbered subdirectories, each a case with id `ID/NN`. Files: `===` (title), `in.yaml`, `test.event` (expected events), optional `in.json` (expected values, concatenated, one per document), `out.yaml`, `emit.yaml`, `lex.token` and `error` (marker: the input is invalid; `test.event` then holds the events up to the failure). Relative paths stay under 150 characters.

## R52 Byte exactness

`tests/data/yaml/.gitattributes` is `* -text`. The inputs contain tabs, trailing spaces and missing final newlines (the suite writes CR and the byte order mark as visible symbols, so no CR byte occurs in this tag), so no line-ending or content filter may touch them.
## R53 Known failures

`known-failures.txt` lists the cases the conformance harness does not pass: one line per case, `id<TAB>reason<TAB>follow-up`; blank lines and `#` lines are skipped. The file equals the failing set of the conformance harness (`tests/yaml_suite_events.rs`, `spec-events.md` R185 to R189): a listed case that passes fails the harness, so does a failing case that is not listed, and the list only shrinks. The file is the only statement of what does not conform; no document copies its contents or counts. It is regenerated from the output of the ignored test `known_failures_table` (R189), by one writer at a time.

## R54 Event notation

`tests/yaml/events.rs` parses and renders the `test.event` notation: `+STR`, `-STR`, `+DOC [---]`, `-DOC [...]`, `+MAP [{}] [&anchor] [<tag>]`, `-MAP`, `+SEQ [[]] [&anchor] [<tag>]`, `-SEQ`, `=ALI *name`, `=VAL [&anchor] [<tag>] <style><text>` with style `:` `'` `"` `|` `>` and text escapes `\\`, `\n`, `\r`, `\t`, `\b`. Rendering a parsed `test.event` gives the file back exactly (tested for every vendored file).

## R55 JSON reader

`tests/yaml/json_min.rs` reads a stream of concatenated JSON values (`parse_all`). Numbers keep their source text; objects keep entry order and duplicates; string escapes including surrogate pairs are decoded; nesting is capped at 256. It is a reader for `in.json` only and uses no JSON library.

## R56 Generator

`tests/yaml/splitmix.rs` is the SplitMix64 generator (`Rng::new(seed)`, `next_u64`, `below`, `chance`); every property test uses fixed seeds.

## R57 Dump

`tests/yaml/dump.rs` has `dump(&Value) -> String`, a deterministic, iterative, JSON-like rendering that shows scalar content. `Value`'s `Debug` is redacted, so tests print failures through `dump` or report the case id only. `dump` is test-only: it is not part of the public API and must not be used where a secret could be printed. Integers print plainly, finite floats carry a `.` or exponent, `.inf`, `-.inf` and `.nan` are `{"$float": "inf"}`, `{"$float": "-inf"}`, `{"$float": "nan"}`, a tagged value is `{"$tag": "<tag>", "$value": <value>}`, and mapping keys are dumped values in mapping order.

## R58 Refresh

To move to a newer tag: clone the new `data-YYYY-MM-DD` tag with `core.autocrlf=false` and `core.symlinks=false` into a new empty directory, replace the case directories, update `README.txt` and the expected count in `tests/yaml_harness_selftest.rs`, and regenerate `known-failures.txt` from the ignored test `known_failures_table` (R53); a case the new tag adds or changes may enter the list, a case that now passes must leave it.

## R59 Self-test

`tests/yaml_harness_selftest.rs` checks: the recorded case count and license; every case has `===`, `in.yaml` and `test.event`; line endings were not converted; path length; the event round trip over every `test.event`; every `in.json` parses; `known-failures.txt` is well formed with unique, known ids; unit cases for the event notation, the JSON reader, the generator and `dump`.
