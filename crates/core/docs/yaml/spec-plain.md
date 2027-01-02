# yaml: plain scalars

Fragment of `SPEC.md` (requirements `R90` to `R99`). Source: `src/yaml/scanner/plain.rs`. The scanner dispatches to `scan_plain` for every token that is not an indicator, a quoted or block scalar or a property (`spec-scanner.md`, R86). Typing of the decoded text (null, bool, int, float) is the resolver's job (`spec-resolve.md`).

## Scanning

- **R90** `scan_plain(text, start, hint)` is called at the first character of a plain scalar and returns one `Plain` token that starts at `start`, is not empty and ends on a character boundary. The token covers the source text: continuation lines and the breaks and indentation between them are inside it; trailing whitespace, trailing breaks and a trailing comment are not.
- **R91** First character (`ns-plain-first`): `@` and the backtick are `ReservedIndicator`. The indicators `, [ ] { } # & * ! | > ' " %` and any space, tab or line break cannot start a plain scalar (`UnexpectedCharacter`). `-`, `?` and `:` start one only when the next character is a non-blank character that is not a flow indicator in flow context; so `-foo`, `?foo`, `:foo` and `-1` are scalars and `- a`, `-` and `-,` in flow are errors. The scanner reaches `scan_plain` for these three characters only when they are not indicators.
- **R92** Inside a line the scalar ends before: a line break; the end of the text; `#` that follows a space or a tab (a comment; `a#b` is one scalar); `:` followed by a space, a tab, a line break or the end of the text, and in flow context also `:` followed by a flow indicator (`a:b`, `a::b` and `http://x` are single scalars); in flow context a flow indicator (`, [ ] { }`). In block context the flow indicators are ordinary characters.
- **R93** Continuation: after a line break the scalar continues on the next line that has content, passing empty lines (lines of spaces and tabs only). The continuation line must start with more spaces than `hint.indent` (the indentation of the enclosing block collection, `-1` at the document root), counted before any tab. A tab after those spaces is separation whitespace; a tab where the spaces fall short is not accepted as indentation (the scalar ends). The same rule applies in flow context.
- **R94** The scalar ends at a break when the continuation line is not indented enough, is `---` or `...` at column 0 followed by a space, a tab, a line break or the end, starts with a comment (`#`), or starts with a character that ends a scalar by R92 (`: `, in flow a flow indicator). A line may start with any other character, including `-`, `?`, `[`, `'` and `---x`; for example `a` then `- b` at an indentation deeper than the parent is the single scalar `a - b`.
- **R95** A character that is not printable (`ControlCharacter`) or a byte order mark (`MisplacedByteOrderMark`) inside the scalar is an error at that character. Characters after the end of the scalar (after a comment, after `: `) are not examined. NEL, LS and PS are content.
- **R96** Tabs: a tab is allowed inside a line and as separation, never counted as indentation (P9). Trailing spaces and tabs are not part of the token.

## Decoding

- **R97** `decode_plain(raw, hint)` takes the token text. The first line is kept as written (trailing whitespace dropped). Every further line loses its leading and trailing whitespace. A single line break between two content lines becomes one space; a break followed by `n - 1` empty lines becomes `n - 1` line feeds. CR, LF and CRLF each count as one break. Inner whitespace of a line is kept.

## Limits

- **R98** The decoded size, counted in bytes, is checked against `hint.max_scalar_bytes` while scanning (the scanner computes the folded size without building the value) and again in `decode_plain`; exceeding it is `Limit(ScalarBytes)` located at the scalar start (scan) or offset 0 of the raw text (decode). Source indentation and trailing whitespace do not count.
- **R99** Both functions are pure, iterative and never index the text. The work is linear in the text read: a scan reads each line once, and the blank lines read after a scalar that does not continue are read again by the scanner as trivia (at most twice in total). Errors carry a reason and an offset only, never input text.

## Tests

`src/yaml/scanner/plain.rs` holds table-driven unit tests: single-line block and flow rows (token text and decoded value), folding rows, rows where the scalar ends, document markers, multibyte starts, first-character and content errors, size limits, linear-time inputs, a fixed-seed fuzz loop and value-free errors.
