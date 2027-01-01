GitLab CI corpus (contract: docs/yaml/spec-corpus.md, R60..R64).

Each case is a directory with
  in.yml         the input, LF line endings, no BOM (byte-exact; do not reformat)
  expected.json  the expected composed values: one JSON array, one element per document
                 (default options: merge keys on, duplicate keys an error)
  status         the single word `ok` followed by LF (every case of this corpus parses)

Value encoding of expected.json, mapping rules and comparison rules: see spec-corpus.md.

Cases, by construct:
  !reference as sequence item, paths of 2 and 3 elements     reference-seq-item
  !reference as mapping value                                reference-map-value
  !reference nested (chains, in flow, in rules, index path)  reference-nested
  anchors, `<<: *base`, `<<: [*a, *b]`, overrides, aliases   anchors-merge
  `script: |` and `>-` blocks with `#`, `:`, `$VAR`          script-blocks
  `- >` in lists (and `- |`, `- >-`)                         folded-in-list
  flow lists and maps                                        flow-collections
  `if: '... "dev"'`, double quotes in single quotes, `''`    rules-quotes
  Windows paths in double quotes with `\\`                   windows-paths
  `image: foo:1.2`, `echo "a: b"` (quoted), URLs,
  `key: value # comment`                                     colon-scalars
  `needs: []`, `parallel: matrix:`                           needs-parallel
  multi-line plain scalars                                   multiline-plain
  core-schema scalar typing (P1)                             scalar-types
  several documents in one file                              multi-document
  a file with comments only                                  comments-only
  an empty file                                              empty

CRLF and BOM variants are not stored. The conformance harness derives them from the LF files
at test time (every `\n` to `\r\n`; a leading U+FEFF) for anchors-merge and script-blocks,
and checks the same expected.json and identity (stream.text() == input) on each variant.
