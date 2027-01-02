# Core-schema scalar resolution (R40 to R49)

Implemented by `src/yaml/compose/resolve.rs`: pure functions over scalar text that depend on nothing else in the module. Tests: `tests/yaml_resolve.rs` with the table `tests/data/yaml/resolve/cases.tsv`.

## Types

- `Style`: `Plain`, `SingleQuoted`, `DoubleQuoted`, `Literal`, `Folded`.
- `CoreTag`: `Str`, `Int`, `Float`, `Bool`, `Null` (the `!!` tags).
- `Resolved`: `Null`, `Bool(bool)`, `Int(i64)`, `UInt(u64)`, `Float(f64)`, `Str`, `IntOverflow`. `Str` carries no text; the caller keeps the scalar text.
- `TagMismatch`: an explicit tag whose text is not of the tag's form.

## Requirements

- R40. `resolve_plain(text)` types an untagged plain scalar in this order: null, bool, int, float, string.
- R41. Null is `~`, `null`, `Null`, `NULL` or the empty text.
- R42. Bool is `true|True|TRUE` or `false|False|FALSE`. `yes`, `no`, `on`, `off`, `y`, `n` are strings.
- R43. Int is `[-+]?[0-9]+`, `0o[0-7]+` or `0x[0-9a-fA-F]+`. There is no `0b`, no `_` separator, no sign on `0o` and `0x`, and a leading zero does not select octal (`010` is ten, `0777` is 777).
- R44. An int is `Int` when it fits `i64`, `UInt` when it is above `i64::MAX` and fits `u64`, and `IntOverflow` otherwise (above `u64::MAX` or below `i64::MIN`). It is never a float and never a string.
- R45. Float is `[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?`, `[-+]?` followed by `.inf`, `.Inf` or `.INF` for the infinities (`-` gives negative infinity), and `.nan`, `.NaN`, `.NAN` (no sign). A decimal literal beyond the `f64` range is the infinity of its sign, and one below the smallest subnormal is zero. `-0.0` keeps its sign; `-0` is the integer 0.
- R46. Everything else is a string, including near misses: `0b1`, `1_000`, `0x`, `0o`, `+`, `-`, `.`, `1.2.3`, `1e`, `.e3`, `inf`, `nan`, `-.nan`, `0X1F`, `-0x1F` and text with leading or trailing whitespace.
- R47. `resolve(text, style)` types only plain scalars; single-quoted, double-quoted, literal and folded scalars are strings.
- R48. `coerce(tag, text, style)` applies an explicit core tag whatever the style (`!!int "12"` is 12). `!!str` accepts any text. `!!null`, `!!bool` and `!!int` accept exactly the forms of R41, R42 and R43; `!!float` accepts the forms of R45 and also decimal integer text (`!!float 1` is 1.0), but not `0x` or `0o` text. A text of another form is `TagMismatch`. An out-of-range integer under `!!int` is `Ok(IntOverflow)`.
- R49. The functions never panic, never index and never allocate; text is matched as a whole, so no trimming happens here.

Mapping `IntOverflow` and `TagMismatch` to `Semantic(IntegerOutOfRange)` and `Semantic(TagMismatch)`, and tags other than the five above (kept as tagged values), belong to the composer.

## Table format

`cases.tsv` has four tab-separated columns: tag (`-` or `str|int|float|bool|null`), style (`plain|single|double|literal|folded`), input (escapes `\\`, `\t`, `\n`, `\r`) and expectation (`null`, `bool:true`, `bool:false`, `int:N`, `uint:N`, `float:X` with `inf`, `-inf`, `nan` or `-0`, `str`, `overflow`, `mismatch`). Lines starting with `#` are comments.
