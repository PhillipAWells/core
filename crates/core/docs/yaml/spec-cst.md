# yaml: lossless CST

Fragment of `SPEC.md` (requirements `R130` to `R149`). Sources: `src/yaml/cst/{mod,kind,builder,nav}.rs`; tests: `tests/yaml_cst.rs` and the unit tests in `src/yaml/cst/builder.rs`. The module depends on neither the scanner nor the parser; they drive the builder.

## Arena

- **R130** `Cst` owns the source text, an arena of nodes and an arena of tokens. Ids (`NodeId`, `TokenId`) are `u32`; a tree that would need more ids is `LimitKind::TreeSize`. Ids are positions: node ids follow creation (pre-)order, token ids follow document order, so a node's tokens are one contiguous id range.
- **R131** Every node has a parent (except the root), its first and last child and its next sibling; every token has a parent node and a next sibling. A child is a node or a token (`Element`). Dropping a tree never recurses.
- **R132** `Debug` of `Cst`, `NodeRef` and `TokenRef` shows counts, ids, kinds and spans only, never source text. `Debug` of `TreeBuilder` is manual and shows the byte, node, token and open-node counts and the cursor only.

## Kinds

- **R133** `NodeKind` (`#[non_exhaustive]`): `Stream`, `Document`, `Directive`, `BlockMapping`, `BlockSequence`, `FlowMapping`, `FlowSequence`, `Entry` (mapping entry), `Item` (sequence item), `Scalar(ScalarStyle)`, `Alias`, `Properties`. `is_collection` is true for the four collection kinds; `is_entry` for `Entry` and `Item`.
- **R134** `ScalarStyle`: `Plain`, `SingleQuoted`, `DoubleQuoted`, `Literal`, `Folded`.
- **R135** `TokenKind` (`#[non_exhaustive]`): trivia (`Whitespace`, `LineBreak`, `Comment`, `ByteOrderMark`; `is_trivia`), markers (`DocumentStart`, `DocumentEnd`, `Directive`), indicators (`BlockEntry`, `KeyIndicator`, `ValueIndicator`, the four flow brackets, `FlowSeparator`), properties (`Anchor`, `Alias`, `Tag`) and scalar text (`Plain`, `SingleQuoted`, `DoubleQuoted`, `BlockScalarHeader`, `BlockScalarContent`). A `LineBreak` token is exactly one LF, CR or CRLF; a `Comment` token excludes the line break.

## Invariants

- **R136** (I1) The token texts, in order, concatenate to the source text (`Cst::concat_tokens` equals `Cst::text`).
- **R137** (I2) A node's span runs from the start of its first token to the end of its last token; a node without tokens is an empty span at its position.
- **R138** (I3) Trivia is never dropped: whitespace, line breaks, comments and the byte order mark are tokens.
- **R139** `Cst::verify` checks I1 to I3, the parent and sibling links, that the children of each node tile its token and byte range, and that every node and token is reachable once. It is linear, iterative and returns `SyntaxKind::Internal` at the offending offset.

## Builder

- **R140** `TreeBuilder::new(text, &Limits)` takes the text; `start_node(kind)`, `token(kind, span)` (or `token_len(kind, len)`) and `finish_node()` build the tree in document order; `finish()` returns the `Cst`.
- **R141** The builder rejects with `SyntaxKind::Internal`: a token that does not start at the end of the previous one (gap or overlap), a span that is inverted, past the end of the text or off a character boundary, a token outside any node, a second root, `finish_node` with nothing open, and `finish` with an open node, without a root or before the tokens reach the end of the text. A zero-length token is allowed.
- **R142** Collection nodes nest at most `Limits::max_depth` levels (`LimitKind::Depth`); other nodes do not count. Errors are value-free and located at the cursor.

## Navigation

- **R143** `NodeRef` and `TokenRef` are `Copy` borrowed views. `NodeRef`: `kind`, `span`, `text`, `is_empty`, `parent`, `next_sibling`, `children`, `child_nodes`, `tokens` (direct), `first_token`, `last_token`, `descendant_tokens`, `descendants`, `descendant_nodes`, `ancestors`. `TokenRef`: `kind`, `span`, `text`, `parent`, `previous`, `next` (document order).
- **R144** All walks are iterative and use no stack and no allocation: `descendants` yields elements in document order, parents before children, through the parent and sibling links; `ancestors` follows parent links. A 100 000-deep tree walks and drops without stack growth.

## Comment attachment (P7)

- **R145** Comment attachment is a navigation rule over the token sequence, not a tree shape. A comment line is a line whose tokens are whitespace (and a leading byte order mark) and exactly one comment.
- **R146** `leading_comments` (on `NodeRef` and `TokenRef`) returns the maximal run of comment lines directly above the line the node's first token starts on, topmost first, with no blank (or whitespace-only) line between. It is empty when something other than whitespace precedes the token on its line, when the node is empty, or when the line above is not a comment line.
- **R147** `trailing_comment` returns the comment on the same line after the last token (for a node, after the last token that is not trailing whitespace or comment); a line break ends the search and a line-break token has none. A comment on the next line is not trailing.
- **R148** Comments between a key and its value follow the same rules: an own-line comment above the value is a leading comment of the value node; a comment after the `:` is the trailing comment of the `:` token. A comment at the end of the file is a trailing comment only when it shares the line.
- **R149** Both lookups cost time linear in the number of tokens they inspect.
