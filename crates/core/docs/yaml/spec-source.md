# yaml: source model, errors, limits and options

Fragment of `SPEC.md` (requirements `R1` to `R19`). Sources: `src/yaml/span.rs`, `src/yaml/error.rs`, `src/yaml/limits.rs`, `src/yaml/options.rs`; tests: `tests/yaml_source.rs`.

## Source text and positions

- **R1** Offsets are byte offsets into the original text. A `Span { start, end }` is half-open; `len` is `end - start` or 0, and `slice` returns the covered text only when the range is in bounds and on character boundaries.
- **R2** Line breaks are LF, CR and CRLF. CRLF is one break. NEL (U+0085), LS (U+2028) and PS (U+2029) are content, not breaks.
- **R3** `Position { line, column }` is 1-based. The column counts Unicode scalar values from the start of the line; a tab is one column.
- **R4** A byte order mark at the start of the text is zero-width: the offset of the mark, of a byte inside it and of the first character after it all map to column 1 of line 1. A U+FEFF anywhere else counts as one column.
- **R5** `Location { span, position }` pairs a span with the position of `span.start`.
- **R6** `LineIndex::new(text)` records line start offsets in linear time. `position(text, offset)` takes the text the index was built from and runs in O(log lines + line length). An offset past the end maps to the end of the text; an offset inside a multi-byte character maps to that character. An empty text has one empty line. `line_start(line)` returns the start of a 1-based line or `None`.

## Encodings

- **R7** Text is UTF-8. Bytes that are not UTF-8 are `EncodingKind::InvalidUtf8`; a UTF-16 or UTF-32 byte order mark is `EncodingKind::Utf16` or `EncodingKind::Utf32`. A UTF-8 byte order mark is accepted. Encoding errors have no location.

## Limits

- **R8** `Limits` holds `max_bytes`, `max_depth`, `max_nodes`, `max_scalar_bytes`, `max_documents`, `max_anchors` and `max_tag_directives`. Defaults: 8 MiB, 64, 1 000 000, 1 MiB, 10 000, 10 000, 64.
- **R9** Callers may raise or lower every limit with its `with_*` builder (`const fn`); a value above `u32::MAX` is clamped to `u32::MAX`, so a 32-bit `usize` behaves like a 64-bit one. A limit of zero rejects any input that needs the resource. Fields are read through getters.
- **R10** `Limits` is `#[non_exhaustive]`, `Copy` and has no input-derived content.

## Options

- **R11** `Options` holds `limits`, `duplicate_keys` and `merge_keys`; it is `#[non_exhaustive]` and built with `Options::new()` and the `with_limits`, `with_duplicate_keys` and `with_merge_keys` builders.
- **R12** Defaults are strict: default `Limits`, `DuplicateKeys::Error`, merge keys applied.
- **R13** `DuplicateKeys` is `#[non_exhaustive]` with `Error` (default) and `LastWins` (the first position is kept, the last value wins).

## Errors

- **R14** `YamlError` is a `#[non_exhaustive]` `thiserror` enum with four variants: `Syntax { kind, at }`, `Limit { limit, at }`, `Semantic { kind, at }` (each with a `Location`) and `Encoding { kind }`. `location()` returns the location or `None`.
- **R15** `SyntaxKind`, `LimitKind`, `SemanticKind` and `EncodingKind` are `#[non_exhaustive]`, `Copy` enums with fixed `Display` text.
- **R16** `LimitKind`: `Bytes`, `Depth`, `Nodes`, `ScalarBytes`, `Documents`, `Anchors`, `TagDirectives`, `TreeSize`. `SemanticKind`: `Unsupported`, `DuplicateKey`, `UnknownAlias`, `RecursiveAlias`, `TagMismatch`, `IntegerOutOfRange`, `BadMerge`, `ExpectedOneDocument`. `EncodingKind`: `InvalidUtf8`, `Utf16`, `Utf32`.
- **R17** `SyntaxKind` names the scanner and parser failures: `Internal`, `Unsupported`, `UnexpectedCharacter`, `UnexpectedToken`, `ControlCharacter`, `MisplacedByteOrderMark`, `ReservedIndicator`, `TabIndentation`, `BadIndentation`, `UnterminatedQuoted`, `UnterminatedFlow`, `MismatchedBracket`, `InvalidEscape`, `DocumentMarkerInScalar`, `ImplicitKeyTooLong`, `ImplicitKeyMultiline`, `MissingValue`, `TrailingContent`, `InvalidDirective`, `DuplicateDirective`, `UnsupportedVersion`, `InvalidTag`, `UndefinedTagHandle`, `InvalidAnchorName`, `PropertiesOnAlias`, `InvalidBlockScalarHeader`, `InvalidBlockScalarIndent`.
- **R18** Errors are value-free: no `Display` or `Debug` output contains input text, a key or a value. `Display` is `<category>: <fixed reason> at line L, column C` (no location part for `Encoding`). Test `errors_never_contain_input_text` checks every kind.
- **R19** An invariant violation inside the module is reported as `SyntaxKind::Internal`, never as a panic. Library code in these modules uses no `unwrap`, `expect` or indexing.
