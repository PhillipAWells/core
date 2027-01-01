# yaml: configuration corpus

Contract of the data under `tests/data/yaml/gitlab/`. The corpus is the earlier, smaller gate of the module: it holds the YAML that real job configuration files are made of. The harness `tests/yaml_gitlab_corpus.rs` runs it; this fragment fixes the data. Requirement ids are `R60` to `R64`.

## R60 Case layout

A case is a directory `tests/data/yaml/gitlab/<name>/` with exactly three files:

- `in.yml`: the input, byte-exact, LF line endings, no byte order mark.
- `expected.json`: the expected composed values of the stream, one JSON array with one element per document, in order. A stream without documents (an empty file, a file with only comments) is `[]`.
- `status`: the word `ok` and an LF. Every case of this corpus parses; failing inputs live in `tests/data/yaml/malformed/`.

`tests/data/yaml/gitlab/README.txt` lists each construct and the case that covers it.

## R62 Cases

One case per construct the module must handle: `!reference` as sequence item, as mapping value and nested (paths of 2, 3 and 4 elements); anchors, `<<: *base` and `<<: [*a, *b]`; literal and folded block scalars with `#`, `:` and `$VAR`; flow collections; single quotes holding double quotes and `''`; double-quoted Windows paths with `\\`; scalars with colons, URLs and trailing comments; `needs: []` and `parallel: matrix:`; multi-line plain scalars; core-schema scalar typing; several documents in one file; a comment-only file; an empty file.

## R63 Expected-value encoding

`expected.json` is the composed `Value` of each document (default options: merge keys on, duplicate keys an error, anchors and aliases expanded, merge keys applied):

| Value | JSON |
| --- | --- |
| `Null`, `Bool`, `String` | `null`, `true`/`false`, a JSON string |
| integer (`Number` `Int` or `UInt`) | a JSON number written without `.` and without exponent |
| float | a JSON number written with a `.` (`5.0`) or an exponent |
| `.inf`, `-.inf`, `.nan` | `{"$float": "inf"}`, `{"$float": "-inf"}`, `{"$float": "nan"}` |
| `Sequence` | a JSON array |
| `Mapping` | a JSON object (every key of this corpus is a string) |
| `Tagged` (`!reference`) | `{"$tag": "<tag>", "$value": <value>}` with the handle-expanded tag, `!reference` unchanged |

Reading the file is done by the small reader in `tests/yaml`; no JSON library is used. Mapping equality ignores key order (the same rule as `Mapping` equality), so the position of keys that arrive through a merge is not part of the contract. Integers above `i64::MAX` are written in full and read as `UInt`.

## R64 Identity and variants

Every case also passes the identity check: the parsed stream's `text()` equals the input bytes. CRLF and BOM variants are not stored (the committed files are LF so the corpus does not depend on `.gitattributes`): the harness derives them at test time from `anchors-merge` and `script-blocks` by replacing every LF with CRLF, and by prefixing U+FEFF. Both variants must give the same `expected.json` values (scalar text is line-break normalised, P8) and the identity check against their own bytes.
