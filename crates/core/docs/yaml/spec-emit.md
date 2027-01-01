# yaml: emitter

Fragment of `SPEC.md` (requirements `R340` to `R379`; the ids R362 to R379 are not assigned). Sources: `src/yaml/emit/{mod,error,options,scalar,block,tag,writer}.rs`; `to_string` is in `src/yaml/serde/to_string.rs`, behind the feature `yaml-serde`. Tests: unit tests in `src/yaml/emit/`, `tests/yaml_emit.rs`, `tests/yaml_emit_properties.rs`, `tests/yaml_emit_suite.rs`, `tests/yaml_serde_to_string.rs`, `tests/yaml_api.rs`, with the value generator `tests/yaml/gen_value.rs`, and stored vectors in `tests/data/yaml/emit/`.

The emitter writes a `Value` as new YAML text. It does not edit a `Stream`: comments, styles, anchors and layout of a source text are not part of a `Value` (R21).

Terms used below:

- **Collection:** a sequence or a mapping. A `Tagged` value is not a collection of its own; it is the node it wraps, with a tag.
- **Inline node:** a scalar written on one line, or an empty collection (`[]`, `{}`), each with its tag when it has one.
- **Column:** counted from 0, in characters.
- **Escape-required character:** U+0000 to U+001F (tab, LF and CR included), U+007F to U+009F (NEL, U+0085, included), U+2028, U+2029, U+FEFF, U+FFFE and U+FFFF. Every other `char` is written as itself. This set is wider than the set the scanner rejects: the scanner reads tab, NEL, LS, PS and U+FEFF as content in places.

## Surface

- **R340** Surface. `emit`, `emit_all`, `EmitOptions` and `EmitError` exist without a feature; `to_string` and `to_string_with` exist only with feature `yaml-serde`. Each has exactly one path, at the module root (R220). The module `src/yaml/emit/` is private; nothing is re-exported from another crate or aliased. The emitter adds no dependency.
- **R341** Signatures.

  ```text
  pub fn emit(value: &Value, options: &EmitOptions) -> Result<String, EmitError>
  pub fn emit_all(values: &[Value], options: &EmitOptions) -> Result<String, EmitError>
  ```

  `EmitOptions` is `#[non_exhaustive]` and implements `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq` and `Default` (equal to `new`).

  | Builder | Getter | Default | Meaning |
  | --- | --- | --- | --- |
  | `with_indent(usize)` | `indent() -> usize` | 2 | columns of one nesting step (R345); the builder clamps to `2..=8` |
  | `with_block_scalars(bool)` | `block_scalars() -> bool` | `true` | whether literal block scalars may be written (R350) |
  | `with_limits(Limits)` | `limits() -> &Limits` | `Limits::new()` | budgets (R355) |

  `EmitOptions::new()` gives the defaults. The constructor, builders and getters are `#[must_use]`; the constructor and builders are `const fn`. There is no option for flow style, line width, the final line break, the line-break style or YAML 1.1 quoting.

## Laws and domain

- **R342** Round-trip law. For every value `v` and options `o`, when `emit(&v, &o)` returns `Ok(text)`, then `parse(&text, &Options::new().with_limits(*o.limits()))` returns `Ok(v)`. When `emit_all(&vs, &o)` returns `Ok(text)`, `parse_all` of `text` under the same options returns `vs`. Both hold with merge keys on and off and under both `DuplicateKeys` policies. Equality is `Value` equality (R25, R31), subject to the one normalisation of R343. The composer keeps mapping order (R209), so emitting the parsed result with the same options returns the same bytes.
- **R343** Domain. A value is in the domain when it meets every row below as "in". A value outside the domain is an `EmitError`; the emitter never drops, replaces or retypes anything to make a value fit.

  | Part of a value | In the domain | Outside |
  | --- | --- | --- |
  | null, bool, integer, float, string | every value, at any position, as a key too | none |
  | sequence, mapping | every one, empty and complex keys included | a mapping with two keys that become equal under the normalisation below |
  | tagged node: tag | a writable tag (R353) | every other tag |
  | tagged node: inner value | string, sequence, mapping | null, bool, number, another tagged node |
  | size and depth | within the limits (R355) | beyond a limit |

  **The only normalisation:** every `NaN` is written `.nan` and reads back as the `NaN` the resolver produces (`f64::NAN`, R45). `Number` compares floats with `total_cmp` (R25), so a `NaN` with other bits (a negative one, or one with a payload) does not compare equal to the value read back. For R342, `v` therefore means `v` with every `NaN` replaced by `f64::NAN`.

  **Key collision:** a `Mapping` can hold two keys that differ only in `NaN` bits, directly or at any depth inside complex keys. Both would be written as the same key, and the text would not compose under `DuplicateKeys::Error` and would lose an entry under `LastWins`. Such a mapping is `EmitError::DuplicateKey`. A single non-canonical `NaN` key is in the domain.

  The raw keys cannot show a collision: `Value` order and equality, which `Mapping` uses to keep keys unique, compare floats with `total_cmp` (R25, R27), so keys that differ only in `NaN` bits are unequal. The check therefore compares normalised copies:

  1. **When.** After the last entry of a mapping has been written, and only if some key of that mapping holds, at any depth, a `NaN` whose `to_bits()` differs from that of `f64::NAN`. Without one, every normalised key equals its raw key, so no collision is possible. A mapping with fewer than two entries cannot collide and is not checked. At this point every key has passed the depth limit, and every mapping inside a key has already passed this check.
  2. **Normalised copy.** For each key, in iteration order, build a copy in which every float that is `NaN` is `Number::from_f64(f64::NAN)`, at every position inside the key (items, mapping keys, mapping values, tagged inner values). A sequence keeps its order, a tagged node keeps its tag, and a mapping is rebuilt by inserting its normalised entries into a new `Mapping`. By step 1 no inner insert replaces an entry. A plain `clone` of the key is not enough: it keeps the `NaN` bits.
  3. **Comparison.** Insert each copy, with `Value::Null` as its value, into a temporary `Mapping`. The first `insert` that returns `Some` is `EmitError::DuplicateKey`. The equality is the one the composer applies to the keys it reads back (R207): mapping keys compare without regard to order.

  **Cost, accepted.** Each check copies every key of its mapping, so a node inside the keys of several checked mappings is copied once for each, at most `max_depth` times. Measured with a release build on Windows x86_64 (best of three), for 63 two-entry mappings, each the key of the next, around a sequence that holds one non-canonical `NaN` (64 levels): under the default limits, whose 8 MiB of output allow 64 000 items at that column, `emit` takes 141 ms against 15 ms with a canonical `NaN`, which needs no check; with seven strings of 1 MiB in that sequence, 175 ms against 16 ms; with `max_bytes` raised and 999 000 items (about the default `max_nodes`), 2.26 s against 0.24 s. The factor is about 9, the time stays within these figures only for this key shape (a chain of two-entry mappings, each the key of the next) under the default limits, and `parse` and `parse_all` produce no non-canonical `NaN`, so the repeated copying is kept.

  A value returned by `parse` or `parse_all` is not always in the domain: under a `%TAG` directive with a global prefix, a percent escape in the suffix can decode to a character that no form of R353 can write (for example a space), which is `UnsupportedTag`. It can also exceed a limit when written: the output can be longer than the source, because aliases are expanded and text is quoted, escaped and re-indented.

- **R344** Determinism. `emit` and `emit_all` are pure: equal input and options give the same bytes on every platform. Mapping entries are written in `Mapping::iter` order (R26). Line breaks are LF only; no CR is ever written. The output of `emit`, and of `emit_all` for a non-empty list, ends with LF. No line ends with a space or a tab. No byte order mark and no comment is written. `emit_all` of an empty list is the empty string.

## Layout

- **R345** Layout. Collections with at least one entry or item are written in block style; flow style is used only for the empty collections, written `[]` and `{}`. Null is written `null`; booleans `true` and `false`. `indent` below is `EmitOptions::indent()`.

  - **Root.** A root collection starts at column 0. A root inline node is one line at column 0. A root literal block (R350) has its header at column 0 and its content at column `indent`.
  - **Sequence at column `s`.** Each item is a line that starts at column `s` with `-`, one space, then the item's node.
  - **Mapping at column `m`.** Each entry starts at column `m`, as an implicit entry `key:` or an explicit entry (R352).
  - **After `key:`** (implicit entry, mapping at column `m`):

    | Value | Written |
    | --- | --- |
    | inline node | `key: node` |
    | literal block | `key: ` then the header on the same line; content at column `m + indent` |
    | non-empty collection | `key:` ends the line; the collection starts on the next line at column `m + indent` |
    | tagged non-empty collection | `key: !tag` ends the line; the collection starts on the next line at column `m + indent` |

    A sequence under a key is therefore always indented under its key; the indentless form (R170) is never written.
  - **After `- `, `? ` or `: `** (indicator at column `c`; `: ` here is the value indicator of an explicit entry):

    | Node | Written |
    | --- | --- |
    | inline node | on the indicator's line |
    | literal block (not after `? `) | header on the indicator's line; content at column `c + indent` |
    | untagged non-empty collection | compact: its first line continues the indicator's line (`- key: v`, `- - a`, `? - a`, `: key: v`); its later entries or items start at column `c + 2` |
    | tagged non-empty collection | the tag alone follows the indicator and ends the line; the collection starts on the next line at column `c + 2` |

    The column `c + 2` does not depend on `indent`: it is the width of the indicator and its space. A tagged collection is never compact, because properties on the line of a first key belong to that key (R177).
  - **Tagged root collection.** The tag is a line of its own at column 0 and the collection starts on the next line at column 0.
  - A tag and the inline node or literal header it applies to are separated by one space (`!t x`, `!t []`, `!t |-`).

  Example with the default options:

  ```yaml
  name: demo
  ports:
    - 80
    - 443
  steps:
    - name: build
      script: |-
        echo one
        echo two
    - - 1
      - 2
  ? - complex
    - key
  : first: 1
    second: {}
  ref: !reference
    - .base
    - script
  list:
    - !set
      a: null
  ```

- **R346** Documents. `emit(v)` writes one document with no `---`, no `...` and no directive. `emit_all` writes the first document the same way; before every further document it writes the line `---`, alone, and then the document exactly as `emit` writes it. A collection therefore never starts on the marker line (R163). Within the limits, `emit_all(&[a, b])` equals `emit(a)`, then `---` and LF, then `emit(b)`. A null document is the line `null`.

## Scalars

- **R347** Plain eligibility. A string is written plain only if all of these hold; otherwise it is quoted (R349) or, where R350 applies, written as a literal block.

  1. It is not empty.
  2. `resolve_plain` of `src/yaml/compose/resolve.rs` returns `Str` for it. Null, bool, integer and float forms are therefore quoted, and so is an integer-shaped text outside `i64` and `u64` (`IntOverflow`). The core resolver is the single source of typing: the emitter calls it and does not copy its patterns.
  3. It is not exactly `<<` (a plain `<<` key is a merge key, R215). The rule applies at every position.
  4. It does not start or end with a space.
  5. Its first character is none of the indicators `- ? : , [ ] { } # & * ! | > ' " % @` and the backquote. The rule is stricter than the scanner (R91), which accepts `-x`, `?x` and `:x`.
  6. It does not contain `: ` (colon, space) or ` #` (space, `#`), and does not end with `:`.
  7. It contains no escape-required character (this covers line breaks and tabs).
  8. It does not start with `---` or `...`.
  9. It passes R348.

  Keys are written in block context only, so flow indicators after the first character do not require quotes.

- **R348** YAML 1.1 quoting. So that a YAML 1.1 reader does not type an emitted string differently, a string is also quoted when any of these holds:

  - it is exactly one of `y`, `Y`, `yes`, `Yes`, `YES`, `n`, `N`, `no`, `No`, `NO`, `on`, `On`, `ON`, `off`, `Off`, `OFF`;
  - it is exactly `=` (the 1.1 value type, `!!value`);
  - its first character is an ASCII digit, or its first character is `+`, `-` or `.` and its second is an ASCII digit;
  - the whole of it matches `[-+]?\.[0-9.]*([eE][-+][0-9]+)?`. This is the base 10 pattern of the 1.1 float type (`[-+]?([0-9][0-9_]*)?\.[0-9.]*([eE][-+][0-9]+)?`) without integer digits, which the previous rule does not cover: the pattern accepts a lone `.`, and also `..`, `+.`, `..1` and `.e+1`.

  Together with R347 these rules are the whole of the 1.1 quoting. It has no option. It affects only how strings are written; this module reads either form as the same string.

- **R349** Quoted style. A string that is not written plain or as a literal block is quoted on one line.

  - **Single-quoted** when the string contains no escape-required character: `'`, the text with every `'` doubled, `'`. Backslashes and double quotes are written as they are. The empty string is `''`.
  - **Double-quoted** otherwise. Each character is written by the first row that matches; hexadecimal digits are upper case and of the fixed width shown:

    | Character | Written |
    | --- | --- |
    | `\`, `"` | `\\`, `\"` |
    | U+0000, U+0007, U+0008, U+0009 | `\0`, `\a`, `\b`, `\t` |
    | U+000A, U+000B, U+000C, U+000D, U+001B | `\n`, `\v`, `\f`, `\r`, `\e` |
    | U+0085, U+2028, U+2029 | `\N`, `\L`, `\P` |
    | another escape-required character up to U+00FF | `\xHH` |
    | another escape-required character up to U+FFFF (U+FEFF, U+FFFE, U+FFFF) | `\uHHHH` |
    | anything else | itself |

    No escape-required character lies above U+FFFF, so `\U` is never written. U+00A0 is written as itself, not as `\_`.

- **R350** Literal block. A string is written as a literal block scalar when all of these hold; otherwise it is quoted (R349), which is always correct.

  1. `block_scalars` is on.
  2. It is the root, a sequence item or a mapping value (of an implicit or an explicit entry), and is not itself a key. An item or value inside a collection that is a complex key is eligible.
  3. It contains LF.
  4. It contains no escape-required character other than LF and tab (so no CR).
  5. Split at LF, no line ends with a space or a tab (this also excludes lines of only blanks).
  6. The first line that is not empty does not start with a space or a tab.
  7. It has at least one character that is not LF.

  A tagged string is eligible under the same rules. R347 and R348 do not apply to the content: a literal block is always a string (R47).

  Writing: let `k` be the number of LF at the end of the string and `body` the string without them.

  | `k` | Header |
  | --- | --- |
  | 0 | `\|-` |
  | 1 | `\|` |
  | 2 or more | `\|+` |

  The header line is followed by each line of `body` split at LF: an empty line is written empty, with no indentation; any other line is the content indentation, then the line. Each is ended by LF. For `k >= 2`, `k - 1` further empty lines follow. The content column is given by R345 and is greater than the column of the enclosing block collection (`indent` at the root, so content is indented even there; a `---` or `...` inside the string is then never at column 0). No indentation indicator is written (rule 6 keeps detection correct, R113) and folded style is never written.

- **R351** Numbers. Numbers are written plain; R347 and R348 apply to strings only.

  - **Integers** are written in decimal, with `-` for a negative one and no `+`, including unsigned values above `i64::MAX`.
  - **Finite floats** use the shortest digits that read back to the same `f64`, as produced by `format!("{x:e}")`, giving significant digits `d` and a decimal exponent `E`. A float always contains `.`, so it never reads as an integer.
    - For `-5 <= E <= 15`, positional notation with at least one digit on each side of the point: `1.0`, `100.0`, `0.00001`, `1000000000000000.0`.
    - Otherwise exponent notation: the first digit, `.`, the remaining digits or `0`, `e`, the sign of `E` (always written), `E` without padding: `1.0e+16`, `1.5e-6`, `1.7976931348623157e+308`, `5.0e-324`.
    - The sign of the number is kept: `-0.0` is written `-0.0`, positive zero `0.0`.
  - **Non-finite floats** are `.inf`, `-.inf` and `.nan` (every `NaN`, whatever its sign, R343).

- **R352** Keys. A key is written as an implicit entry when it is a scalar, tagged or not, whose one-line form (tag, separating space and scalar text, quotes and escapes included, `:` excluded) is at most 1024 characters, counted as Unicode scalar values, not bytes (the limit of R82). Every other key is written as an explicit entry: every collection key, the empty collections and tagged collections included, and every longer scalar.

  - Implicit entry: the one-line form, `:`, then the value as in the "After `key:`" table of R345.
  - Explicit entry in a mapping at column `m`: `?`, a space and the key, placed by the "After `- `, `? ` or `: `" table of R345; then, on a new line at column `m`, `:`, a space and the value, placed by the same table. A tagged non-empty collection value is therefore `: !tag` followed by the collection at column `m + 2`.

  A key is never a literal block: a string key that contains LF is double-quoted, also inside an explicit entry.

## Tags and node kinds

- **R353** Tags. `Value` holds resolved tags (R32), so the writer picks a written form that the composer resolves back to the same text (R195). The first row that matches decides. "Seven core names" are `str`, `int`, `float`, `bool`, `null`, `map` and `seq`.

  | Resolved tag | Written | Example |
  | --- | --- | --- |
  | empty, or exactly `!` | `UnsupportedTag` | |
  | starts with `!` (local) | `!`, then the rest, percent-encoded | `!reference` as `!reference`; `!a b` as `!a%20b`; `!x!y` as `!x%21y` |
  | `tag:yaml.org,2002:` followed by one of the seven core names | `UnsupportedTag` (the composer interprets it, R196) | |
  | `tag:yaml.org,2002:` followed by any other non-empty text | `!!`, then that text, percent-encoded | `tag:yaml.org,2002:binary` as `!!binary` |
  | anything else that is legal verbatim | `!<`, the tag as is, `>` | `tag:example.com,2000:a` as `!<tag:example.com,2000:a>` |
  | anything else | `UnsupportedTag` | `tag:example.com,2000:a b` |

  The text `tag:yaml.org,2002:` with nothing after it falls to the verbatim row (`!!` without a suffix is not a tag, R122).

  - **Percent-encoding** (local and `!!` rows; the composer decodes these suffixes, R195): kept as they are, the ASCII letters and digits and ``- # ; / ? : @ & = + $ _ . ~ * ' ( )``. Every other byte of the UTF-8 text is written `%HH` with upper-case digits; this includes `%`, `!`, the flow indicators `, [ ] { }`, spaces, control bytes and non-ASCII bytes.
  - **Legal verbatim** (the composer does not decode a verbatim tag): the text is not empty and consists of URI characters (R123), that is ASCII letters and digits, ``- # ; / ? : @ & = + $ , _ . ! ~ * ' ( ) [ ]``, and `%` only when two hexadecimal digits follow it.

  **Inner value.** A tagged node whose inner value is another tagged node is `NestedTag`. One whose inner value is null, a bool or a number is `TaggedScalar`: under a tag the composer keeps, a scalar is its text as a string (R196), so the type cannot be written. This includes `Tagged::new(Tag::new("!x"), Value::Null)`. A tagged string follows the ordinary string rules (R347 to R350), so `!x '5'` is quoted although an unquoted form would also read as a string. These two checks come before the tag is examined (R355).

- **R354** Never written: anchors, aliases, directives (`%YAML`, `%TAG`), named tag handles and merge keys. Equal subtrees are written in full each time. A string `<<` is quoted, so it reads back as an ordinary key with merge keys on or off.

## Budgets and errors

- **R355** Limits. A violation is `EmitError::Limit(kind)`. A value equal to a limit is accepted. Text that is returned parses and composes under the same `Limits`; for that, the depth limit is `min(max_depth, Limits::MAX_COMPOSE_DEPTH)` (256), the composer's cap (R205).

  | Limit | Counts | Kind |
  | --- | --- | --- |
  | `max_documents` | the number of documents: `values.len()` for `emit_all`, 1 for `emit`; checked before anything is written | `Documents` |
  | `max_nodes` | all documents together, as R203 counts for `parse_all`: every scalar and every collection is 1, keys included, empty collections included; a tag adds nothing and a mapping entry adds nothing | `Nodes` |
  | `max_depth`, capped at 256 | collection levels, the root collection being level 1; empty collections and collections inside keys count; a tag adds nothing | `Depth` |
  | `max_scalar_bytes` | the UTF-8 bytes of the decoded text of every scalar: a string itself, before quoting, escaping and indentation; for null, a bool or a number the written text (`null` is 4) | `ScalarBytes` |
  | `max_scalar_bytes` | the bytes of every written tag, from its first `!` to its end, after percent-encoding and with the `<` and `>` of the verbatim form: the scanner bounds the tag token (R129) | `ScalarBytes` |
  | `max_bytes` | the bytes of the whole output, all documents, indentation, separators and the final LF included | `Bytes` |

  `max_anchors` and `max_tag_directives` are not used (R354). The two tag checks are made before the tag is encoded: writability is decided and the written length counted without allocating, so a tag over the limit is never encoded. The output is checked against `max_bytes` as it grows, after each appended piece and before the next node is examined; the emitter does not build the whole output and measure it at the end. A single piece is bounded before it is built: a string by `max_scalar_bytes` before it is escaped, a tag by the same limit on its written length. `LimitKind::Bytes` displays as "text too large"; from the emitter it means the output.

  Order, so that a value with several faults gives one deterministic error: `Documents` first; then documents in order, nodes in document order (parents before children, each key before its value). For one node: (1) the node count; (2) for a tagged node, `NestedTag`, then `TaggedScalar`, then tag writability (`UnsupportedTag`), then the tag's length; (3) the depth for a collection, or the scalar length for a scalar; (4) the output size as its text is appended. `DuplicateKey` is raised when its mapping is complete (R343). The first error wins and no partial output is returned.

- **R356** Iterative. The emitter walks the value with an explicit stack and never recurses on its depth. A caller-built `Value` may be arbitrarily deep (R37): the depth check fails before the walk descends, and before that point the emitter does not clone, compare or format a subtree, because those operations of `Value` are recursive. The one exception is the key collision check of R343, which runs only on keys that have passed the depth limit: building their normalised copies (which may itself recurse or use a stack), comparing the copies through the temporary `Mapping`, and dropping them. The comparison and the drop are the recursive operations of `Value`. Their depth is that of the checked keys, so it is bounded by the depth limit of R355, at most 256 levels. The cost of the check is in R343.
- **R357** `EmitError` is a `#[non_exhaustive]` `thiserror` enum that implements `Debug`, `Clone`, `Copy`, `PartialEq` and `Eq`. It is value-free: no `Display` or `Debug` output contains a key, a value or a tag (R18). It carries no location and no path.

  | Variant | `Display` | One input that raises it (default options unless stated) |
  | --- | --- | --- |
  | `UnsupportedTag` | `unsupported tag` | a `Tagged` with tag `tag:yaml.org,2002:str` around `String("a")` |
  | `TaggedScalar` | `tagged null, bool or number` | a `Tagged` with tag `!x` around `Null` |
  | `NestedTag` | `nested tag` | a `Tagged` with tag `!a` around a `Tagged` with tag `!b` around `String("a")` |
  | `DuplicateKey` | `duplicate mapping key` | a mapping with the keys `Number::from_f64(f64::NAN)` and `Number::from_f64(-f64::NAN)` |
  | `Limit(LimitKind)` | `limit exceeded: {kind}` | `Sequence([])` with `max_depth` 0 (`Limit(Depth)`) |
  | `Internal` | `internal invariant violated` | none: no input raises it (R19) |

  The emitter code uses no `unwrap`, `expect`, `panic!`, `todo!`, `unreachable!` or unchecked indexing.

## Typed layer

- **R358** `to_string` (feature `yaml-serde`).

  ```text
  pub fn to_string<T: Serialize + ?Sized>(value: &T) -> Result<String, SerError>
  pub fn to_string_with<T: Serialize + ?Sized>(value: &T, options: &EmitOptions) -> Result<String, SerError>
  ```

  `to_string` is `to_string_with` under `EmitOptions::new()`. `to_string_with` is `to_value_with(value, options.limits())` followed by `emit` of the result under `options`; it writes one document. An error of the first step is returned unchanged. An error of the second step, its limits included, is a `SerError` of kind `SerKind::Emit(EmitError)` (`Display`: `emit failed: {error}`), and is value-free.

  The budgets of the first step (R333) apply as they are and differ from R355:

  - a tag directly inside another tag is one level of depth (capped at `min(max_depth, 256)` in both steps), although a tag adds nothing in R355 (a single tag adds no level in either step); such a value beyond the ceiling is `SerKind::Limit(Depth)` before `emit` runs;
  - more than 1024 `Some` and newtype struct wrappers on one path from the root are `SerKind::Limit(Depth)`, whatever `max_depth` is, although `emit` never sees a wrapper;
  - `to_value_with` counts three values for a tagged node around a scalar (the tag string, the inner value and the node itself) and, in general, two more than R355 counts for any tagged node, so a `max_nodes` that `emit` accepts can fail in `to_string_with` with `SerKind::Limit(Nodes)`;
  - it also checks the resolved tag text against `max_scalar_bytes`;
  - an equal map key serialized twice is `SerKind::DuplicateKey`; keys that collide only after the `NaN` normalisation pass this step and are `SerKind::Emit(EmitError::DuplicateKey)`.

- **R359** Typed law. For a type with derived `Serialize` and `Deserialize`, and `x` of that type for which `to_string(&x)` returns `Ok(text)`, `from_str::<T>(&text)` returns `x`. A value outside the emit domain is an error of `to_string`, not a loss. The documented exceptions:

  - `Some(x)` in an `Option` where `x` serializes to `Value::Null` reads back as `None`: `Some(())`, `Some` of a unit struct, `Some(Value::Null)` in an `Option<Value>`, `Some(None)` in an `Option<Option<T>>` (R312), and a newtype struct around any of these. `Some` is written transparently (R330), and the typed read takes every null as `None` (R308);
  - `NaN`: the sign and payload are not kept (R343), for `f32` and `f64`, and `NaN` is not equal to itself under `==`;
  - types whose derived form does not round-trip through `to_value` and `from_value` (R336), for example with attributes that skip a field in one direction, or untagged variants that overlap.

  Data with the reserved key `$pawells-yaml::tagged` is not one of these exceptions: `to_string` fails on it with `SerKind::ReservedKey` (R331), `#[serde(flatten)]` on a tagged node included. A flattened struct that has `Tagged` fields round-trips.

  Strings that look like other types, such as `1.10` or `true`, are quoted (R347, R348), so they read back as strings also through the buffering of untagged enums, internally tagged enums and `flatten` (R313). `Value` and `Tagged` fields round-trip within the domain.

## Platforms and tests

- **R360** wasm32. The emitter and `to_string` have the same surface and produce the same bytes on `wasm32-unknown-unknown`. They use no I/O, clock, thread or OS dependency.
- **R361** Tests. No other YAML library is used as an oracle; round trips use this module's `parse` and `parse_all`, and layout is pinned by stored text.

  - Unit tests in `src/yaml/emit/` parse written scalars, literal blocks and tags back through the public `parse`. Scalar tables cover every null, bool, integer, float and overflow form, the R348 set, `<<`, every indicator start, document markers, every escape class, `-0.0`, large and small exponents and both thresholds of R351, infinities, `NaN` and `u64::MAX`. Literal tests cover root, value and item positions, leading and interior empty lines, several final breaks, lines `---` and `...`, and every ineligible class. Tag tests cover every row of R353.
  - Writer tests: each limit at the boundary and one past it; each `EmitError` variant that an input can raise; a value 100 000 levels deep returns `Limit(Depth)` without stack growth (the test leaks it with `mem::forget`, because dropping it recurses).
  - `tests/yaml_emit.rs`: stored golden text for each layout rule; no error output contains a sentinel key, value or tag.
  - `tests/yaml_emit_properties.rs`: a fixed-seed generator of in-domain values (hostile strings, complex and long keys, tagged collections and strings, special floats) checks R342 with `block_scalars` on and off and with indent 2 and 8, determinism, and that emitting the parsed result gives the same bytes; generated out-of-domain values give the expected error; nothing panics.
  - `tests/yaml_emit_suite.rs`: for every valid vendored suite case and every corpus file, `parse_all(emit_all(values))` equals `values`, where `values` is the composed source. The sources of the cases `2JQS` and `X38W` repeat a mapping key and compose only with `DuplicateKeys::LastWins` (`DUPLICATE_KEY_CASES` in `tests/yaml_suite_values.rs`); every other source composes under `Options::new()`. The emitter runs with `EmitOptions::new()`, and also with block scalars off, with indent 8, and with both; the emitted text of every case, those two included, is read under `Options::new()`.
  - `tests/yaml_serde_to_string.rs` (`#![cfg(feature = "serde")]`): R358 and R359 with derived types, all enum representations, `Value` and `Tagged` fields, and a `String` holding `1.10` read directly, through `flatten` and through an untagged enum; `SerKind::ReservedKey` for the reserved key, flattened tagged nodes included; `SerKind::Marker` for an internally tagged newtype variant around a tagged node; `SerKind::Emit` is value-free.
  - `tests/yaml_api.rs`: every emitter item, `to_string` and `to_string_with` are imported from the module root.

## Quoting decisions

How the string in the first column is written as a mapping value with the default options. Strings are shown with Rust escapes.

| String | Written | Rule |
| --- | --- | --- |
| `""` | `''` | empty |
| `"demo"` | `demo` | plain |
| `"true"`, `"Null"`, `"~"` | `'true'`, `'Null'`, `'~'` | core typing |
| `"12"`, `"0x1F"`, `".inf"`, `"99999999999999999999"` | quoted with `'` | core typing, overflow |
| `"on"`, `"Yes"`, `"n"` | `'on'`, `'Yes'`, `'n'` | YAML 1.1 words |
| `"yEs"` | `yEs` | not in the 1.1 list |
| `"="` | `'='` | YAML 1.1 value type |
| `"=="`, `"a=b"` | `==`, `a=b` | plain |
| `"."`, `".."`, `"+."`, `"..1"`, `".e+1"` | quoted with `'` | YAML 1.1 float pattern |
| `"0777"`, `"1:30"`, `"1.2.3"`, `"2000-01-01"` | quoted with `'` | digit start |
| `"+1x"`, `".5x"` | `'+1x'`, `'.5x'` | sign or point, then digit |
| `".base"`, `"+x"`, `"~x"` | `.base`, `+x`, `~x` | plain |
| `"<<"` | `'<<'` | merge key |
| `" a"`, `"a "` | `' a'`, `'a '` | outer space |
| `"-x"`, `"- a"`, `"?x"`, `":x"`, `"#x"`, `"@x"`, `"%x"` | quoted with `'` | indicator start |
| `"'x"` | `'''x'` | indicator start, quote doubled |
| `"it's"`, `"a\\b"`, `"a[1], {b}"` | `it's`, `a\b`, `a[1], {b}` | plain |
| `"a: b"`, `"a:"`, `"a #b"` | `'a: b'`, `'a:'`, `'a #b'` | key or comment syntax |
| `"a:b"`, `"a#b"`, `"a :b"` | `a:b`, `a#b`, `a :b` | plain |
| `"...x"`, `"---"` | `'...x'`, `'---'` | document marker (`---` is also an indicator start) |
| `"a\tb"` | `"a\tb"` | escape-required, no LF |
| `"a\r\n"` | `"a\r\n"` | CR excludes a literal block |
| `"a\u{85}b"` | `"a\Nb"` | escape-required |
| `"\u{FEFF}a"` | `"\uFEFFa"` | escape-required |
| `"a\u{7F}"` | `"a\x7F"` | escape-required |
| `"a\nb"` | `\|-` block; as a key, or with `block_scalars` off, `"a\nb"` | R350 |
| `"a\nb\n"` | `\|` block | R350 |
| `"a\n\n"` | `\|+` block | R350 |
| `"a \nb"`, `" a\nb"`, `"\n"` | `"a \nb"`, `" a\nb"`, `"\n"` | not eligible for a literal block |

## Internal modules

The parts of `src/yaml/emit/` are crate-internal and have these responsibilities:

| File | Responsibility |
| --- | --- |
| `mod.rs` | `emit` and `emit_all` |
| `error.rs`, `options.rs` | `EmitError`, `EmitOptions` |
| `scalar.rs` | one-line scalar writing, the same text for a key and a value, so no position is passed: R347 to R349, R351 |
| `block.rs` | literal block eligibility, and writing at a given content indentation: R350 |
| `tag.rs` | `TagForm`: `of(&Tag)` chooses the form of R353 or fails, `written_len` counts it without allocating, `write` appends it; the writer applies the length limit between the count and the writing |
| `writer.rs` | the iterative document writer with the budgets, layout, keys and inner-value checks, and a `pub(crate)` entry that renders one node at a given indentation, for reuse by other modules of the module |

The emitter uses `resolve_plain` and the core tag prefix of `src/yaml/compose/`, which are visible to the module; it does not duplicate them. The writer raises `NestedTag` and `TaggedScalar` without calling `TagForm::of` (R355). Rendering a non-empty collection in flow style is not part of this fragment.
