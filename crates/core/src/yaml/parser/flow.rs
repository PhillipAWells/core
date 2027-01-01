//! Parser: flow collections.
//!
//! [`Parser::parse_flow_collection`] parses a flow sequence or mapping and
//! everything nested in it with an explicit stack of open collections, so the
//! nesting depth of the input never becomes native recursion. The contract is
//! in `docs/spec-parser-flow.md`.

use super::Parser;
use super::node::Head;
use crate::yaml::cst::NodeKind;
use crate::yaml::error::{SyntaxKind, YamlError};
use crate::yaml::scanner::token::TokenKind as ScanToken;
use crate::yaml::span::Span;

/// Where a flow collection is in its entry list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// An entry may start, or the collection may end: right after the opening
    /// bracket and after a comma.
    Entry,
    /// An entry is complete: a comma or the closing bracket follows.
    AfterEntry,
}

/// What the child collection that is being parsed is in the open entry of its
/// parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// The content of a sequence item.
    Item,
    /// The key of a mapping entry.
    Key,
    /// The value of a mapping entry.
    Value,
}

/// How an entry starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Begin {
    /// A node, announced as a key by the scanner (`implicit`) or not.
    Node { implicit: bool },
    /// The explicit key indicator `?`.
    Explicit,
    /// The value indicator `:` with no key before it.
    EmptyKey,
}

/// One open flow collection.
#[derive(Debug, Clone, Copy)]
struct Frame {
    /// A mapping (`{`) or a sequence (`[`).
    map: bool,
    phase: Phase,
    /// What the child collection being parsed is, while one is open.
    slot: Slot,
    /// The open entry of a sequence is a single pair: its `Item`,
    /// implicit `FlowMapping` and `Entry` are open.
    pair: bool,
    /// Where the collection's opening bracket is.
    opener: Span,
}

/// Returns `true` for the tokens that end a flow collection or the document
/// before its brackets are closed.
const fn ends_input(kind: ScanToken) -> bool {
    matches!(
        kind,
        ScanToken::StreamEnd | ScanToken::DocumentStart | ScanToken::DocumentEnd
    )
}

impl Parser<'_> {
    /// Parses the flow collection that starts at the next token
    /// (`FlowSequenceStart` or `FlowMappingStart`), with its properties, if
    /// any, already in the tree, up to and including its closing bracket.
    ///
    /// # Errors
    ///
    /// A bracket that does not match (`MismatchedBracket`), a collection that
    /// is not closed before the end of the stream or a document marker
    /// (`UnterminatedFlow`, at the opening bracket), a missing or extra comma
    /// or an indicator where none belongs (`UnexpectedToken`), a content line
    /// indented less than the enclosing block structure needs
    /// (`BadIndentation`), and the scanner's errors.
    pub(super) fn parse_flow_collection(&mut self) -> Result<(), YamlError> {
        let first = self.peek()?;
        let floor = self.flow_floor(first.span.start);
        let mut stack: Vec<Frame> = Vec::new();
        self.open_flow(&mut stack)?;
        while !stack.is_empty() {
            self.flow_step(&mut stack)?;
        }
        if let Some(floor) = floor {
            self.check_flow_indent(first.span.start, self.builder.cursor(), floor)?;
        }
        Ok(())
    }

    /// The innermost open frame.
    fn top<'s>(&self, stack: &'s mut [Frame]) -> Result<&'s mut Frame, YamlError> {
        match stack.last_mut() {
            Some(frame) => Ok(frame),
            None => Err(self.internal()),
        }
    }

    /// Opens the collection at the next token and pushes its frame.
    fn open_flow(&mut self, stack: &mut Vec<Frame>) -> Result<(), YamlError> {
        let token = self.peek()?;
        let (kind, map) = match token.kind {
            ScanToken::FlowSequenceStart => (NodeKind::FlowSequence, false),
            ScanToken::FlowMappingStart => (NodeKind::FlowMapping, true),
            _ => return Err(self.internal()),
        };
        self.open(kind)?;
        self.bump()?;
        stack.push(Frame {
            map,
            phase: Phase::Entry,
            slot: Slot::Item,
            pair: false,
            opener: token.span,
        });
        Ok(())
    }

    /// Does the next step of the innermost collection.
    fn flow_step(&mut self, stack: &mut Vec<Frame>) -> Result<(), YamlError> {
        let frame = *self.top(stack)?;
        match frame.phase {
            Phase::Entry => self.flow_entry(stack, frame),
            Phase::AfterEntry => self.flow_after_entry(stack, frame),
        }
    }

    /// The error for a collection that the input ends in: at its opening
    /// bracket.
    fn unterminated(&self, frame: Frame) -> YamlError {
        self.syntax_at(SyntaxKind::UnterminatedFlow, frame.opener)
    }

    /// Returns `true` when `kind` closes the collection of `frame`.
    const fn closes(frame: Frame, kind: ScanToken) -> bool {
        match kind {
            ScanToken::FlowMappingEnd => frame.map,
            ScanToken::FlowSequenceEnd => !frame.map,
            _ => false,
        }
    }

    /// Consumes the implicit key markers in front of an entry and says whether
    /// there was one.
    fn skip_implicit_keys(&mut self) -> Result<bool, YamlError> {
        let mut seen = false;
        while self.peek()?.kind == ScanToken::ImplicitKey {
            self.bump()?;
            seen = true;
        }
        Ok(seen)
    }

    /// An entry may start, or the collection ends.
    fn flow_entry(&mut self, stack: &mut Vec<Frame>, frame: Frame) -> Result<(), YamlError> {
        let implicit = self.skip_implicit_keys()?;
        let token = self.peek()?;
        match token.kind {
            kind if Self::closes(frame, kind) => self.close_flow(stack),
            ScanToken::FlowSequenceEnd | ScanToken::FlowMappingEnd => {
                Err(self.syntax_at(SyntaxKind::MismatchedBracket, token.span))
            }
            kind if ends_input(kind) => Err(self.unterminated(frame)),
            ScanToken::FlowEntry => Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span)),
            ScanToken::Key => self.begin_entry(stack, Begin::Explicit),
            ScanToken::Value => self.begin_entry(stack, Begin::EmptyKey),
            _ => self.begin_entry(stack, Begin::Node { implicit }),
        }
    }

    /// Opens the nodes of an entry and parses its first part.
    fn begin_entry(&mut self, stack: &mut Vec<Frame>, begin: Begin) -> Result<(), YamlError> {
        let frame = *self.top(stack)?;
        let pair = !frame.map && begin != (Begin::Node { implicit: false });
        if frame.map {
            self.open(NodeKind::Entry)?;
        } else if pair {
            self.open(NodeKind::Item)?;
            self.open(NodeKind::FlowMapping)?;
            self.open(NodeKind::Entry)?;
        } else {
            self.open(NodeKind::Item)?;
        }
        let slot = if pair || frame.map {
            Slot::Key
        } else {
            Slot::Item
        };
        {
            let top = self.top(stack)?;
            top.pair = pair;
            top.slot = slot;
        }
        match begin {
            Begin::Node { .. } => self.flow_node(stack),
            Begin::Explicit => {
                self.bump()?;
                self.flow_node(stack)
            }
            Begin::EmptyKey => {
                self.empty_scalar()?;
                self.after_key(stack)
            }
        }
    }

    /// Parses a node in the current slot of the innermost collection: a
    /// complete node continues the entry, a collection is pushed.
    fn flow_node(&mut self, stack: &mut Vec<Frame>) -> Result<(), YamlError> {
        match self.parse_node_head()? {
            Head::Done => self.resume(stack),
            Head::FlowCollection => self.open_flow(stack),
            Head::BlockCollection => {
                let token = self.peek()?;
                Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span))
            }
        }
    }

    /// The node in the current slot of the innermost collection is complete.
    fn resume(&mut self, stack: &mut Vec<Frame>) -> Result<(), YamlError> {
        let frame = *self.top(stack)?;
        match frame.slot {
            Slot::Item => {
                self.close()?;
                self.top(stack)?.phase = Phase::AfterEntry;
                Ok(())
            }
            Slot::Key => self.after_key(stack),
            Slot::Value => self.end_entry(stack),
        }
    }

    /// The key of the open entry is complete: a `:` starts the value, a comma
    /// or the end of the collection leaves the entry without one.
    fn after_key(&mut self, stack: &mut Vec<Frame>) -> Result<(), YamlError> {
        let frame = *self.top(stack)?;
        let token = self.peek()?;
        match token.kind {
            ScanToken::Value => {
                self.bump()?;
                self.top(stack)?.slot = Slot::Value;
                self.flow_node(stack)
            }
            ScanToken::FlowEntry | ScanToken::FlowSequenceEnd | ScanToken::FlowMappingEnd => {
                self.end_entry(stack)
            }
            kind if ends_input(kind) => Err(self.unterminated(frame)),
            _ => Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span)),
        }
    }

    /// Closes the open entry and, for a single pair, its mapping and item.
    fn end_entry(&mut self, stack: &mut [Frame]) -> Result<(), YamlError> {
        let frame = *self.top(stack)?;
        self.close()?;
        if frame.pair {
            self.close()?;
            self.close()?;
        }
        let top = self.top(stack)?;
        top.pair = false;
        top.phase = Phase::AfterEntry;
        Ok(())
    }

    /// An entry is complete: a comma starts the next one, a closing bracket
    /// ends the collection.
    fn flow_after_entry(&mut self, stack: &mut Vec<Frame>, frame: Frame) -> Result<(), YamlError> {
        let token = self.peek()?;
        match token.kind {
            ScanToken::FlowEntry => {
                self.bump()?;
                self.top(stack)?.phase = Phase::Entry;
                Ok(())
            }
            kind if Self::closes(frame, kind) => self.close_flow(stack),
            ScanToken::FlowSequenceEnd | ScanToken::FlowMappingEnd => {
                Err(self.syntax_at(SyntaxKind::MismatchedBracket, token.span))
            }
            kind if ends_input(kind) => Err(self.unterminated(frame)),
            // A `:` after a complete sequence item on a later line: the key of
            // a single pair must be on the line of its `:`.
            ScanToken::Value if !frame.map && self.break_before_next() => {
                Err(self.syntax_at(SyntaxKind::ImplicitKeyMultiline, token.span))
            }
            _ => Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span)),
        }
    }

    /// Consumes the closing bracket and pops the collection; the parent, if
    /// any, continues with the node it was waiting for.
    fn close_flow(&mut self, stack: &mut Vec<Frame>) -> Result<(), YamlError> {
        self.bump()?;
        self.close()?;
        stack.pop();
        if stack.is_empty() {
            Ok(())
        } else {
            self.resume(stack)
        }
    }

    // ---- indentation -----------------------------------------------------

    /// The least indentation a content line of the flow collection that opens
    /// at `bracket` needs, when the line of the bracket shows the enclosing
    /// block collection: one more than the column of the collection's first
    /// indicator or key. `None` when the line does not show it.
    fn flow_floor(&self, bracket: usize) -> Option<usize> {
        let before = self.text.get(..bracket)?;
        let line_start = before
            .rfind(['\n', '\r'])
            .map_or(0, |at| at.saturating_add(1));
        let mut rest = before.get(line_start..)?;
        let mut column = 0usize;
        let mut last_indicator: Option<usize> = None;
        loop {
            let trimmed = rest.trim_start_matches(' ');
            column = column.saturating_add(rest.len().saturating_sub(trimmed.len()));
            rest = trimmed;
            let mut chars = rest.chars();
            let indicator = matches!(chars.next(), Some('-' | '?' | ':'))
                && matches!(chars.next(), Some(' ' | '\t'));
            if !indicator {
                break;
            }
            last_indicator = Some(column);
            column = column.saturating_add(1);
            rest = rest.get(1..)?;
        }
        // The properties of the flow node are not part of a key before them.
        let mut remainder = rest.trim_end();
        while let Some((head, word)) = remainder.rsplit_once([' ', '\t']) {
            if !word.starts_with(['!', '&']) {
                break;
            }
            remainder = head.trim_end();
        }
        let is_key = remainder.ends_with(':') && !remainder.starts_with(['!', '&']);
        let block = if is_key { Some(column) } else { last_indicator };
        block.map(|block| block.saturating_add(1))
    }

    /// Checks that every content line of the collection spanning
    /// `start..end` (after the first line) is indented by at least `floor`
    /// spaces. Blank lines and comment lines are free.
    fn check_flow_indent(&self, start: usize, end: usize, floor: usize) -> Result<(), YamlError> {
        let bytes = self.text.as_bytes();
        let mut at = start;
        while at < end {
            let line = match bytes.get(at) {
                Some(b'\n') => at.saturating_add(1),
                Some(b'\r') => {
                    let next = at.saturating_add(1);
                    if bytes.get(next) == Some(&b'\n') {
                        next.saturating_add(1)
                    } else {
                        next
                    }
                }
                Some(_) => {
                    at = at.saturating_add(1);
                    continue;
                }
                None => break,
            };
            at = line;
            if line >= end {
                break;
            }
            self.check_flow_line(line, floor)?;
        }
        Ok(())
    }

    /// Checks the line that starts at `line`.
    fn check_flow_line(&self, line: usize, floor: usize) -> Result<(), YamlError> {
        let bytes = self.text.as_bytes();
        let mut spaces = 0usize;
        while bytes.get(line.saturating_add(spaces)) == Some(&b' ') {
            spaces = spaces.saturating_add(1);
        }
        let mut at = line.saturating_add(spaces);
        let content = at;
        while matches!(bytes.get(at), Some(b' ' | b'\t')) {
            at = at.saturating_add(1);
        }
        if matches!(bytes.get(at), None | Some(b'\n' | b'\r' | b'#')) || spaces >= floor {
            return Ok(());
        }
        let kind = if content < at {
            SyntaxKind::TabIndentation
        } else {
            SyntaxKind::BadIndentation
        };
        Err(self.syntax_at(kind, Span::new(content, content)))
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse_stream;
    use super::super::tests::{parse_err, parse_err_with, parse_ok, render, syntax};
    use super::Parser;
    use crate::yaml::cst::{Element, NodeKind, NodeRef, TokenKind};
    use crate::yaml::error::{LimitKind, SyntaxKind, YamlError};
    use crate::yaml::limits::Limits;

    /// The structure of a flow tree on one line: `S(..)` sequence, `M(..)`
    /// mapping, `I(..)` item, `E(..)` entry, scalars and aliases as their
    /// text (`_` when empty), properties as `P<text>`, `?` and `:` as
    /// themselves; brackets, commas and trivia are left out.
    fn compact(text: &str) -> String {
        fn walk(node: NodeRef<'_>, out: &mut Vec<String>) {
            let (open, close) = match node.kind() {
                NodeKind::FlowSequence => ("S(", ")"),
                NodeKind::FlowMapping => ("M(", ")"),
                NodeKind::Item => ("I(", ")"),
                NodeKind::Entry => ("E(", ")"),
                NodeKind::Scalar(_) | NodeKind::Alias => {
                    out.push(if node.is_empty() {
                        "_".to_owned()
                    } else {
                        node.text().to_owned()
                    });
                    return;
                }
                NodeKind::Properties => {
                    out.push(format!("P<{}>", node.text()));
                    return;
                }
                _ => ("", ""),
            };
            let mut inner = Vec::new();
            for child in node.children() {
                match child {
                    Element::Node(child) => walk(child, &mut inner),
                    Element::Token(token) => match token.kind() {
                        TokenKind::KeyIndicator => inner.push("?".to_owned()),
                        TokenKind::ValueIndicator => inner.push(":".to_owned()),
                        _ => {}
                    },
                }
            }
            if open.is_empty() {
                out.extend(inner);
            } else {
                out.push(format!("{open}{}{close}", inner.join(" ")));
            }
        }
        let cst = parse_ok(text);
        let mut out = Vec::new();
        if let Some(root) = cst.root() {
            walk(root, &mut out);
        }
        out.join(" ")
    }

    /// `(kind, line, column)` of the syntax error of `text`.
    fn err(text: &str) -> (SyntaxKind, usize, usize) {
        syntax(text)
    }

    // ---- shapes ----------------------------------------------------------

    #[test]
    fn empty_collections() {
        assert_eq!(compact("[]"), "S()");
        assert_eq!(compact("{}"), "M()");
        assert_eq!(compact("[ ]"), "S()");
        assert_eq!(compact("{  }"), "M()");
        assert_eq!(compact("[\n]"), "S()");
    }

    #[test]
    fn exact_tree_of_a_sequence() {
        assert_eq!(
            render(&parse_ok("[a, b]"), false),
            "Stream[Document[FlowSequence[FlowSequenceStart\"[\" Item[Scalar(Plain)[Plain\"a\"]] \
             FlowSeparator\",\" Item[Scalar(Plain)[Plain\"b\"]] FlowSequenceEnd\"]\"]]]"
        );
    }

    #[test]
    fn exact_tree_of_a_mapping() {
        assert_eq!(
            render(&parse_ok("{a: 1}"), false),
            "Stream[Document[FlowMapping[FlowMappingStart\"{\" Entry[Scalar(Plain)[Plain\"a\"] \
             ValueIndicator\":\" Scalar(Plain)[Plain\"1\"]] FlowMappingEnd\"}\"]]]"
        );
    }

    #[test]
    fn sequence_of_scalars() {
        assert_eq!(compact("[a, b, c]"), "S(I(a) I(b) I(c))");
        assert_eq!(compact("[a,b,c]"), "S(I(a) I(b) I(c))");
        assert_eq!(compact("[ a , b ]"), "S(I(a) I(b))");
    }

    #[test]
    fn scalar_styles_in_a_sequence() {
        assert_eq!(compact("['a', \"b\", c d]"), "S(I('a') I(\"b\") I(c d))");
    }

    #[test]
    fn aliases_in_flow() {
        assert_eq!(compact("[*a, *b]"), "S(I(*a) I(*b))");
        assert_eq!(compact("{a: *b}"), "M(E(a : *b))");
        assert_eq!(compact("{*a : b}"), "M(E(*a : b))");
        assert_eq!(compact("[*a : b]"), "S(I(M(E(*a : b))))");
    }

    #[test]
    fn trailing_commas() {
        assert_eq!(compact("[a,]"), "S(I(a))");
        assert_eq!(compact("[a, b, ]"), "S(I(a) I(b))");
        assert_eq!(compact("{a: 1,}"), "M(E(a : 1))");
        assert_eq!(compact("{a: 1, }"), "M(E(a : 1))");
    }

    #[test]
    fn mapping_entries() {
        assert_eq!(compact("{a: 1, b: 2}"), "M(E(a : 1) E(b : 2))");
        assert_eq!(compact("{a : 1}"), "M(E(a : 1))");
        assert_eq!(compact("{a:  1  }"), "M(E(a : 1))");
    }

    #[test]
    fn keys_without_values() {
        assert_eq!(compact("{a, b}"), "M(E(a) E(b))");
        assert_eq!(compact("{a}"), "M(E(a))");
        assert_eq!(compact("{a: 1, b}"), "M(E(a : 1) E(b))");
    }

    #[test]
    fn empty_values() {
        assert_eq!(compact("{a: }"), "M(E(a : _))");
        assert_eq!(compact("{a: , b: 2}"), "M(E(a : _) E(b : 2))");
        assert_eq!(compact("{a:}"), "M(E(a : _))");
    }

    #[test]
    fn empty_keys() {
        assert_eq!(compact("{: x}"), "M(E(_ : x))");
        assert_eq!(compact("{: }"), "M(E(_ : _))");
        assert_eq!(compact("{: x, : y}"), "M(E(_ : x) E(_ : y))");
    }

    #[test]
    fn explicit_keys() {
        assert_eq!(compact("{? a : b}"), "M(E(? a : b))");
        assert_eq!(compact("{? a}"), "M(E(? a))");
        assert_eq!(compact("{? a, ? b}"), "M(E(? a) E(? b))");
        assert_eq!(compact("{? : }"), "M(E(? _ : _))");
        assert_eq!(compact("{?}"), "M(E(? _))");
        assert_eq!(compact("{? : x}"), "M(E(? _ : x))");
    }

    #[test]
    fn nested_collections() {
        assert_eq!(compact("[[a], [b, c]]"), "S(I(S(I(a))) I(S(I(b) I(c))))");
        assert_eq!(
            compact("[{a: 1}, {b: 2}]"),
            "S(I(M(E(a : 1))) I(M(E(b : 2))))"
        );
        assert_eq!(compact("{a: [1, 2]}"), "M(E(a : S(I(1) I(2))))");
        assert_eq!(compact("{a: {b: c}}"), "M(E(a : M(E(b : c))))");
        assert_eq!(
            compact("{a: [b, {c: d}], e: []}"),
            "M(E(a : S(I(b) I(M(E(c : d))))) E(e : S()))"
        );
        assert_eq!(compact("[[], {}, [[]]]"), "S(I(S()) I(M()) I(S(I(S()))))");
    }

    #[test]
    fn collections_as_keys() {
        assert_eq!(compact("{[a]: b}"), "M(E(S(I(a)) : b))");
        assert_eq!(compact("{{a: b}: c}"), "M(E(M(E(a : b)) : c))");
        assert_eq!(compact("{? [a, b] : c}"), "M(E(? S(I(a) I(b)) : c))");
        assert_eq!(compact("{[a]}"), "M(E(S(I(a))))");
    }

    // ---- single pairs ----------------------------------------------------

    #[test]
    fn single_pair_in_a_sequence() {
        assert_eq!(compact("[a: b]"), "S(I(M(E(a : b))))");
        assert_eq!(compact("[a: b, c: d]"), "S(I(M(E(a : b))) I(M(E(c : d))))");
        assert_eq!(compact("[x, a: b, y]"), "S(I(x) I(M(E(a : b))) I(y))");
        assert_eq!(compact("[a : b]"), "S(I(M(E(a : b))))");
    }

    #[test]
    fn single_pair_mapping_has_no_brackets() {
        let cst = parse_ok("[a: b]");
        let pair = cst
            .root()
            .and_then(|root| {
                root.descendant_nodes()
                    .find(|node| node.kind() == NodeKind::FlowMapping)
            })
            .expect("pair mapping");
        assert_eq!(pair.text(), "a: b");
        assert!(pair.tokens().all(|token| !matches!(
            token.kind(),
            TokenKind::FlowMappingStart | TokenKind::FlowMappingEnd
        )));
    }

    #[test]
    fn single_pair_without_value_or_key() {
        assert_eq!(compact("[a: ]"), "S(I(M(E(a : _))))");
        assert_eq!(compact("[a: , b]"), "S(I(M(E(a : _))) I(b))");
        assert_eq!(compact("[: a]"), "S(I(M(E(_ : a))))");
        assert_eq!(compact("[:]"), "S(I(M(E(_ : _))))");
        assert_eq!(compact("[: , a]"), "S(I(M(E(_ : _))) I(a))");
    }

    #[test]
    fn single_pair_with_explicit_key() {
        assert_eq!(compact("[? a : b]"), "S(I(M(E(? a : b))))");
        assert_eq!(compact("[? a]"), "S(I(M(E(? a))))");
        assert_eq!(compact("[? ]"), "S(I(M(E(? _))))");
        assert_eq!(compact("[? : b]"), "S(I(M(E(? _ : b))))");
        assert_eq!(compact("[? a\n: b]"), "S(I(M(E(? a : b))))");
    }

    #[test]
    fn single_pair_with_json_like_keys() {
        assert_eq!(compact("[\"a\": b]"), "S(I(M(E(\"a\" : b))))");
        assert_eq!(compact("[\"a\":b]"), "S(I(M(E(\"a\" : b))))");
        assert_eq!(compact("['a':'b']"), "S(I(M(E('a' : 'b'))))");
        assert_eq!(compact("[\"a\" : b]"), "S(I(M(E(\"a\" : b))))");
    }

    #[test]
    fn single_pair_with_collection_keys() {
        assert_eq!(compact("[[a]: b]"), "S(I(M(E(S(I(a)) : b))))");
        assert_eq!(compact("[{a: b}: c]"), "S(I(M(E(M(E(a : b)) : c))))");
        assert_eq!(compact("[[a]:b]"), "S(I(M(E(S(I(a)) : b))))");
        assert_eq!(compact("[[a] : b]"), "S(I(M(E(S(I(a)) : b))))");
    }

    #[test]
    fn single_pair_with_properties() {
        assert_eq!(compact("[&x a: b]"), "S(I(M(E(P<&x> a : b))))");
        assert_eq!(compact("[!!str a: b]"), "S(I(M(E(P<!!str> a : b))))");
        assert_eq!(compact("[&x !t a: b]"), "S(I(M(E(P<&x !t> a : b))))");
        assert_eq!(compact("[a: &x b]"), "S(I(M(E(a : P<&x> b))))");
        assert_eq!(compact("[&x : b]"), "S(I(M(E(P<&x> _ : b))))");
    }

    #[test]
    fn single_pair_nesting() {
        assert_eq!(compact("[[a: b]]"), "S(I(S(I(M(E(a : b))))))");
        assert_eq!(compact("[a: [b: c]]"), "S(I(M(E(a : S(I(M(E(b : c))))))))");
        assert_eq!(compact("{a: [b: c]}"), "M(E(a : S(I(M(E(b : c))))))");
    }

    #[test]
    fn json_like_adjacent_values() {
        assert_eq!(compact("{\"a\":1}"), "M(E(\"a\" : 1))");
        assert_eq!(compact("{\"a\":[1]}"), "M(E(\"a\" : S(I(1))))");
        assert_eq!(compact("{'a':'b'}"), "M(E('a' : 'b'))");
        assert_eq!(compact("{[a]:b}"), "M(E(S(I(a)) : b))");
        assert_eq!(compact("{{a: b}:c}"), "M(E(M(E(a : b)) : c))");
        assert_eq!(compact("{\"a\":1,\"b\":2}"), "M(E(\"a\" : 1) E(\"b\" : 2))");
    }

    // ---- properties and documents ---------------------------------------

    #[test]
    fn properties_on_items_and_values() {
        assert_eq!(
            compact("[&a x, !t y, &b !u z]"),
            "S(I(P<&a> x) I(P<!t> y) I(P<&b !u> z))"
        );
        assert_eq!(compact("[&a ]"), "S(I(P<&a> _))");
        assert_eq!(compact("[&a , b]"), "S(I(P<&a> _) I(b))");
        assert_eq!(compact("{a: &x b}"), "M(E(a : P<&x> b))");
        assert_eq!(compact("{a: !!str }"), "M(E(a : P<!!str> _))");
    }

    #[test]
    fn properties_on_collections() {
        assert_eq!(compact("&a [b]"), "P<&a> S(I(b))");
        assert_eq!(compact("!!map {b: c}"), "P<!!map> M(E(b : c))");
        assert_eq!(compact("[&a [b]]"), "S(I(P<&a> S(I(b))))");
        assert_eq!(compact("{a: !t {}}"), "M(E(a : P<!t> M()))");
        assert_eq!(compact("[&a\n x]"), "S(I(P<&a> x))");
    }

    #[test]
    fn flow_collections_in_documents() {
        assert_eq!(compact("--- [a]\n"), "S(I(a))");
        assert_eq!(compact("--- {a: b}\n...\n"), "M(E(a : b))");
        assert_eq!(compact("[a]\n---\n{b: c}\n"), "S(I(a)) M(E(b : c))");
        assert_eq!(compact("[a]\n...\n[b]\n"), "S(I(a)) S(I(b))");
        assert_eq!(compact("%YAML 1.2\n---\n[a]\n"), "S(I(a))");
        assert_eq!(compact("# c\n[a] # d\n"), "S(I(a))");
    }

    #[test]
    fn content_after_a_flow_root_is_an_error() {
        assert_eq!(err("[a] b\n"), (SyntaxKind::TrailingContent, 1, 5));
        assert_eq!(err("[a]\n[b]\n"), (SyntaxKind::TrailingContent, 2, 1));
        assert_eq!(err("{a: b} {c: d}\n"), (SyntaxKind::TrailingContent, 1, 8));
        assert_eq!(err("[a]]\n"), (SyntaxKind::MismatchedBracket, 1, 4));
        assert_eq!(err("[a],\n"), (SyntaxKind::TrailingContent, 1, 4));
    }

    #[test]
    fn plain_scalars_with_colons_and_indicators() {
        assert_eq!(compact("[http://x.y/z, a:b]"), "S(I(http://x.y/z) I(a:b))");
        assert_eq!(compact("{a:b: c}"), "M(E(a:b : c))");
        assert_eq!(compact("{\"a:b\": c}"), "M(E(\"a:b\" : c))");
        assert_eq!(compact("[-x, ?y, :z]"), "S(I(-x) I(?y) I(:z))");
        assert_eq!(compact("[a#b, c #d\n]"), "S(I(a#b) I(c))");
    }

    #[test]
    fn comments_between_the_parts_of_an_entry() {
        assert_eq!(compact("{a # k\n: b # v\n}"), "M(E(a : b))");
        assert_eq!(compact("{? a # k\n # more\n : b}"), "M(E(? a : b))");
        assert_eq!(compact("[ # first\n a, # second\n]"), "S(I(a))");
    }

    #[test]
    fn scalar_size_limit_applies_inside_flow() {
        let limits = Limits::new().with_max_scalar_bytes(3);
        assert!(parse_stream("[abc, 'def']", &limits).is_ok());
        assert!(matches!(
            parse_err_with("[abcd]", &limits),
            YamlError::Limit {
                limit: LimitKind::ScalarBytes,
                ..
            }
        ));
    }

    #[test]
    fn documents_limit_counts_flow_documents() {
        let limits = Limits::new().with_max_documents(2);
        assert!(parse_stream("[a]\n---\n{b: c}\n", &limits).is_ok());
        assert!(matches!(
            parse_err_with("[a]\n---\n{b: c}\n---\n[d]\n", &limits),
            YamlError::Limit {
                limit: LimitKind::Documents,
                ..
            }
        ));
    }

    #[test]
    fn a_lone_closing_bracket_after_a_flow_root_is_mismatched() {
        assert_eq!(err("{a: b}}"), (SyntaxKind::MismatchedBracket, 1, 7));
        assert_eq!(err("[]]"), (SyntaxKind::MismatchedBracket, 1, 3));
    }

    #[test]
    fn parser_debug_never_shows_flow_text() {
        let text = "[sentinel-secret, {k: v}]";
        let mut parser = Parser::new(text, &Limits::new()).expect("parser");
        let _ = parser.parse_flow_collection();
        let rendered = format!("{parser:?}");
        assert!(!rendered.contains("sentinel"), "{rendered}");
    }

    // ---- trivia and layout -----------------------------------------------

    #[test]
    fn trivia_inside_a_sequence_belongs_to_the_sequence() {
        let cst = parse_ok("[ a , # c\n b ]");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[FlowSequence[FlowSequenceStart\"[\" Whitespace\" \" \
             Item[Scalar(Plain)[Plain\"a\"]] Whitespace\" \" FlowSeparator\",\" Whitespace\" \" \
             Comment\"# c\" LineBreak\"\\n\" Whitespace\" \" Item[Scalar(Plain)[Plain\"b\"]] \
             Whitespace\" \" FlowSequenceEnd\"]\"]]]"
        );
    }

    #[test]
    fn trivia_inside_an_entry_stays_between_its_tokens() {
        let cst = parse_ok("{ ? a : b }");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[FlowMapping[FlowMappingStart\"{\" Whitespace\" \" \
             Entry[KeyIndicator\"?\" Whitespace\" \" Scalar(Plain)[Plain\"a\"] Whitespace\" \" \
             ValueIndicator\":\" Whitespace\" \" Scalar(Plain)[Plain\"b\"]] Whitespace\" \" \
             FlowMappingEnd\"}\"]]]"
        );
    }

    #[test]
    fn empty_nodes_sit_before_the_trivia() {
        let cst = parse_ok("{a: , b}");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[FlowMapping[FlowMappingStart\"{\" \
             Entry[Scalar(Plain)[Plain\"a\"] ValueIndicator\":\" Scalar(Plain)[]] \
             Whitespace\" \" FlowSeparator\",\" Whitespace\" \" \
             Entry[Scalar(Plain)[Plain\"b\"]] FlowMappingEnd\"}\"]]]"
        );
    }

    #[test]
    fn multi_line_flow_collections() {
        assert_eq!(compact("[\n  a,\n  b,\n]\n"), "S(I(a) I(b))");
        assert_eq!(compact("{\n  a: 1,\n  b: 2\n}\n"), "M(E(a : 1) E(b : 2))");
        assert_eq!(compact("[a,\nb,\nc]\n"), "S(I(a) I(b) I(c))");
        assert_eq!(compact("[a, # one\n b # two\n]\n"), "S(I(a) I(b))");
        assert_eq!(compact("[\r\n a,\r\n b\r\n]\r\n"), "S(I(a) I(b))");
        assert_eq!(compact("[a,\rb]\r"), "S(I(a) I(b))");
    }

    #[test]
    fn multi_line_scalars_and_keys_in_flow() {
        assert_eq!(compact("[a\n b, c]"), "S(I(a\n b) I(c))");
        assert_eq!(compact("['a\n b', c]"), "S(I('a\n b') I(c))");
        // A mapping key may be followed by its `:` on a later line.
        assert_eq!(compact("{a\n: b}"), "M(E(a : b))");
        assert_eq!(compact("{? a\n: b}"), "M(E(? a : b))");
        assert_eq!(compact("{a:\n b}"), "M(E(a : b))");
    }

    #[test]
    fn tabs_are_separation() {
        assert_eq!(compact("[a,\tb]"), "S(I(a) I(b))");
        assert_eq!(compact("[\ta,\n\tb]"), "S(I(a) I(b))");
        assert_eq!(compact("{a:\tb}"), "M(E(a : b))");
    }

    #[test]
    fn byte_order_mark_and_unicode() {
        assert_eq!(compact("\u{feff}[a]"), "S(I(a))");
        assert_eq!(compact("[é, ü: ö]"), "S(I(é) I(M(E(ü : ö))))");
        assert_eq!(err("[é, ü}"), (SyntaxKind::MismatchedBracket, 1, 6));
    }

    // ---- errors ----------------------------------------------------------

    #[test]
    fn unclosed_collections_point_at_their_bracket() {
        assert_eq!(err("["), (SyntaxKind::UnterminatedFlow, 1, 1));
        assert_eq!(err("[a, b"), (SyntaxKind::UnterminatedFlow, 1, 1));
        assert_eq!(err("{a: b"), (SyntaxKind::UnterminatedFlow, 1, 1));
        assert_eq!(err("[a, [b"), (SyntaxKind::UnterminatedFlow, 1, 5));
        assert_eq!(err("{a: [b, {c"), (SyntaxKind::UnterminatedFlow, 1, 9));
        assert_eq!(err("[a,\n b,\n"), (SyntaxKind::UnterminatedFlow, 1, 1));
        assert_eq!(err("[a: "), (SyntaxKind::UnterminatedFlow, 1, 1));
        assert_eq!(err("{? "), (SyntaxKind::UnterminatedFlow, 1, 1));
        assert_eq!(err("[[a]: "), (SyntaxKind::UnterminatedFlow, 1, 1));
    }

    #[test]
    fn document_markers_end_an_unclosed_collection() {
        assert_eq!(err("[a\n---\nb]\n"), (SyntaxKind::UnterminatedFlow, 1, 1));
        assert_eq!(err("{a: b\n...\n"), (SyntaxKind::UnterminatedFlow, 1, 1));
        assert_eq!(err("[a, [b\n---\n"), (SyntaxKind::UnterminatedFlow, 1, 5));
        assert_eq!(err("{a\n---\n}"), (SyntaxKind::UnterminatedFlow, 1, 1));
    }

    #[test]
    fn mismatched_brackets() {
        assert_eq!(err("[a}"), (SyntaxKind::MismatchedBracket, 1, 3));
        assert_eq!(err("{a]"), (SyntaxKind::MismatchedBracket, 1, 3));
        assert_eq!(err("[}"), (SyntaxKind::MismatchedBracket, 1, 2));
        assert_eq!(err("{]"), (SyntaxKind::MismatchedBracket, 1, 2));
        assert_eq!(err("[{a: b]}"), (SyntaxKind::MismatchedBracket, 1, 7));
        assert_eq!(err("{a: [b}}"), (SyntaxKind::MismatchedBracket, 1, 7));
        assert_eq!(err("[a: b}"), (SyntaxKind::MismatchedBracket, 1, 6));
        assert_eq!(err("]"), (SyntaxKind::MismatchedBracket, 1, 1));
        assert_eq!(err("}"), (SyntaxKind::MismatchedBracket, 1, 1));
    }

    #[test]
    fn misplaced_commas() {
        assert_eq!(err("[,]"), (SyntaxKind::UnexpectedToken, 1, 2));
        assert_eq!(err("{,}"), (SyntaxKind::UnexpectedToken, 1, 2));
        assert_eq!(err("[a,,b]"), (SyntaxKind::UnexpectedToken, 1, 4));
        assert_eq!(err("{a: b,,}"), (SyntaxKind::UnexpectedToken, 1, 7));
        assert_eq!(err("[ , a]"), (SyntaxKind::UnexpectedToken, 1, 3));
        assert_eq!(err("[a,\n,]"), (SyntaxKind::UnexpectedToken, 2, 1));
    }

    #[test]
    fn missing_commas() {
        assert_eq!(err("[\"a\" \"b\"]"), (SyntaxKind::UnexpectedToken, 1, 6));
        assert_eq!(err("['a' 'b']"), (SyntaxKind::UnexpectedToken, 1, 6));
        assert_eq!(err("[[a] [b]]"), (SyntaxKind::UnexpectedToken, 1, 6));
        assert_eq!(
            err("{\"a\": \"x\" \"b\": 2}"),
            (SyntaxKind::UnexpectedToken, 1, 11)
        );
        assert_eq!(err("[{a: 1} {b: 2}]"), (SyntaxKind::UnexpectedToken, 1, 9));
        assert_eq!(err("[*a *b]"), (SyntaxKind::UnexpectedToken, 1, 5));
    }

    #[test]
    fn extra_indicators_are_errors() {
        assert_eq!(err("{a: b: c}"), (SyntaxKind::UnexpectedToken, 1, 6));
        assert_eq!(err("[a: b: c]"), (SyntaxKind::UnexpectedToken, 1, 6));
        assert_eq!(err("{a: ? b}"), (SyntaxKind::UnexpectedToken, 1, 5));
        assert_eq!(err("{a: : b}"), (SyntaxKind::UnexpectedToken, 1, 5));
        assert_eq!(err("[- a]"), (SyntaxKind::UnexpectedToken, 1, 2));
        assert_eq!(err("[a: - b]"), (SyntaxKind::UnexpectedToken, 1, 5));
    }

    #[test]
    fn sequence_pair_keys_must_share_the_line_of_their_colon() {
        assert_eq!(err("[a\n: b]"), (SyntaxKind::ImplicitKeyMultiline, 2, 1));
        assert_eq!(
            err("[\"a\"\n: b]"),
            (SyntaxKind::ImplicitKeyMultiline, 2, 1)
        );
        assert_eq!(err("[[a]\n: b]"), (SyntaxKind::ImplicitKeyMultiline, 2, 1));
    }

    #[test]
    fn block_content_is_not_a_flow_node() {
        assert_eq!(err("[a, - b]").0, SyntaxKind::UnexpectedToken);
        assert!(parse_stream("[|\n a\n]", &Limits::new()).is_err());
    }

    #[test]
    fn errors_are_value_free() {
        for text in [
            "[sentinel, {sentinel: ",
            "[sentinel}",
            "{sentinel: x,, sentinel}",
            "[&sentinel *sentinel]",
            "[a: b: sentinel]",
            "[\"sentinel\" \"sentinel\"]",
            "[sentinel\n: x]",
        ] {
            let error = parse_err(text);
            let shown = format!("{error} {error:?}");
            assert!(!shown.contains("sentinel"), "{text:?}: {shown}");
        }
    }

    // ---- limits ----------------------------------------------------------

    fn nested(depth: usize) -> String {
        format!("{}{}", "[".repeat(depth), "]".repeat(depth))
    }

    #[test]
    fn depth_limit_is_the_bracket_count() {
        assert!(parse_stream(&nested(64), &Limits::new()).is_ok());
        match parse_err(&nested(65)) {
            YamlError::Limit { limit, at } => {
                assert_eq!(limit, LimitKind::Depth);
                assert_eq!((at.position.line, at.position.column), (1, 65));
            }
            other => panic!("unexpected {other}"),
        }
        let limits = Limits::new().with_max_depth(2);
        assert!(parse_stream("[[a]]", &limits).is_ok());
        assert!(matches!(
            parse_err_with("[[[a]]]", &limits),
            YamlError::Limit {
                limit: LimitKind::Depth,
                ..
            }
        ));
        assert!(parse_stream("{a: {b: c}}", &limits).is_ok());
        assert!(matches!(
            parse_err_with("{a: {b: {c: d}}}", &limits),
            YamlError::Limit {
                limit: LimitKind::Depth,
                ..
            }
        ));
    }

    #[test]
    fn a_single_pair_counts_as_a_collection_level() {
        let limits = Limits::new().with_max_depth(2);
        assert!(parse_stream("[a]", &limits).is_ok());
        assert!(parse_stream("[[a]]", &limits).is_ok());
        assert!(matches!(
            parse_err_with("[[a: b]]", &limits),
            YamlError::Limit {
                limit: LimitKind::Depth,
                ..
            }
        ));
        assert!(parse_stream("[a: b]", &limits).is_ok());
    }

    #[test]
    fn nesting_is_not_recursion() {
        let depth = 5_000;
        let limits = Limits::new().with_max_depth(depth);
        let text = format!("{}a{}", "[".repeat(depth), "]".repeat(depth));
        let cst = parse_stream(&text, &limits).expect("deeply nested");
        assert_eq!(cst.verify(), Ok(()));
        assert_eq!(cst.concat_tokens(), text);
        let text = format!("{}a{}", "{b: ".repeat(depth), "}".repeat(depth));
        let cst = parse_stream(&text, &limits).expect("deeply nested mapping");
        assert_eq!(cst.verify(), Ok(()));
    }

    #[test]
    fn unclosed_deep_nesting_names_the_innermost_bracket() {
        let depth = 1000;
        let limits = Limits::new().with_max_depth(depth);
        let text = "[".repeat(depth);
        match parse_err_with(&text, &limits) {
            YamlError::Syntax { kind, at } => {
                assert_eq!(kind, SyntaxKind::UnterminatedFlow);
                assert_eq!(at.position.column, depth);
            }
            other => panic!("unexpected {other}"),
        }
    }

    #[test]
    fn anchors_in_flow_count_against_the_limit() {
        let limits = Limits::new().with_max_anchors(2);
        assert!(parse_stream("[&a x, &b y]", &limits).is_ok());
        match parse_err_with("[&a x, &b y, &c z]", &limits) {
            YamlError::Limit { limit, at } => {
                assert_eq!(limit, LimitKind::Anchors);
                assert_eq!(at.position.column, 14);
            }
            other => panic!("unexpected {other}"),
        }
    }

    #[test]
    fn many_entries_keep_identity() {
        let mut text = String::from("[");
        for index in 0..10_000 {
            text.push_str(&format!("k{index}: v{index}, "));
        }
        text.push(']');
        let cst = parse_ok(&text);
        let items = cst.root().map_or(0, |root| {
            root.descendant_nodes()
                .filter(|node| node.kind() == NodeKind::Item)
                .count()
        });
        assert_eq!(items, 10_000);
    }

    // ---- indentation -----------------------------------------------------

    fn floor_of(text: &str) -> Option<usize> {
        let at = text.rfind(['[', '{']).expect("bracket");
        let parser = Parser::new(text, &Limits::new()).expect("parser");
        parser.flow_floor(at)
    }

    #[test]
    fn floor_comes_from_the_line_of_the_bracket() {
        assert_eq!(floor_of("[a]"), None);
        assert_eq!(floor_of("--- [a]"), None);
        assert_eq!(floor_of("key: [a]"), Some(1));
        assert_eq!(floor_of("  key: [a]"), Some(3));
        assert_eq!(floor_of("- [a]"), Some(1));
        assert_eq!(floor_of("  - [a]"), Some(3));
        assert_eq!(floor_of("- - [a]"), Some(3));
        assert_eq!(floor_of("- key: [a]"), Some(3));
        assert_eq!(floor_of("? [a]"), Some(1));
        assert_eq!(floor_of("? k: [a]"), Some(3));
        assert_eq!(floor_of("a:\n  b: [c]"), Some(3));
        assert_eq!(floor_of("a:\n  [c]"), None);
        assert_eq!(floor_of("- &x [a]"), Some(1));
        assert_eq!(floor_of("- !!seq [a]"), Some(1));
        assert_eq!(floor_of("k: !!seq [a]"), Some(1));
        assert_eq!(floor_of("\"a: b\": [c]"), Some(1));
        assert_eq!(floor_of(": [a]"), Some(1));
        assert_eq!(floor_of("\u{feff}k: [a]"), Some(1));
    }

    /// Runs the indentation check over the whole of `text`.
    fn indent(text: &str, floor: usize) -> Result<(), (SyntaxKind, usize, usize)> {
        let parser = Parser::new(text, &Limits::new()).expect("parser");
        match parser.check_flow_indent(0, text.len(), floor) {
            Ok(()) => Ok(()),
            Err(YamlError::Syntax { kind, at }) => {
                Err((kind, at.position.line, at.position.column))
            }
            Err(other) => panic!("unexpected {other}"),
        }
    }

    #[test]
    fn indentation_check_of_content_lines() {
        assert_eq!(indent("[a,\n b]", 1), Ok(()));
        assert_eq!(indent("[a,\n  b]", 1), Ok(()));
        assert_eq!(
            indent("[a,\nb]", 1),
            Err((SyntaxKind::BadIndentation, 2, 1))
        );
        assert_eq!(
            indent("[a,\n b,\nc]", 1),
            Err((SyntaxKind::BadIndentation, 3, 1))
        );
        assert_eq!(indent("[a,\nb]", 0), Ok(()));
        assert_eq!(
            indent("[a,\n b\n]", 1),
            Err((SyntaxKind::BadIndentation, 3, 1))
        );
        assert_eq!(
            indent("[a,\r\nb]", 1),
            Err((SyntaxKind::BadIndentation, 2, 1))
        );
        assert_eq!(
            indent("[a,\rb]", 1),
            Err((SyntaxKind::BadIndentation, 2, 1))
        );
    }

    #[test]
    fn indentation_check_ignores_blank_and_comment_lines() {
        assert_eq!(indent("[a,\n\n b]", 1), Ok(()));
        assert_eq!(indent("[a,\n# c\n b]", 1), Ok(()));
        assert_eq!(indent("[a,\n  \n b]", 1), Ok(()));
        assert_eq!(indent("[a,\n \t\n b]", 1), Ok(()));
    }

    #[test]
    fn indentation_check_rejects_tabs_as_indentation() {
        assert_eq!(
            indent("[a,\n\tb]", 1),
            Err((SyntaxKind::TabIndentation, 2, 1))
        );
        assert_eq!(
            indent("[a,\n \tb]", 2),
            Err((SyntaxKind::TabIndentation, 2, 2))
        );
        assert_eq!(indent("[a,\n  \tb]", 2), Ok(()));
    }

    #[test]
    fn indentation_check_stops_at_the_end_offset() {
        let parser = Parser::new("[a]\nb", &Limits::new()).expect("parser");
        assert_eq!(parser.check_flow_indent(0, 3, 1), Ok(()));
    }

    // ---- generated inputs --------------------------------------------------

    /// SplitMix64, fixed seed.
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn below(&mut self, bound: u64) -> u64 {
            self.next() % bound
        }
    }

    /// A random well-formed flow node of at most `depth` levels.
    fn generate(rng: &mut Rng, depth: u32, out: &mut String) {
        let scalars = ["a", "b c", "1", "'q'", "\"d\"", "*x", "&y z", "!!str w", ""];
        let choice = if depth == 0 { 0 } else { rng.below(4) };
        match choice {
            0 => {
                let scalar = scalars
                    .get(usize::try_from(rng.below(9)).unwrap_or(0))
                    .copied()
                    .unwrap_or("a");
                out.push_str(scalar);
            }
            1 => {
                out.push('[');
                for index in 0..rng.below(4) {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    if rng.below(3) == 0 {
                        out.push_str("k: ");
                    }
                    generate(rng, depth - 1, out);
                }
                out.push(']');
            }
            _ => {
                out.push('{');
                for index in 0..rng.below(4) {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    out.push_str("k: ");
                    generate(rng, depth - 1, out);
                }
                out.push('}');
            }
        }
    }

    #[test]
    fn generated_documents_parse_and_keep_identity() {
        let mut rng = Rng(0x00C0_FFEE);
        let mut parsed = 0;
        for _ in 0..2000 {
            let mut text = String::new();
            generate(&mut rng, 4, &mut text);
            text.push('\n');
            if let Ok(cst) = parse_stream(&text, &Limits::new()) {
                parsed += 1;
                assert_eq!(cst.verify(), Ok(()), "{text:?}");
                assert_eq!(cst.concat_tokens(), text, "{text:?}");
            }
        }
        assert!(parsed > 1500, "only {parsed} of 2000 parsed");
    }

    #[test]
    fn mutated_flow_text_never_panics() {
        let alphabet = [
            "[", "]", "{", "}", ",", ":", "? ", ": ", " ", "\n", "a", "'", "\"", "&x ", "*x",
            "!t ", "#", "- ", "---\n", "\t",
        ];
        let mut rng = Rng(0xFEED_FACE);
        for _ in 0..4000 {
            let mut text = String::new();
            for _ in 0..rng.below(14) {
                let index = usize::try_from(rng.below(20)).unwrap_or(0);
                text.push_str(alphabet.get(index).copied().unwrap_or(""));
            }
            if let Ok(cst) = parse_stream(&text, &Limits::new()) {
                assert_eq!(cst.verify(), Ok(()), "{text:?}");
                assert_eq!(cst.concat_tokens(), text, "{text:?}");
            }
        }
    }

    // ---- vendored cases --------------------------------------------------

    /// Every vendored case whose document is a flow collection and that holds
    /// no block construct either parses with a consistent tree or, when the
    /// case is marked invalid, fails.
    #[test]
    fn vendored_flow_cases() {
        fn visit(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            let mut paths: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
            paths.sort();
            for path in paths {
                if path.is_dir() {
                    visit(&path, found);
                } else if path.file_name().is_some_and(|name| name == "in.yaml") {
                    found.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("data")
            .join("yaml")
            .join("yaml-test-suite");
        let mut inputs = Vec::new();
        visit(&root, &mut inputs);
        let (mut valid, mut invalid) = (0, 0);
        for path in inputs {
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let first = text
                .lines()
                .map(str::trim_start)
                .find(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("---"))
                .unwrap_or("");
            let flow_only = text.lines().all(|line| {
                let line = line.trim_start();
                !(line.starts_with("- ") || line == "-" || line.starts_with("? "))
            });
            if !(first.starts_with('[') || first.starts_with('{')) || !flow_only {
                continue;
            }
            let expect_error = path.with_file_name("error").exists();
            match (parse_stream(&text, &Limits::new()), expect_error) {
                (Ok(cst), false) => {
                    valid += 1;
                    assert_eq!(cst.verify(), Ok(()), "{}", path.display());
                    assert_eq!(cst.concat_tokens(), text, "{}", path.display());
                }
                // Block content inside the flow case (the block driver is a
                // separate item), and a tab before a top-level flow
                // collection, which the scanner rejects as indentation.
                (
                    Err(YamlError::Syntax {
                        kind: SyntaxKind::Unsupported | SyntaxKind::TabIndentation,
                        ..
                    }),
                    _,
                )
                | (Ok(_), true) => {}
                (Err(_), true) => invalid += 1,
                (Err(error), false) => panic!("{}: {error}", path.display()),
            }
        }
        assert!(valid > 5, "too few valid flow cases: {valid}");
        assert!(invalid > 0, "no invalid flow case rejected");
    }
}
