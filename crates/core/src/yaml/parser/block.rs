//! Parser: block collections.
//!
//! [`Parser::parse_block_collection`] drives block sequences and block
//! mappings from the scanner's structure tokens (`BlockSequenceStart`,
//! `BlockMappingStart`, `BlockEntry`, `ImplicitKey`, `Key`, `Value`,
//! `BlockEnd`). Nesting uses an explicit stack of frames, one per open
//! collection, so the parser's stack does not grow with the input's depth; the
//! depth limit is enforced by the scanner and by the tree builder. The contract
//! is in `docs/spec-parser-block.md`.

use super::Parser;
use super::node::Head;
use crate::yaml::cst::NodeKind;
use crate::yaml::error::{SyntaxKind, YamlError};
use crate::yaml::scanner::token::TokenKind as ScanToken;

/// The kind of an open block collection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A block sequence that the scanner opened and will close with `BlockEnd`.
    Sequence,
    /// A sequence at the indentation of its mapping key: no start and no end
    /// token; it ends at the first token that is not `-`.
    Indentless,
    /// A block mapping.
    Mapping,
}

/// What a frame does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Between entries: the next token starts an entry or ends the collection.
    Next,
    /// The key node of an explicit entry is complete: an optional `:` and the
    /// value follow.
    KeyDone,
    /// The item or entry is complete except for closing its node.
    Close,
}

/// One open block collection.
#[derive(Debug, Clone, Copy)]
struct Frame {
    kind: Kind,
    phase: Phase,
}

/// What follows the properties of a child node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Child {
    /// An alias, a scalar or an empty node: complete.
    Done,
    /// A flow collection starts at the next token.
    Flow,
    /// A block collection starts at the next token.
    Block,
    /// An indentless sequence starts at the next token (`-`).
    Indentless,
}

impl Parser<'_> {
    /// Parses the block collection that starts at the next token
    /// (`BlockSequenceStart` or `BlockMappingStart`), with its properties, if
    /// any, already in the tree, up to and including its `BlockEnd`.
    ///
    /// Sequences become `BlockSequence` nodes of `Item` nodes (the `-` and the
    /// item's node), mappings `BlockMapping` nodes of `Entry` nodes (key,
    /// `:` and value, or `?`, key, `:` and value for an explicit entry). A key
    /// or value that is absent is an empty scalar node.
    ///
    /// # Errors
    ///
    /// The errors of the tokens it consumes, `UnexpectedToken` at a token that
    /// does not belong where it stands, and `Limit(Depth)` from the tree
    /// builder.
    pub(super) fn parse_block_collection(&mut self) -> Result<(), YamlError> {
        let mut stack: Vec<Frame> = Vec::new();
        self.enter_block(&mut stack)?;
        while let Some(&Frame { kind, phase }) = stack.last() {
            match (kind, phase) {
                (_, Phase::Close) => {
                    self.close()?;
                    Self::set_phase(&mut stack, Phase::Next);
                }
                (Kind::Sequence | Kind::Indentless, Phase::Next) => {
                    self.sequence_step(&mut stack, kind)?;
                }
                (Kind::Mapping, Phase::Next) => self.mapping_step(&mut stack)?,
                (Kind::Mapping, Phase::KeyDone) => {
                    if self.peek()?.kind == ScanToken::Value {
                        self.bump()?;
                        Self::set_phase(&mut stack, Phase::Close);
                        self.descend(&mut stack, true)?;
                    } else {
                        self.empty_scalar()?;
                        Self::set_phase(&mut stack, Phase::Close);
                    }
                }
                (Kind::Sequence | Kind::Indentless, Phase::KeyDone) => return Err(self.internal()),
            }
        }
        Ok(())
    }

    /// Sets the phase of the innermost frame.
    fn set_phase(stack: &mut [Frame], phase: Phase) {
        if let Some(top) = stack.last_mut() {
            top.phase = phase;
        }
    }

    /// Handles the next token of a sequence frame: an item, the end of the
    /// sequence, or an error.
    fn sequence_step(&mut self, stack: &mut Vec<Frame>, kind: Kind) -> Result<(), YamlError> {
        let token = self.peek()?;
        match token.kind {
            ScanToken::BlockEntry => {
                self.open(NodeKind::Item)?;
                self.bump()?;
                Self::set_phase(stack, Phase::Close);
                self.descend(stack, false)
            }
            ScanToken::BlockEnd if kind == Kind::Sequence => {
                self.bump()?;
                self.close()?;
                stack.pop();
                Ok(())
            }
            // An indentless sequence has no end token of its own.
            _ if kind == Kind::Indentless => {
                self.close()?;
                stack.pop();
                Ok(())
            }
            _ => Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span)),
        }
    }

    /// Handles the next token of a mapping frame: an entry, the end of the
    /// mapping, or an error.
    fn mapping_step(&mut self, stack: &mut Vec<Frame>) -> Result<(), YamlError> {
        let token = self.peek()?;
        match token.kind {
            ScanToken::ImplicitKey => {
                self.bump()?;
                self.open(NodeKind::Entry)?;
                match self.parse_node_head()? {
                    Head::Done => {}
                    Head::FlowCollection => self.parse_flow_collection()?,
                    // The scanner never opens a block collection in a key.
                    Head::BlockCollection => {
                        let next = self.peek()?;
                        return Err(self.syntax_at(SyntaxKind::UnexpectedToken, next.span));
                    }
                }
                let value = self.peek()?;
                if value.kind != ScanToken::Value {
                    return Err(self.syntax_at(SyntaxKind::MissingValue, value.span));
                }
                self.bump()?;
                Self::set_phase(stack, Phase::Close);
                self.descend(stack, true)
            }
            ScanToken::Key => {
                self.open(NodeKind::Entry)?;
                self.bump()?;
                Self::set_phase(stack, Phase::KeyDone);
                self.descend(stack, true)
            }
            // A value with no key: the key is empty.
            ScanToken::Value => {
                self.open(NodeKind::Entry)?;
                self.empty_scalar()?;
                self.bump()?;
                Self::set_phase(stack, Phase::Close);
                self.descend(stack, true)
            }
            ScanToken::BlockEnd => {
                self.bump()?;
                self.close()?;
                stack.pop();
                Ok(())
            }
            _ => Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span)),
        }
    }

    /// Parses the node that follows an indicator (`-`, `?`, `:`). A scalar,
    /// an alias, an empty node or a flow collection is complete on return; a
    /// block collection or an indentless sequence opens a frame on `stack`.
    fn descend(&mut self, stack: &mut Vec<Frame>, indentless: bool) -> Result<(), YamlError> {
        match self.child_head(indentless)? {
            Child::Done => Ok(()),
            Child::Flow => self.parse_flow_collection(),
            Child::Block => self.enter_block(stack),
            Child::Indentless => {
                self.open(NodeKind::BlockSequence)?;
                stack.push(Frame {
                    kind: Kind::Indentless,
                    phase: Phase::Next,
                });
                Ok(())
            }
        }
    }

    /// Reads the properties of a child node and classifies the node. When
    /// `indentless` is set, a `-` after the properties starts an indentless
    /// sequence instead of an empty node.
    fn child_head(&mut self, indentless: bool) -> Result<Child, YamlError> {
        if !indentless {
            return Ok(Self::child_of(self.parse_node_head()?));
        }
        let had_properties = self.parse_properties()?;
        let token = self.peek()?;
        match token.kind {
            ScanToken::BlockEntry => Ok(Child::Indentless),
            ScanToken::Alias if had_properties => {
                Err(self.syntax_at(SyntaxKind::PropertiesOnAlias, token.span))
            }
            // The properties are in the tree; the node is parsed without them.
            _ => Ok(Self::child_of(self.parse_node_head()?)),
        }
    }

    /// Maps a node head to a child classification.
    const fn child_of(head: Head) -> Child {
        match head {
            Head::Done => Child::Done,
            Head::BlockCollection => Child::Block,
            Head::FlowCollection => Child::Flow,
        }
    }

    /// Opens the block collection that starts at the next token and pushes its
    /// frame.
    fn enter_block(&mut self, stack: &mut Vec<Frame>) -> Result<(), YamlError> {
        let token = self.peek()?;
        let (node, kind) = match token.kind {
            ScanToken::BlockSequenceStart => (NodeKind::BlockSequence, Kind::Sequence),
            ScanToken::BlockMappingStart => (NodeKind::BlockMapping, Kind::Mapping),
            _ => return Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span)),
        };
        self.open(node)?;
        self.bump()?;
        stack.push(Frame {
            kind,
            phase: Phase::Next,
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse_stream;
    use super::super::tests::{parse_err, parse_err_with, parse_ok, render, sig, syntax};
    use crate::yaml::cst::{Cst, Element, NodeKind, NodeRef, TokenKind};
    use crate::yaml::error::{LimitKind, SyntaxKind, YamlError};
    use crate::yaml::limits::Limits;

    /// A compact rendering of the collections of a tree: mappings `{k:v, ...}`
    /// (`?k:v` for an explicit entry, `?k|v` when it has no `:`), sequences
    /// `[a, b]`, empty nodes `~`, properties `(&a !t)` in front of their node.
    fn shape_node(node: NodeRef<'_>) -> String {
        match node.kind() {
            NodeKind::Scalar(_) if node.is_empty() => "~".to_owned(),
            NodeKind::Scalar(_) | NodeKind::Alias => node.text().to_owned(),
            NodeKind::Properties => {
                let words: Vec<String> = node
                    .tokens()
                    .filter(|token| !token.kind().is_trivia())
                    .map(|token| token.text().to_owned())
                    .collect();
                format!("({})", words.join(" "))
            }
            NodeKind::BlockSequence => {
                let items: Vec<String> = node.child_nodes().map(shape_node).collect();
                format!("[{}]", items.join(", "))
            }
            NodeKind::BlockMapping => {
                let entries: Vec<String> = node.child_nodes().map(shape_node).collect();
                format!("{{{}}}", entries.join(", "))
            }
            NodeKind::Item => node.child_nodes().map(shape_node).collect(),
            NodeKind::Entry => {
                let (mut explicit, mut colon) = (false, false);
                let mut parts: Vec<(bool, String)> = Vec::new();
                for child in node.children() {
                    match child {
                        Element::Token(token) => match token.kind() {
                            TokenKind::KeyIndicator => explicit = true,
                            TokenKind::ValueIndicator => colon = true,
                            _ => {}
                        },
                        Element::Node(inner) => parts.push((colon, shape_node(inner))),
                    }
                }
                let mut value = String::new();
                if !colon && explicit {
                    value = parts.pop().map(|(_, text)| text).unwrap_or_default();
                }
                let mut key = String::new();
                for (after, text) in &parts {
                    if *after {
                        value.push_str(text);
                    } else {
                        key.push_str(text);
                    }
                }
                let mark = if explicit { "?" } else { "" };
                let sep = if colon { ":" } else { "|" };
                format!("{mark}{key}{sep}{value}")
            }
            other => format!("<{other:?}>"),
        }
    }

    /// Parses `text` (checking identity) and renders its documents.
    fn shape(text: &str) -> String {
        let cst = parse_ok(text);
        let mut docs = Vec::new();
        if let Some(root) = cst.root() {
            for document in root.child_nodes() {
                let parts: Vec<String> = document
                    .child_nodes()
                    .filter(|node| node.kind() != NodeKind::Directive)
                    .map(shape_node)
                    .collect();
                docs.push(parts.concat());
            }
        }
        docs.join(" | ")
    }

    fn count(cst: &Cst, kind: NodeKind) -> usize {
        cst.root().map_or(0, |root| {
            root.descendant_nodes().filter(|n| n.kind() == kind).count()
        })
    }

    fn first_of(cst: &Cst, kind: NodeKind) -> NodeRef<'_> {
        cst.root()
            .and_then(|root| root.descendant_nodes().find(|n| n.kind() == kind))
            .expect("node of the kind")
    }

    fn doc(inner: &str) -> String {
        format!("Stream[Document[{inner}]]")
    }

    // ---- block sequences -------------------------------------------------

    #[test]
    fn simple_sequence() {
        assert_eq!(shape("- a\n- b\n- c\n"), "[a, b, c]");
        assert_eq!(
            sig("- a\n- b\n"),
            doc(
                "BlockSequence[Item[BlockEntry\"-\" Scalar(Plain)[Plain\"a\"]] \
                 Item[BlockEntry\"-\" Scalar(Plain)[Plain\"b\"]]]"
            )
        );
    }

    #[test]
    fn single_item_without_final_newline() {
        assert_eq!(shape("- a"), "[a]");
        assert_eq!(shape("-"), "[~]");
    }

    #[test]
    fn empty_items_are_empty_scalars() {
        assert_eq!(shape("-\n-\n"), "[~, ~]");
        assert_eq!(shape("- a\n-\n- b\n"), "[a, ~, b]");
        assert_eq!(shape("- \n- b\n"), "[~, b]");
        assert_eq!(shape("- a\n-\n"), "[a, ~]");
    }

    #[test]
    fn nested_sequences_on_one_line() {
        assert_eq!(shape("- - a\n"), "[[a]]");
        assert_eq!(shape("- - - a\n"), "[[[a]]]");
        assert_eq!(shape("- - a\n  - b\n- c\n"), "[[a, b], c]");
        assert_eq!(shape("- - a\n- - b\n"), "[[a], [b]]");
    }

    #[test]
    fn nested_sequences_on_later_lines() {
        assert_eq!(shape("-\n  - a\n  - b\n- c\n"), "[[a, b], c]");
        assert_eq!(shape("-\n  -\n    - a\n"), "[[[a]]]");
    }

    #[test]
    fn sequence_of_mappings() {
        assert_eq!(shape("- a: 1\n  b: 2\n- c: 3\n"), "[{a:1, b:2}, {c:3}]");
        assert_eq!(shape("-\n  a: 1\n- b: 2\n"), "[{a:1}, {b:2}]");
    }

    #[test]
    fn indented_root_sequence() {
        assert_eq!(shape("  - a\n  - b\n"), "[a, b]");
        assert_eq!(shape("\n\n   - a\n"), "[a]");
    }

    #[test]
    fn sequence_items_of_every_scalar_style() {
        assert_eq!(shape("- 'a'\n- \"b\"\n- c\n"), "['a', \"b\", c]");
        assert_eq!(shape("- |\n x\n- >\n y\n"), "[|\n x\n, >\n y\n]");
    }

    #[test]
    fn sequence_items_with_properties_and_aliases() {
        assert_eq!(shape("- &a x\n- *a\n"), "[(&a)x, *a]");
        assert_eq!(shape("- !t x\n- !!str y\n"), "[(!t)x, (!!str)y]");
        assert_eq!(shape("- &a !t x\n"), "[(&a !t)x]");
        assert_eq!(shape("- &a\n- !t\n"), "[(&a)~, (!t)~]");
    }

    #[test]
    fn multi_line_plain_item() {
        assert_eq!(shape("- a\n  b\n- c\n"), "[a\n  b, c]");
    }

    #[test]
    fn sequence_with_properties_in_front() {
        assert_eq!(shape("&s\n- a\n"), "(&s)[a]");
        assert_eq!(shape("!!seq\n- a\n- b\n"), "(!!seq)[a, b]");
        assert_eq!(shape("&s !!seq\n- a\n"), "(&s !!seq)[a]");
    }

    #[test]
    fn dedent_ends_the_inner_sequence() {
        assert_eq!(shape("- - - a\n    - b\n  - c\n- d\n"), "[[[a, b], c], d]");
    }

    // ---- block mappings --------------------------------------------------

    #[test]
    fn simple_mapping() {
        assert_eq!(shape("a: 1\nb: 2\nc: 3\n"), "{a:1, b:2, c:3}");
        assert_eq!(
            sig("a: b\n"),
            doc(
                "BlockMapping[Entry[Scalar(Plain)[Plain\"a\"] ValueIndicator\":\" \
                 Scalar(Plain)[Plain\"b\"]]]"
            )
        );
    }

    #[test]
    fn single_entry_without_final_newline() {
        assert_eq!(shape("a: b"), "{a:b}");
        assert_eq!(shape("a:"), "{a:~}");
    }

    #[test]
    fn empty_values() {
        assert_eq!(shape("a:\nb:\n"), "{a:~, b:~}");
        assert_eq!(shape("a:\nb: 1\nc:\n"), "{a:~, b:1, c:~}");
        assert_eq!(shape("a: \nb: \n"), "{a:~, b:~}");
    }

    #[test]
    fn value_on_the_next_line() {
        assert_eq!(shape("a:\n  b\nc: d\n"), "{a:b, c:d}");
        assert_eq!(shape("a:\n  'q'\n"), "{a:'q'}");
    }

    #[test]
    fn nested_mappings() {
        assert_eq!(shape("a:\n  b: 1\n  c: 2\nd: 3\n"), "{a:{b:1, c:2}, d:3}");
        assert_eq!(shape("a:\n  b:\n    c: 1\n"), "{a:{b:{c:1}}}");
        assert_eq!(
            shape("a:\n  b:\n    c: 1\n  d: 2\ne: 3\n"),
            "{a:{b:{c:1}, d:2}, e:3}"
        );
    }

    #[test]
    fn quoted_keys() {
        assert_eq!(shape("'a': 1\n\"b\": 2\n"), "{'a':1, \"b\":2}");
        assert_eq!(shape("\"a b\": c\n"), "{\"a b\":c}");
    }

    #[test]
    fn keys_with_properties() {
        assert_eq!(shape("&x a: b\n"), "{(&x)a:b}");
        assert_eq!(shape("!t a: b\n"), "{(!t)a:b}");
        assert_eq!(shape("&x !t a: b\n"), "{(&x !t)a:b}");
        assert_eq!(shape("&x : b\n"), "{(&x)~:b}");
    }

    #[test]
    fn values_with_properties() {
        assert_eq!(shape("a: &x b\n"), "{a:(&x)b}");
        assert_eq!(shape("a: !!str b\n"), "{a:(!!str)b}");
        assert_eq!(shape("a: &x\n"), "{a:(&x)~}");
        assert_eq!(shape("a: !!null\nb: 1\n"), "{a:(!!null)~, b:1}");
    }

    #[test]
    fn alias_keys_and_values() {
        assert_eq!(shape("a: *x\n"), "{a:*x}");
        assert_eq!(shape("*x : a\n"), "{*x:a}");
        assert_eq!(shape("*x : *y\n"), "{*x:*y}");
    }

    #[test]
    fn mapping_with_properties_in_front() {
        assert_eq!(shape("&m\na: b\n"), "(&m){a:b}");
        assert_eq!(shape("!!map\na: b\n"), "(!!map){a:b}");
        assert_eq!(shape("&m !!map\na: b\n"), "(&m !!map){a:b}");
    }

    #[test]
    fn plain_scalars_with_colons_are_not_keys() {
        assert_eq!(shape("a:b\n"), "a:b");
        assert_eq!(shape("a: http://x/y\n"), "{a:http://x/y}");
        assert_eq!(shape("a:b: c\n"), "{a:b:c}");
        assert_eq!(shape("a: b:c\n"), "{a:b:c}");
    }

    #[test]
    fn block_scalar_values() {
        assert_eq!(shape("a: |\n  x\n  y\nb: 1\n"), "{a:|\n  x\n  y\n, b:1}");
        assert_eq!(shape("a: >-\n  x\nb: 1\n"), "{a:>-\n  x\n, b:1}");
    }

    #[test]
    fn multi_line_plain_values() {
        assert_eq!(shape("a: b\n  c\nd: e\n"), "{a:b\n  c, d:e}");
        assert_eq!(shape("a:\n  b\n  c\nd: e\n"), "{a:b\n  c, d:e}");
    }

    #[test]
    fn multi_line_quoted_values() {
        assert_eq!(shape("a: 'b\n  c'\nd: e\n"), "{a:'b\n  c', d:e}");
    }

    #[test]
    fn long_mappings_keep_order() {
        let mut text = String::new();
        let mut expected = Vec::new();
        for index in 0..200 {
            text.push_str(&format!("k{index}: v{index}\n"));
            expected.push(format!("k{index}:v{index}"));
        }
        assert_eq!(shape(&text), format!("{{{}}}", expected.join(", ")));
    }

    #[test]
    fn mapping_in_sequence_in_mapping() {
        assert_eq!(
            shape("a:\n  - b: 1\n    c: 2\n  - d\ne: 3\n"),
            "{a:[{b:1, c:2}, d], e:3}"
        );
    }

    // ---- indentless sequences --------------------------------------------

    #[test]
    fn indentless_sequence_as_a_value() {
        assert_eq!(shape("a:\n- b\n- c\n"), "{a:[b, c]}");
        assert_eq!(shape("a:\n- b\nd: e\n"), "{a:[b], d:e}");
        assert_eq!(shape("a:\n- b\n- c\nd:\n- e\n"), "{a:[b, c], d:[e]}");
    }

    #[test]
    fn indentless_sequence_has_no_collection_token_of_its_own() {
        let cst = parse_ok("a:\n- b\nc: d\n");
        assert_eq!(count(&cst, NodeKind::BlockSequence), 1);
        // The sequence starts at its first `-` and ends with its last item.
        assert_eq!(first_of(&cst, NodeKind::BlockSequence).text(), "- b");
    }

    #[test]
    fn indentless_sequence_with_properties() {
        assert_eq!(shape("a: !!seq\n- b\n"), "{a:(!!seq)[b]}");
        assert_eq!(shape("a: &s\n- b\n"), "{a:(&s)[b]}");
        assert_eq!(shape("a: &s !!seq\n- b\n- c\n"), "{a:(&s !!seq)[b, c]}");
    }

    #[test]
    fn indentless_sequence_in_nested_mapping() {
        assert_eq!(
            shape("a:\n  b:\n  - c\n  - d\n  e: f\n"),
            "{a:{b:[c, d], e:f}}"
        );
        assert_eq!(shape("a:\n  b:\n  - c\ng: h\n"), "{a:{b:[c]}, g:h}");
    }

    #[test]
    fn indentless_sequence_inside_a_sequence_item() {
        assert_eq!(shape("- a:\n  - b\n  - c\n- d\n"), "[{a:[b, c]}, d]");
        assert_eq!(shape("- a:\n  - b\n  c: d\n"), "[{a:[b], c:d}]");
    }

    #[test]
    fn indentless_sequence_of_mappings_and_sequences() {
        assert_eq!(
            shape("a:\n- b: 1\n  c: 2\n- d: 3\n"),
            "{a:[{b:1, c:2}, {d:3}]}"
        );
        assert_eq!(shape("a:\n- - b\n  - c\n- d\n"), "{a:[[b, c], d]}");
    }

    #[test]
    fn nested_indentless_sequences() {
        assert_eq!(
            shape("a:\n- b:\n  - c\n  - d\n- e\n"),
            "{a:[{b:[c, d]}, e]}"
        );
    }

    #[test]
    fn indentless_sequence_after_an_explicit_key_or_value() {
        assert_eq!(shape("?\n- a\n- b\n:\n- c\n- d\n"), "{?[a, b]:[c, d]}");
        assert_eq!(shape("? a\n:\n- b\n"), "{?a:[b]}");
        assert_eq!(shape("? a\n: - b\n  - c\n"), "{?a:[b, c]}");
    }

    #[test]
    fn sequence_at_the_key_column_belongs_to_the_key_only() {
        assert_eq!(shape("a:\n- b\nc:\n- d\n"), "{a:[b], c:[d]}");
        assert_eq!(syntax("a: b\n- c\n"), (SyntaxKind::UnexpectedToken, 2, 1));
    }

    // ---- explicit entries -----------------------------------------------

    #[test]
    fn explicit_entry() {
        assert_eq!(shape("? a\n: b\n"), "{?a:b}");
        assert_eq!(
            sig("? a\n: b\n"),
            doc(
                "BlockMapping[Entry[KeyIndicator\"?\" Scalar(Plain)[Plain\"a\"] \
                 ValueIndicator\":\" Scalar(Plain)[Plain\"b\"]]]"
            )
        );
    }

    #[test]
    fn explicit_key_without_value() {
        assert_eq!(shape("? a\n"), "{?a|~}");
        assert_eq!(shape("? a\n? b\n"), "{?a|~, ?b|~}");
        assert_eq!(shape("? a\nb: c\n"), "{?a|~, b:c}");
    }

    #[test]
    fn explicit_empty_key() {
        assert_eq!(shape("?\n: b\n"), "{?~:b}");
        assert_eq!(shape("? \n: b\n"), "{?~:b}");
    }

    #[test]
    fn explicit_empty_key_and_value() {
        assert_eq!(shape("?\n:\n"), "{?~:~}");
        assert_eq!(shape("?\n"), "{?~|~}");
        assert_eq!(shape("?"), "{?~|~}");
    }

    #[test]
    fn value_without_a_key() {
        assert_eq!(shape(": a\n"), "{~:a}");
        assert_eq!(shape(":\n"), "{~:~}");
        assert_eq!(shape(": a\n: b\n"), "{~:a, ~:b}");
        assert_eq!(shape("a: b\n: c\n"), "{a:b, ~:c}");
    }

    #[test]
    fn explicit_entries_mixed_with_implicit_ones() {
        assert_eq!(shape("a: 1\n? b\n: 2\nc: 3\n"), "{a:1, ?b:2, c:3}");
    }

    #[test]
    fn complex_keys() {
        assert_eq!(shape("? - a\n  - b\n: c\n"), "{?[a, b]:c}");
        assert_eq!(shape("? a: b\n: c\n"), "{?{a:b}:c}");
        assert_eq!(shape("? - a\n  - b\n: - c\n  - d\n"), "{?[a, b]:[c, d]}");
        assert_eq!(shape("? a: b\n  c: d\n: e: f\n"), "{?{a:b, c:d}:{e:f}}");
    }

    #[test]
    fn explicit_key_forms() {
        assert_eq!(shape("? |\n  x\n: y\n"), "{?|\n  x\n:y}");
        assert_eq!(shape("? 'q'\n: \"r\"\n"), "{?'q':\"r\"}");
        assert_eq!(shape("? a\n  b\n: c\n"), "{?a\n  b:c}");
        assert_eq!(shape("? &x a\n: *x\n"), "{?(&x)a:*x}");
        assert_eq!(shape("? !!str\n: x\n"), "{?(!!str)~:x}");
        assert_eq!(shape("? *x\n: y\n"), "{?*x:y}");
    }

    #[test]
    fn explicit_value_forms() {
        assert_eq!(shape("? a\n: |\n  x\n"), "{?a:|\n  x\n}");
        assert_eq!(shape("? a\n: &y b\n"), "{?a:(&y)b}");
        assert_eq!(shape("? a\n:\n  - b\n"), "{?a:[b]}");
        assert_eq!(shape("? a\n:\n  b: c\n"), "{?a:{b:c}}");
    }

    #[test]
    fn explicit_entry_inside_a_sequence() {
        assert_eq!(shape("- ? a\n  : b\n- c\n"), "[{?a:b}, c]");
        assert_eq!(shape("- ? a\n"), "[{?a|~}]");
    }

    // ---- compact and nested forms -----------------------------------------

    #[test]
    fn compact_mapping_in_a_sequence() {
        assert_eq!(shape("- a: b\n  c: d\n"), "[{a:b, c:d}]");
        assert_eq!(shape("- a:\n  - b\n"), "[{a:[b]}]");
        assert_eq!(shape("- - a: b\n    c: d\n"), "[[{a:b, c:d}]]");
    }

    #[test]
    fn compact_sequence_as_an_explicit_key() {
        assert_eq!(shape("? - a\n"), "{?[a]|~}");
    }

    #[test]
    fn compact_nesting_depths() {
        assert_eq!(shape("- - - a: b\n"), "[[[{a:b}]]]");
        assert_eq!(shape("- a:\n    b: c\n"), "[{a:{b:c}}]");
    }

    #[test]
    fn collections_that_start_on_the_key_line_are_errors() {
        assert_eq!(syntax("a: - b\n").0, SyntaxKind::UnexpectedToken);
        assert_eq!(syntax("a: b: c\n").0, SyntaxKind::UnexpectedToken);
        assert_eq!(syntax("- a: - b\n").0, SyntaxKind::UnexpectedToken);
    }

    // ---- trivia placement ---------------------------------------------------

    #[test]
    fn comments_between_entries_belong_to_the_mapping() {
        let cst = parse_ok("a: 1\n# between\nb: 2\n");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[BlockMapping[Entry[Scalar(Plain)[Plain\"a\"] ValueIndicator\":\" \
             Whitespace\" \" Scalar(Plain)[Plain\"1\"]] LineBreak\"\\n\" Comment\"# between\" \
             LineBreak\"\\n\" Entry[Scalar(Plain)[Plain\"b\"] ValueIndicator\":\" \
             Whitespace\" \" Scalar(Plain)[Plain\"2\"]]]] LineBreak\"\\n\"]"
        );
    }

    #[test]
    fn trailing_comment_after_the_last_entry_belongs_to_the_parent() {
        let cst = parse_ok("a: 1 # tail\n");
        let rendered = render(&cst, true);
        assert!(
            rendered.ends_with(
                "Scalar(Plain)[Plain\"1\"]]]] Whitespace\" \" Comment\"# tail\" LineBreak\"\\n\"]"
            ),
            "{rendered}"
        );
    }

    #[test]
    fn comment_after_a_nested_block_belongs_to_the_enclosing_collection() {
        let cst = parse_ok("a:\n  b: 1\n  # inner\nc: 2\n");
        let rendered = render(&cst, true);
        // The comment sits after the inner mapping, in the outer one.
        assert!(
            rendered.contains(
                "Scalar(Plain)[Plain\"1\"]]]] LineBreak\"\\n\" Whitespace\"  \" Comment\"# inner\""
            ),
            "{rendered}"
        );
    }

    #[test]
    fn comment_between_key_and_value_stays_in_the_entry() {
        let cst = parse_ok("a:\n  # c\n  b\n");
        let rendered = render(&cst, true);
        assert!(
            rendered
                .contains("ValueIndicator\":\" LineBreak\"\\n\" Whitespace\"  \" Comment\"# c\""),
            "{rendered}"
        );
        assert_eq!(shape("a:\n  # c\n  b\n"), "{a:b}");
    }

    #[test]
    fn comments_after_indicators() {
        assert_eq!(shape("- # c\n  a\n"), "[a]");
        assert_eq!(shape("a: # c\n  b\n"), "{a:b}");
        assert_eq!(shape("? # c\n  a\n: # d\n  b\n"), "{?a:b}");
        assert_eq!(shape("a: # c\n  - b\n"), "{a:[b]}");
    }

    #[test]
    fn blank_lines_and_comments_before_and_inside() {
        assert_eq!(shape("\n# lead\n\na: 1\n\n\nb: 2\n\n# end\n"), "{a:1, b:2}");
        assert_eq!(shape("- a\n\n# c\n\n- b\n"), "[a, b]");
    }

    #[test]
    fn trivia_before_the_end_of_an_indentless_sequence() {
        assert_eq!(shape("a:\n- b\n# c\n- d\n# e\nf: g\n"), "{a:[b, d], f:g}");
    }

    #[test]
    fn crlf_and_cr_line_breaks() {
        assert_eq!(shape("a: 1\r\nb:\r\n- c\r\n"), "{a:1, b:[c]}");
        assert_eq!(shape("- a\r- b\r"), "[a, b]");
        assert_eq!(shape("? a\r\n: b\r\n"), "{?a:b}");
    }

    #[test]
    fn tabs_as_separation() {
        assert_eq!(shape("a:\tb\n"), "{a:b}");
        assert_eq!(shape("-\ta\n"), "[a]");
        assert_eq!(shape("a: b\t# c\n"), "{a:b}");
        assert_eq!(syntax("a:\n\t- b\n").0, SyntaxKind::TabIndentation);
    }

    #[test]
    fn byte_order_mark_before_a_collection() {
        assert_eq!(shape("\u{feff}a: b\n"), "{a:b}");
        assert_eq!(shape("\u{feff}- a\n"), "[a]");
    }

    #[test]
    fn spans_of_collections_start_and_end_at_tokens() {
        let cst = parse_ok("  a: 1\n  b: 2  # c\n\n");
        let mapping = first_of(&cst, NodeKind::BlockMapping);
        assert_eq!(mapping.text(), "a: 1\n  b: 2");
        let entries: Vec<String> = mapping
            .child_nodes()
            .map(|node| node.text().to_owned())
            .collect();
        assert_eq!(entries, ["a: 1", "b: 2"]);
    }

    #[test]
    fn empty_value_is_placed_before_trailing_trivia() {
        let cst = parse_ok("a: # c\nb: 1\n");
        let entry = first_of(&cst, NodeKind::Entry);
        let last = entry.child_nodes().last().expect("value");
        assert!(last.is_empty());
        assert_eq!(last.span().start, 2);
        assert_eq!(entry.text(), "a:");
    }

    #[test]
    fn empty_key_is_placed_at_the_value_indicator() {
        let cst = parse_ok("  : a\n");
        let entry = first_of(&cst, NodeKind::Entry);
        let key = entry.child_nodes().next().expect("key");
        assert!(key.is_empty());
        assert_eq!(key.span().start, 2);
    }

    // ---- documents ----------------------------------------------------------

    #[test]
    fn block_collections_in_documents() {
        assert_eq!(shape("---\na: b\n"), "{a:b}");
        assert_eq!(shape("---\n- a\n"), "[a]");
        assert_eq!(shape("a: b\n---\n- c\n"), "{a:b} | [c]");
        assert_eq!(shape("a: b\n...\n---\nc: d\n...\n"), "{a:b} | {c:d}");
        assert_eq!(shape("--- # c\na: b\n"), "{a:b}");
        assert_eq!(shape("--- !!map\na: b\n"), "(!!map){a:b}");
        assert_eq!(shape("--- &m\n- a\n"), "(&m)[a]");
    }

    #[test]
    fn documents_after_a_collection_with_trailing_comments() {
        assert_eq!(shape("- a\n# c\n---\n- b\n"), "[a] | [b]");
        assert_eq!(shape("a:\n- b\n...\n# c\n"), "{a:[b]}");
    }

    #[test]
    fn directives_before_a_block_collection() {
        assert_eq!(shape("%YAML 1.2\n---\na: b\n"), "{a:b}");
        assert_eq!(
            shape("%TAG !e! tag:e,2000:\n---\n!e!x a: b\n"),
            "{(!e!x)a:b}"
        );
    }

    #[test]
    fn collections_on_the_marker_line_are_still_errors() {
        assert_eq!(syntax("--- a: b\n"), (SyntaxKind::UnexpectedToken, 1, 6));
        assert_eq!(syntax("--- - a\n"), (SyntaxKind::UnexpectedToken, 1, 5));
        assert_eq!(syntax("--- ? a\n").0, SyntaxKind::UnexpectedToken);
    }

    // ---- errors -------------------------------------------------------------

    #[test]
    fn sequence_item_after_a_mapping_is_an_error() {
        assert_eq!(syntax("a: b\n- c\n"), (SyntaxKind::UnexpectedToken, 2, 1));
        assert_eq!(
            syntax("a: b\nc: d\n- e\n"),
            (SyntaxKind::UnexpectedToken, 3, 1)
        );
    }

    #[test]
    fn mapping_key_after_a_sequence_is_an_error() {
        assert_eq!(syntax("- a\nb: c\n").0, SyntaxKind::UnexpectedToken);
        assert_eq!(syntax("- a\n? b\n").0, SyntaxKind::UnexpectedToken);
    }

    #[test]
    fn explicit_key_followed_by_a_dash_is_an_error() {
        assert_eq!(syntax("? a\n- b\n"), (SyntaxKind::UnexpectedToken, 2, 1));
    }

    #[test]
    fn bad_indentation_is_an_error() {
        assert!(matches!(
            parse_err("a:\n  b: 1\n c: 2\n"),
            YamlError::Syntax { .. }
        ));
        assert!(matches!(
            parse_err("a: 1\n  b: 2\n"),
            YamlError::Syntax { .. }
        ));
    }

    #[test]
    fn properties_on_an_alias_in_a_collection_are_rejected() {
        assert_eq!(syntax("a: &x *y\n"), (SyntaxKind::PropertiesOnAlias, 1, 7));
        assert_eq!(syntax("- &x *y\n"), (SyntaxKind::PropertiesOnAlias, 1, 6));
        assert_eq!(syntax("? &x *y\n").0, SyntaxKind::PropertiesOnAlias);
    }

    #[test]
    fn duplicate_properties_in_a_collection_are_rejected() {
        assert_eq!(syntax("- &a &b x\n").0, SyntaxKind::UnexpectedToken);
        assert_eq!(syntax("a: !t !u x\n").0, SyntaxKind::UnexpectedToken);
    }

    #[test]
    fn undefined_tag_handles_in_a_collection_are_rejected() {
        assert_eq!(syntax("a: !e!x b\n").0, SyntaxKind::UndefinedTagHandle);
        assert_eq!(syntax("- !e!x b\n").0, SyntaxKind::UndefinedTagHandle);
    }

    #[test]
    fn anchor_limit_applies_inside_collections() {
        let limits = Limits::new().with_max_anchors(2);
        assert!(parse_stream("- &a x\n- &b y\n", &limits).is_ok());
        match parse_err_with("- &a x\n- &b y\n- &c z\n", &limits) {
            YamlError::Limit { limit, at } => {
                assert_eq!(limit, LimitKind::Anchors);
                assert_eq!((at.position.line, at.position.column), (3, 3));
            }
            other => panic!("unexpected {other}"),
        }
    }

    #[test]
    fn scanner_errors_pass_through() {
        assert_eq!(syntax("a: 'b\n").0, SyntaxKind::UnterminatedQuoted);
        assert_eq!(syntax("- a\0\n").0, SyntaxKind::ControlCharacter);
    }

    #[test]
    fn errors_are_value_free() {
        for text in [
            "sentinel: a\n- b\n",
            "- sentinel\nsentinel: x\n",
            "? sentinel\n- sentinel\n",
            "k: &sentinel *sentinel\n",
            "- &sentinel &sentinel2 x\n",
            "k: !sentinel!x v\n",
        ] {
            let error = parse_err(text);
            let shown = format!("{error} {error:?}");
            assert!(!shown.contains("sentinel"), "{text:?}: {shown}");
        }
    }

    /// Flow collections inside block ones are handed to the flow entry point at
    /// the opening bracket: whatever that entry point does, an error it
    /// reports is located there.
    #[test]
    fn flow_collections_are_handed_over_at_their_bracket() {
        for (text, line, column) in [
            ("a: [b]\n", 1, 4),
            ("- [a]\n", 1, 3),
            ("- {a: b}\n", 1, 3),
            ("[a]: b\n", 1, 1),
            ("? [a]\n", 1, 3),
            ("a:\n  b: {c}\n", 2, 6),
        ] {
            match parse_stream(text, &Limits::new()) {
                Ok(cst) => assert_eq!(cst.verify(), Ok(()), "{text:?}"),
                Err(YamlError::Syntax { at, .. }) => {
                    assert_eq!(
                        (at.position.line, at.position.column),
                        (line, column),
                        "{text:?}"
                    );
                }
                Err(other) => panic!("{text:?}: unexpected {other}"),
            }
        }
    }

    // ---- depth and limits ----------------------------------------------------

    #[test]
    fn depth_limit_counts_block_collections() {
        let ok = Limits::new().with_max_depth(3);
        assert!(parse_stream("- - - a\n", &ok).is_ok());
        assert!(matches!(
            parse_err_with("- - - - a\n", &ok),
            YamlError::Limit {
                limit: LimitKind::Depth,
                ..
            }
        ));
        let two = Limits::new().with_max_depth(2);
        assert!(parse_stream("a:\n  b: c\n", &two).is_ok());
        assert!(matches!(
            parse_err_with("a:\n  b:\n    c: d\n", &two),
            YamlError::Limit {
                limit: LimitKind::Depth,
                ..
            }
        ));
    }

    #[test]
    fn depth_limit_counts_indentless_sequences() {
        let two = Limits::new().with_max_depth(2);
        assert!(parse_stream("a:\n- b\n", &two).is_ok());
        let one = Limits::new().with_max_depth(1);
        assert!(matches!(
            parse_err_with("a:\n- b\n", &one),
            YamlError::Limit {
                limit: LimitKind::Depth,
                ..
            }
        ));
    }

    #[test]
    fn default_depth_limit_is_64() {
        let ok = format!("{}a\n", "- ".repeat(64));
        assert!(parse_stream(&ok, &Limits::new()).is_ok());
        let bad = format!("{}a\n", "- ".repeat(65));
        assert!(matches!(
            parse_err(&bad),
            YamlError::Limit {
                limit: LimitKind::Depth,
                ..
            }
        ));
    }

    #[test]
    fn deep_sequences_parse_without_recursion() {
        let limits = Limits::new().with_max_depth(20_000);
        let text = format!("{}a\n", "- ".repeat(20_000));
        let cst = match parse_stream(&text, &limits) {
            Ok(cst) => cst,
            Err(error) => panic!("deep sequence failed: {error}"),
        };
        assert_eq!(count(&cst, NodeKind::BlockSequence), 20_000);
        assert_eq!(cst.verify(), Ok(()));
        assert_eq!(cst.concat_tokens(), text);
    }

    #[test]
    fn deep_mappings_parse_without_recursion() {
        let depth = 1_500;
        let mut text = String::new();
        for level in 0..depth {
            text.push_str(&" ".repeat(level));
            text.push_str("k:\n");
        }
        text.push_str(&" ".repeat(depth));
        text.push_str("v\n");
        let limits = Limits::new().with_max_depth(2_000);
        let cst = match parse_stream(&text, &limits) {
            Ok(cst) => cst,
            Err(error) => panic!("deep mapping failed: {error}"),
        };
        assert_eq!(count(&cst, NodeKind::BlockMapping), depth);
        assert_eq!(cst.verify(), Ok(()));
    }

    #[test]
    fn deep_indentless_nesting_parses_without_recursion() {
        // `k:` then `- k:` one level deeper each time, every sequence at its
        // key's column.
        let depth = 500;
        let mut text = String::from("k:\n");
        for level in 1..depth {
            text.push_str(&" ".repeat(2 * (level - 1)));
            text.push_str("- k:\n");
        }
        text.push_str(&" ".repeat(2 * (depth - 1)));
        text.push_str("- v\n");
        let limits = Limits::new().with_max_depth(5_000);
        let cst = match parse_stream(&text, &limits) {
            Ok(cst) => cst,
            Err(error) => panic!("deep indentless nesting failed: {error}"),
        };
        assert_eq!(count(&cst, NodeKind::BlockMapping), depth);
        assert_eq!(count(&cst, NodeKind::BlockSequence), depth);
        assert_eq!(cst.verify(), Ok(()));
        assert_eq!(cst.concat_tokens(), text);
    }

    #[test]
    fn many_entries_and_items_do_not_grow_the_stack() {
        let mut text = String::new();
        for index in 0..20_000 {
            text.push_str(&format!("- k{index}: v\n"));
        }
        let cst = parse_ok(&text);
        assert_eq!(count(&cst, NodeKind::BlockMapping), 20_000);
        assert_eq!(count(&cst, NodeKind::Item), 20_000);
    }

    // ---- structure counts ---------------------------------------------------

    #[test]
    fn node_counts_match_the_structure() {
        let cst = parse_ok("- a: 1\n  b: 2\n- - c\n- ? d\n");
        assert_eq!(count(&cst, NodeKind::BlockSequence), 2);
        assert_eq!(count(&cst, NodeKind::BlockMapping), 2);
        assert_eq!(count(&cst, NodeKind::Item), 4);
        assert_eq!(count(&cst, NodeKind::Entry), 3);
    }

    #[test]
    fn every_entry_has_a_key_and_a_value_node() {
        for text in [
            "a: b\n",
            "a:\n",
            "? a\n",
            "?\n",
            ": a\n",
            ":\n",
            "? a\n: b\n",
            "a:\n- b\n",
            "? - a\n: - b\n",
        ] {
            let cst = parse_ok(text);
            if let Some(root) = cst.root() {
                for entry in root
                    .descendant_nodes()
                    .filter(|n| n.kind() == NodeKind::Entry)
                {
                    let nodes = entry
                        .child_nodes()
                        .filter(|n| n.kind() != NodeKind::Properties)
                        .count();
                    assert_eq!(nodes, 2, "{text:?}");
                }
            }
        }
    }

    // ---- vendored cases -------------------------------------------------------

    /// Calls `visit(id, text, events, invalid)` for every vendored case.
    fn for_each_case(mut visit: impl FnMut(&str, &str, &str, bool)) {
        fn walk(dir: &std::path::Path, visit: &mut dyn FnMut(&str, &str, &str, bool)) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                if path.is_dir() {
                    walk(&path, visit);
                } else if path.file_name().is_some_and(|name| name == "in.yaml") {
                    let Ok(bytes) = std::fs::read(&path) else {
                        continue;
                    };
                    let Ok(text) = String::from_utf8(bytes) else {
                        continue;
                    };
                    let parent = path.parent();
                    let events = parent
                        .map(|dir| dir.join("test.event"))
                        .and_then(|file| std::fs::read(file).ok())
                        .and_then(|bytes| String::from_utf8(bytes).ok())
                        .unwrap_or_default();
                    let invalid = parent.is_some_and(|dir| dir.join("error").exists());
                    visit(&path.display().to_string(), &text, &events, invalid);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("data")
            .join("yaml")
            .join("yaml-test-suite");
        walk(&root, &mut visit);
    }

    /// The block-only valid cases (no flow collection in `test.event`) that
    /// parse: the tree verifies and keeps identity, and its collection, scalar,
    /// alias and document counts agree with the events.
    #[test]
    fn vendored_block_only_cases_verify_and_match_event_counts() {
        let (mut total, mut parsed) = (0usize, 0usize);
        let mut mismatches = Vec::new();
        for_each_case(|id, text, events, invalid| {
            if invalid || events.is_empty() {
                return;
            }
            let has_flow = events
                .lines()
                .any(|line| line.starts_with("+SEQ []") || line.starts_with("+MAP {}"));
            if has_flow {
                return;
            }
            total += 1;
            let Ok(cst) = parse_stream(text, &Limits::new()) else {
                return;
            };
            parsed += 1;
            assert_eq!(cst.verify(), Ok(()), "{id}");
            assert_eq!(cst.concat_tokens(), text, "{id}");
            let lines = |prefix: &str| events.lines().filter(|l| l.starts_with(prefix)).count();
            let scalars = cst.root().map_or(0, |root| {
                root.descendant_nodes()
                    .filter(|n| matches!(n.kind(), NodeKind::Scalar(_)))
                    .count()
            });
            let agree = count(&cst, NodeKind::BlockMapping) == lines("+MAP")
                && count(&cst, NodeKind::BlockSequence) == lines("+SEQ")
                && count(&cst, NodeKind::Alias) == lines("=ALI")
                && scalars == lines("=VAL")
                && count(&cst, NodeKind::Document) == lines("+DOC");
            if !agree {
                mismatches.push(id.to_owned());
            }
        });
        assert!(total > 100, "too few block-only cases: {total}");
        assert!(parsed > 100, "too few parsed: {parsed} of {total}");
        assert!(
            mismatches.is_empty(),
            "{} mismatches: {mismatches:?}",
            mismatches.len()
        );
    }

    /// No vendored input, valid or not, panics the block driver.
    #[test]
    fn vendored_inputs_never_panic() {
        let mut seen = 0usize;
        for_each_case(|_, text, _, _| {
            seen += 1;
            if let Ok(cst) = parse_stream(text, &Limits::new()) {
                assert_eq!(cst.verify(), Ok(()));
                assert_eq!(cst.concat_tokens(), text);
            }
        });
        assert!(seen > 300, "suite not found: {seen}");
    }

    // ---- pseudo-random inputs ---------------------------------------------------

    /// Block-structure inputs built from a fixed seed never panic and keep the
    /// tree invariants when they parse.
    #[test]
    fn random_block_inputs_keep_identity() {
        let alphabet: [&str; 22] = [
            "- ", "? ", ": ", "a", "b", " ", "  ", "\n", "\r\n", "# c", "&x ", "*x", "!t ", "'q'",
            "|\n x\n", ">-\n y\n", "---\n", "...\n", "\t", "a: ", "- a\n", "k:\n",
        ];
        let mut state: u64 = 0x1234_5678_9ABC_DEF0;
        let mut next = move || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let mut parsed = 0usize;
        for _ in 0..6000 {
            let mut text = String::new();
            for _ in 0..(next() % 14) {
                let index = usize::try_from(next() % 22).unwrap_or(0);
                text.push_str(alphabet.get(index).copied().unwrap_or(""));
            }
            if let Ok(cst) = parse_stream(&text, &Limits::new()) {
                parsed += 1;
                assert_eq!(cst.verify(), Ok(()), "{text:?}");
                assert_eq!(cst.concat_tokens(), text, "{text:?}");
            }
        }
        assert!(parsed > 100, "too few inputs parsed: {parsed}");
    }
}
