# yaml: block scalars

Fragment of `SPEC.md` (requirements `R110` to `R119`). Source: `src/yaml/scanner/block_scalar.rs`. The scanner contract these functions follow is `spec-scanner.md` (R86).

## Token

- **R110** `scan_block_scalar(text, start, hint)` is called at a `|` (literal) or `>` (folded) in block context and returns one `Literal` or `Folded` token. The token covers the header line including its line break, and the body. It ends after the line break of the last body line (or at the end of the text), so the scanner resumes at the start of a line. `hint.indent` is the indentation of the enclosing block collection (`-1` outside any); content lines are indented at least `hint.indent + 1` columns.
- **R111** The body holds, in order, every line that belongs to the scalar: content lines and blank lines, trailing blank lines included (the `+` indicator needs them). It ends at the first line that is indented less than the content indentation and is not blank, or at a line that starts with `---` or `...` at column 0 followed by a space, a tab or the end of the line (also when the content indentation is 0, as at the top level). A comment line indented less than the content ends the scalar and is left to the scanner; a line that is as indented as the content is content, whatever it starts with (`#`, `-`, `:`, `--- x`).

## Header

- **R112** The header is the indicator, then at most one chomping indicator (`-` strip, `+` keep; none is clip) and at most one indentation indicator (`1` to `9`) in either order, then optional spaces and tabs, an optional comment and the line break. A comment needs at least one space or tab before the `#`. Anything else (a second chomping or indentation indicator, `0`, text after the indicators, a `#` that touches the indicators) is `InvalidBlockScalarHeader` at the offending byte. A character in the header comment that YAML does not allow is `ControlCharacter`.

## Indentation

- **R113** With an indentation indicator `m` the content indentation is `hint.indent + m` (at the top level, where `hint.indent` is `-1`, `m - 1`). Without one it is the number of leading spaces of the first line that is not blank; that line must be indented at least `hint.indent + 1`, otherwise the body is empty and the scalar ends there. Only spaces indent; a tab at the start of a line is content (when it is at or after the content indentation) and otherwise ends the scalar.
- **R114** A blank line is a line of spaces only. A blank line indented no more than the content indentation is empty. With the indentation detected, a blank line indented more than the content indentation is a content line made of the extra spaces. With an indentation indicator the same holds from the first line on.
- **R115** Without an indentation indicator, a blank line before the first content line that has more spaces than that content line is `InvalidBlockScalarIndent`, reported at the start of the widest such line. This also covers a comment-looking first line that is indented as much as the content. A body with no content line has no indentation: all its lines are empty lines.

## Value (`decode_block_scalar`)

- **R116** `decode_block_scalar(raw, hint)` takes the token text and the same hint and returns the value. It re-reads the header and the layout, so it needs the hint the scanner used; a `raw` whose body does not span the whole text, or that is cut differently for this hint, is `Internal`. Line breaks are LF, CR or CRLF in the source and `\n` in the value. Every content line contributes its text after the content indentation, trailing spaces included.
- **R117** Literal (`|`): content lines are joined by one `\n`, and every empty line between or before content lines adds one `\n`. Folded (`>`): two adjacent content lines that both start with a non-white character are joined by one space; `k` empty lines between them (`k >= 1`) give `k` `\n` and no space; a content line that starts with a space or a tab (more indented) keeps its line breaks on both sides: the break before and after it is a `\n`, plus one `\n` per empty line in between. Empty lines before the first content line give one `\n` each in both styles.
- **R118** Chomping decides the end of the value: clip keeps one `\n` after the last content line when it has a line break, strip keeps none, keep keeps that `\n` and one `\n` per trailing empty line. A last content line without a line break at the end of the text gets none, unless it holds only spaces: the end of the text ends such a line like a break. An empty line without a line break at the end of the text counts like one with a break. A body without content line is empty for clip and strip, and one `\n` per empty line for keep.

## Limits and errors

- **R119** Every character of a content line must be printable YAML (`ControlCharacter` otherwise, at its offset); NEL, LS and PS are content. The content bytes may not exceed `hint.max_scalar_bytes` (`Limit(ScalarBytes)` at the indicator when scanning); the decoded value may not exceed it either (`Limit(ScalarBytes)` at offset 0 when decoding). Both functions are pure, iterative and linear in the length of the text, never index the text and never put input text in an error.
