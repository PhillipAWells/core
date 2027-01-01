# yaml: properties, aliases and directives

Fragment of `SPEC.md` (requirements `R120` to `R129`). Source: `src/yaml/scanner/props.rs`. The functions follow the concern contract of `spec-scanner.md` (R86): pure over `(text, start, hint)`, one non-empty token starting at `start`, ending on a character boundary, iterative, no indexing.

## Anchors and aliases

- **R120** `scan_anchor` (`&name`) and `scan_alias` (`*name`) return a token of kind `Anchor` or `Alias` that covers the indicator and the name. The name is every character up to a space, tab, line break, flow indicator (`,` `[` `]` `{` `}`) or the end of the text. `&a:`, `&a.b` and `*é` have the names `a:`, `a.b` and `é`; a `:` is part of the name, so a key written `&a : x` needs the space.
- **R121** An empty name is `Syntax(InvalidAnchorName)` at the indicator. A character outside the YAML printable set in the name is `ControlCharacter` and U+FEFF is `MisplacedByteOrderMark`, both at the character. Whether an alias refers to a defined anchor, and properties on an alias, are the parser's and composer's checks.

## Tags

- **R122** `scan_tag` returns a `Tag` token for these forms: verbatim `!<uri>` (URI characters, including `!`, `,`, `[` and `]`, and at least one), non-specific `!`, `!suffix`, secondary `!!suffix` and named `!handle!suffix` (handle: ASCII letters, digits and `-`). A suffix after `!!` or `!handle!` is not empty (`InvalidTag` at its offset). A shorthand suffix uses the tag characters: URI characters except `!` and the flow indicators.
- **R123** URI characters are ASCII letters and digits and `-#;/?:@&=+$,_.!~*'()[]`, plus `%` followed by two hex digits. A `%` without them is `InvalidTag` at the `%`. Escapes are validated, not decoded.
- **R124** A tag ends at a space, tab, line break or the end of the text, or in flow context (`Hint::in_flow`) at a flow indicator. Any other following character (a quote, `^`, a non-ASCII character, `,` in block context, an unclosed `<`) is `InvalidTag` at that character. `!reference [a, b]` and `[!reference]` scan as the tag `!reference`.

## Directives

- **R125** `scan_directive` is called at a `%` at column 0 outside flow context. The `Directive` token runs from `%` to the end of the last parameter: trailing spaces and tabs and a comment (a `#` preceded by a space or tab) are excluded and scanned by the scanner as trivia; the line break is never included. The name is the first word after `%` and is not empty (`%` followed by whitespace or the end is `InvalidDirective` at the `%`). Words are separated by spaces and tabs.
- **R126** `%YAML` takes exactly one parameter `digits.digits`; anything else is `InvalidDirective` at the offending parameter (at `%` when the parameter is missing). The scanner does not judge the version: a major version other than 1 (`UnsupportedVersion`) and a repeated `%YAML` (`DuplicateDirective`) are decided by the parser.
- **R127** `%TAG` takes exactly two parameters: a handle (`!`, `!!` or `!word!` with ASCII letters, digits and `-`) and a prefix (a local prefix `!` followed by URI characters, or a global prefix starting with a tag character; percent escapes validated). Anything else is `InvalidDirective` at the offending parameter. Any other name is a reserved directive: its parameters are not interpreted.
- **R128** The directive line holds printable characters only: `ControlCharacter` or `MisplacedByteOrderMark` at the character.

## Limits and errors

- **R129** The length of an anchor, alias or tag token, and of a directive up to its last parameter, is bounded by `Hint::max_scalar_bytes`: longer is `Limit(ScalarBytes)` at the token start; a comment is not counted. Errors carry a fixed reason and a byte offset and never the name, tag or parameter text. A `start` outside the text is `Internal`.
