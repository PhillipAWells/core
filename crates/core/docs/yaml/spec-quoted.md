# yaml: quoted scalars

Fragment of `SPEC.md` (requirements `R100` to `R109`). Source: `src/yaml/scanner/quoted.rs`. The dispatch contract is `spec-scanner.md` (R86).

## Scanning

- **R100** `scan_single_quoted` and `scan_double_quoted` are called at the opening quote (`'` or `"`; any other character is `Internal`) and return one `SingleQuoted` or `DoubleQuoted` token that starts at the opening quote and ends just after the closing quote. Text after the closing quote is not read: a following `:` (also directly after the quote, as in `"a":b`) is classified by the scanner, which marks a quoted scalar as JSON-like through `Hint::json_like` for the next token.
- **R101** The token spans lines when the scalar does. A scalar that starts a simple key and spans lines is rejected by the scanner's simple-key rules (`ImplicitKeyMultiline`), not here. A missing closing quote, including a scalar that ends at the end of the text after a line break or a backslash, is `UnterminatedQuoted` at the offset of the opening quote.
- **R102** Inside the scalar every character must be printable (`ControlCharacter` otherwise; tab is allowed). The characters NEL, LS, PS and a byte order mark are content. A line that starts at column 0 with `---` or `...` followed by a space, a tab, a line break or the end of the text is `DocumentMarkerInScalar` at that line, blank lines and the line after an escaped break included.
- **R103** A continuation line (the first non-blank line after a line break) needs at least `Hint::indent + 1` leading spaces, otherwise `BadIndentation` at its first content character; with `indent` of `-1` any indentation is accepted. A tab does not count as indentation; spaces and tabs after the indentation are separation and are dropped. Blank lines (only spaces and tabs) need no indentation. The closing quote is content of its line.

## Decoding

- **R104** `decode_single_quoted(raw, hint)` and `decode_double_quoted(raw, hint)` take the token text, quotes included, and return the value. They run the same walker as the scan, so a token that scans decodes without a new error kind. Error offsets are relative to the start of `raw`. Text after the closing quote of `raw` is `TrailingContent`.
- **R105** Single-quoted: `''` is one `'`; a backslash is a literal character; every other character stands for itself.
- **R106** Double-quoted escapes: `\0` U+0000, `\a` U+0007, `\b` U+0008, `\t` or `\` followed by a tab U+0009, `\n` U+000A, `\v` U+000B, `\f` U+000C, `\r` U+000D, `\e` U+001B, `\ ` U+0020, `\"`, `\/`, `\\`, `\N` U+0085, `\_` U+00A0, `\L` U+2028, `\P` U+2029, `\xNN`, `\uNNNN` and `\UNNNNNNNN` (exactly that many hexadecimal digits, either case). Any other escape (including `\'`), a short or non-hexadecimal digit run, a surrogate code point (`\uD800` to `\uDFFF`, also as a pair: pairs are not combined) and a value above U+10FFFF are `InvalidEscape` at the backslash. A backslash at the end of the text is `UnterminatedQuoted`.
- **R107** Line folding (both styles): white space before a line break is dropped (an escaped space or tab, `\ ` or `\t`, is kept); the break and the leading white space of the next line are dropped; a single break becomes one space, and a break followed by `k` blank lines becomes `k` line feeds. CR and CRLF fold like LF. An escaped line break (a backslash directly before the break, double-quoted only) contributes no space: only the `k` line feeds of the blank lines that follow, and the white space before the backslash stays.
- **R108** The decoded size is checked while decoding, in the scan as well as in the decode: a value that grows past `Hint::max_scalar_bytes` is `Limit(ScalarBytes)` at the offset of the character that crossed it. White space waiting to be trimmed at a line end counts until the trim.
- **R109** The walker is iterative, reads each byte a constant number of times (linear in the token), never indexes the text and returns only fixed reasons and offsets: no error carries scalar text.

## Tests

`src/yaml/scanner/quoted.rs` holds the inline tests: every escape, folding with blank lines and CR, CRLF and LF breaks, escaped breaks, indentation at the boundary, document markers, control characters, every invalid escape class, the size limit at both sides of the boundary, scan versus decode agreement on fixed-seed fragment soup, and a value-free error check.
