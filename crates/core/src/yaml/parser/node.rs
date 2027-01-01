//! Parser: nodes. Properties, aliases, scalars and empty nodes.
//!
//! [`Parser::parse_node_head`] reads the properties of a node and then the
//! node itself, as far as it is not a collection: an alias, a scalar of any
//! style or an empty node is complete when it returns, and a collection is
//! only announced, so the block and flow drivers can nest collections with an
//! explicit stack instead of recursion.

use super::Parser;
use crate::yaml::cst::{NodeKind, ScalarStyle, TokenKind as CstToken};
use crate::yaml::error::{LimitKind, SyntaxKind, YamlError};
use crate::yaml::scanner::token::TokenKind as ScanToken;
use crate::yaml::span::Span;

/// What follows the properties of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Head {
    /// The node is complete: an alias, a scalar or an empty node.
    Done,
    /// A block collection starts at the next token (`BlockSequenceStart` or
    /// `BlockMappingStart`); nothing of it is consumed or opened yet.
    BlockCollection,
    /// A flow collection starts at the next token (`[` or `{`); nothing of it
    /// is consumed or opened yet.
    FlowCollection,
}

impl Parser<'_> {
    /// Parses a complete node, collections included, through the block and
    /// flow entry points.
    pub(super) fn parse_node(&mut self) -> Result<(), YamlError> {
        match self.parse_node_head()? {
            Head::Done => Ok(()),
            Head::BlockCollection => self.parse_block_collection(),
            Head::FlowCollection => self.parse_flow_collection(),
        }
    }

    /// Parses the properties of a node and the node when it is not a
    /// collection.
    ///
    /// The properties become a `Properties` node in front of the node, as a
    /// sibling. An alias, a scalar (`Scalar(style)`) or an empty scalar
    /// (`Scalar(Plain)` with no token, placed where the node would be) is
    /// complete on return. A collection is reported as [`Head`] and left to
    /// the caller, with the properties already in the tree.
    ///
    /// The node that follows may be absent: when the next token cannot start
    /// a node (an indicator, a closing bracket, a marker, the end of the
    /// stream), an empty node stands in and the caller decides whether the
    /// token is acceptable there.
    pub(super) fn parse_node_head(&mut self) -> Result<Head, YamlError> {
        let marker_end = self.marker_end.take();
        let had_properties = self.parse_properties()?;
        let token = self.peek()?;
        let style = match token.kind {
            ScanToken::Plain => ScalarStyle::Plain,
            ScanToken::SingleQuoted => ScalarStyle::SingleQuoted,
            ScanToken::DoubleQuoted => ScalarStyle::DoubleQuoted,
            ScanToken::Literal => ScalarStyle::Literal,
            ScanToken::Folded => ScalarStyle::Folded,
            ScanToken::Alias => {
                if had_properties {
                    return Err(self.syntax_at(SyntaxKind::PropertiesOnAlias, token.span));
                }
                self.open(NodeKind::Alias)?;
                self.bump()?;
                self.close()?;
                return Ok(Head::Done);
            }
            ScanToken::BlockSequenceStart | ScanToken::BlockMappingStart => {
                // A block collection starts on a line of its own: not on the
                // line of the `---` that opens its document.
                if let Some(end) = marker_end {
                    let gap = self.text.get(end..token.span.start).unwrap_or("");
                    if !gap.contains(['\n', '\r']) {
                        return Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span));
                    }
                }
                return Ok(Head::BlockCollection);
            }
            ScanToken::FlowSequenceStart | ScanToken::FlowMappingStart => {
                return Ok(Head::FlowCollection);
            }
            _ => {
                self.empty_scalar()?;
                return Ok(Head::Done);
            }
        };
        self.open(NodeKind::Scalar(style))?;
        self.bump()?;
        self.close()?;
        Ok(Head::Done)
    }

    /// Appends an empty plain scalar at the current position, before any
    /// held-back trivia.
    pub(super) fn empty_scalar(&mut self) -> Result<(), YamlError> {
        self.builder
            .start_node(NodeKind::Scalar(ScalarStyle::Plain))?;
        self.close()
    }

    /// Parses the anchor and the tag in front of a node, in either order, into
    /// one `Properties` node. Returns whether there were any.
    pub(super) fn parse_properties(&mut self) -> Result<bool, YamlError> {
        let first = self.peek()?;
        if !matches!(first.kind, ScanToken::Anchor | ScanToken::Tag) {
            return Ok(false);
        }
        self.open(NodeKind::Properties)?;
        let (mut anchor, mut tag) = (false, false);
        loop {
            let token = self.peek()?;
            match token.kind {
                ScanToken::Anchor => {
                    if anchor {
                        return Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span));
                    }
                    anchor = true;
                    self.anchors = self.anchors.saturating_add(1);
                    if self.anchors > self.limits.max_anchors() {
                        return Err(self.limit_at(LimitKind::Anchors, token.span));
                    }
                }
                ScanToken::Tag => {
                    if tag {
                        return Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span));
                    }
                    tag = true;
                    self.check_tag_handle(token.span)?;
                }
                _ => break,
            }
            self.bump()?;
        }
        self.close()?;
        Ok(true)
    }

    /// A tag that names a handle (`!name!suffix`) needs a `%TAG` directive of
    /// the current document for it; `!`, `!!` and verbatim tags need none.
    fn check_tag_handle(&self, span: Span) -> Result<(), YamlError> {
        let text = span.slice(self.text).ok_or_else(|| self.internal())?;
        let Some(rest) = text.strip_prefix('!') else {
            return Ok(());
        };
        if rest.starts_with(['<', '!']) {
            return Ok(());
        }
        let Some(position) = rest.find('!') else {
            return Ok(());
        };
        let handle = position
            .checked_add(2)
            .and_then(|end| text.get(..end))
            .ok_or_else(|| self.internal())?;
        if self.handles.iter().any(|known| known == handle) {
            Ok(())
        } else {
            Err(self.syntax_at(SyntaxKind::UndefinedTagHandle, span))
        }
    }

    /// Appends the tokens of a block scalar: the header (indicator and
    /// chomping and indentation indicators), the blanks, comment and line
    /// break that end the header line, and the content lines.
    ///
    /// The scanner reports the whole scalar as one token; the CST splits it so
    /// that the header comment is a comment like any other.
    pub(super) fn emit_block_scalar(&mut self, span: Span) -> Result<(), YamlError> {
        let text = span.slice(self.text).ok_or_else(|| self.internal())?;
        let bytes = text.as_bytes();
        let at = |index: usize| bytes.get(index).copied();
        let next = |index: usize| index.saturating_add(1);
        // `|` or `>`, then the indicators.
        let mut end = 1;
        while matches!(at(end), Some(b'+' | b'-' | b'0'..=b'9')) {
            end = next(end);
        }
        self.push_piece(CstToken::BlockScalarHeader, span.start, 0, end)?;
        let mut start = end;
        while matches!(at(end), Some(b' ' | b'\t')) {
            end = next(end);
        }
        self.push_piece(CstToken::Whitespace, span.start, start, end)?;
        start = end;
        if at(end) == Some(b'#') {
            while !matches!(at(end), None | Some(b'\n' | b'\r')) {
                end = next(end);
            }
            self.push_piece(CstToken::Comment, span.start, start, end)?;
        }
        start = end;
        match at(end) {
            Some(b'\r') if at(next(end)) == Some(b'\n') => end = end.saturating_add(2),
            Some(b'\n' | b'\r') => end = next(end),
            _ => {}
        }
        self.push_piece(CstToken::LineBreak, span.start, start, end)?;
        self.push_piece(CstToken::BlockScalarContent, span.start, end, text.len())
    }

    /// Appends a token of `kind` covering the bytes `from..to` of the scalar
    /// that starts at `base`, unless it is empty.
    fn push_piece(
        &mut self,
        kind: CstToken,
        base: usize,
        from: usize,
        to: usize,
    ) -> Result<(), YamlError> {
        if to <= from {
            return Ok(());
        }
        let span = Span::new(base.saturating_add(from), base.saturating_add(to));
        self.builder.token(kind, span)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::parse_stream;
    use super::super::tests::{parse_err_with, parse_ok, render, sig, syntax};
    use super::NodeKind;
    use crate::yaml::error::{LimitKind, SyntaxKind, YamlError};
    use crate::yaml::limits::Limits;

    fn doc(inner: &str) -> String {
        format!("Stream[Document[{inner}]]")
    }

    #[test]
    fn scalar_styles_each_make_a_scalar_node() {
        assert_eq!(sig("a"), doc("Scalar(Plain)[Plain\"a\"]"));
        assert_eq!(sig("'a'"), doc("Scalar(SingleQuoted)[SingleQuoted\"'a'\"]"));
        assert_eq!(
            sig("\"a\""),
            doc("Scalar(DoubleQuoted)[DoubleQuoted\"\\\"a\\\"\"]")
        );
        assert_eq!(
            sig("|\n a\n"),
            doc("Scalar(Literal)[BlockScalarHeader\"|\" BlockScalarContent\" a\\n\"]")
        );
        assert_eq!(
            sig(">\n a\n"),
            doc("Scalar(Folded)[BlockScalarHeader\">\" BlockScalarContent\" a\\n\"]")
        );
    }

    #[test]
    fn multi_line_scalars_are_one_token() {
        assert_eq!(
            sig("a\n b\n c\n"),
            doc("Scalar(Plain)[Plain\"a\\n b\\n c\"]")
        );
        assert_eq!(
            sig("'a\n b'\n"),
            doc("Scalar(SingleQuoted)[SingleQuoted\"'a\\n b'\"]")
        );
    }

    #[test]
    fn block_scalar_header_pieces() {
        let cst = parse_ok("|2-  # note\n   x\n");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[Scalar(Literal)[BlockScalarHeader\"|2-\" Whitespace\"  \" \
             Comment\"# note\" LineBreak\"\\n\" BlockScalarContent\"   x\\n\"]]]"
        );
        let cst = parse_ok(">+\r\n a\r\n\r\n");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[Scalar(Folded)[BlockScalarHeader\">+\" LineBreak\"\\r\\n\" \
             BlockScalarContent\" a\\r\\n\\r\\n\"]]]"
        );
        // The scalar node covers the whole scanner token.
        let cst = parse_ok("|\n a\n");
        let node = cst
            .root()
            .and_then(|root| {
                root.descendant_nodes()
                    .find(|node| matches!(node.kind(), NodeKind::Scalar(_)))
            })
            .expect("scalar");
        assert_eq!(node.text(), "|\n a\n");
    }

    #[test]
    fn block_scalar_without_body_or_line_break() {
        assert_eq!(sig("|"), doc("Scalar(Literal)[BlockScalarHeader\"|\"]"));
        assert_eq!(
            render(&parse_ok("|-\n"), true),
            "Stream[Document[Scalar(Literal)[BlockScalarHeader\"|-\" LineBreak\"\\n\"]]]"
        );
        assert_eq!(
            sig("--- >-\n"),
            doc("DocumentStart\"---\" Scalar(Folded)[BlockScalarHeader\">-\"]")
        );
        assert_eq!(
            render(&parse_ok("--- |  \n x"), true),
            "Stream[Document[DocumentStart\"---\" Whitespace\" \" \
             Scalar(Literal)[BlockScalarHeader\"|\" Whitespace\"  \" LineBreak\"\\n\" \
             BlockScalarContent\" x\"]]]"
        );
    }

    #[test]
    fn block_scalar_keeps_document_marker_lookalikes_as_content() {
        let cst = parse_ok("|\n --- not a marker\n ...\n# end\n");
        assert_eq!(cst.verify(), Ok(()));
    }

    #[test]
    fn block_scalar_in_a_multi_document_stream() {
        assert_eq!(
            sig("--- |\n a\n--- b\n"),
            "Stream[Document[DocumentStart\"---\" Scalar(Literal)[BlockScalarHeader\"|\" \
             BlockScalarContent\" a\\n\"]] Document[DocumentStart\"---\" Scalar(Plain)[Plain\"b\"]]]"
        );
    }

    #[test]
    fn alias_node() {
        assert_eq!(sig("*a"), doc("Alias[Alias\"*a\"]"));
        assert_eq!(
            sig("--- *a\n"),
            doc("DocumentStart\"---\" Alias[Alias\"*a\"]")
        );
    }

    #[test]
    fn properties_in_either_order() {
        assert_eq!(
            sig("&a !!str x"),
            doc("Properties[Anchor\"&a\" Tag\"!!str\"] Scalar(Plain)[Plain\"x\"]")
        );
        assert_eq!(
            sig("!!str &a x"),
            doc("Properties[Tag\"!!str\" Anchor\"&a\"] Scalar(Plain)[Plain\"x\"]")
        );
        assert_eq!(
            sig("&a x"),
            doc("Properties[Anchor\"&a\"] Scalar(Plain)[Plain\"x\"]")
        );
        assert_eq!(
            sig("!local x"),
            doc("Properties[Tag\"!local\"] Scalar(Plain)[Plain\"x\"]")
        );
    }

    #[test]
    fn properties_keep_their_whitespace_inside_the_properties_node() {
        let cst = parse_ok("&a   !t\tx");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[Properties[Anchor\"&a\" Whitespace\"   \" Tag\"!t\"] \
             Whitespace\"\\t\" Scalar(Plain)[Plain\"x\"]]]"
        );
    }

    #[test]
    fn properties_may_span_lines_and_carry_comments() {
        let cst = parse_ok("&a # c\n!t\nx\n");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[Properties[Anchor\"&a\" Whitespace\" \" Comment\"# c\" \
             LineBreak\"\\n\" Tag\"!t\"] LineBreak\"\\n\" Scalar(Plain)[Plain\"x\"]] \
             LineBreak\"\\n\"]"
        );
    }

    #[test]
    fn properties_without_a_node_get_an_empty_scalar() {
        assert_eq!(
            sig("!!str"),
            doc("Properties[Tag\"!!str\"] Scalar(Plain)[]")
        );
        assert_eq!(sig("&a\n"), doc("Properties[Anchor\"&a\"] Scalar(Plain)[]"));
        assert_eq!(
            sig("--- &a !!null\n...\n"),
            doc(
                "DocumentStart\"---\" Properties[Anchor\"&a\" Tag\"!!null\"] Scalar(Plain)[] \
                 DocumentEnd\"...\""
            )
        );
        assert_eq!(
            sig("!!str\n--- !!int\n"),
            "Stream[Document[Properties[Tag\"!!str\"] Scalar(Plain)[]] \
             Document[DocumentStart\"---\" Properties[Tag\"!!int\"] Scalar(Plain)[]]]"
        );
    }

    #[test]
    fn empty_scalar_precedes_the_trivia_after_the_properties() {
        let cst = parse_ok("!!str # c\n");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[Properties[Tag\"!!str\"] Scalar(Plain)[]] Whitespace\" \" \
             Comment\"# c\" LineBreak\"\\n\"]"
        );
    }

    #[test]
    fn verbatim_and_non_specific_tags() {
        assert_eq!(
            sig("!<tag:yaml.org,2002:str> x"),
            doc("Properties[Tag\"!<tag:yaml.org,2002:str>\"] Scalar(Plain)[Plain\"x\"]")
        );
        assert_eq!(
            sig("! x"),
            doc("Properties[Tag\"!\"] Scalar(Plain)[Plain\"x\"]")
        );
        assert_eq!(
            sig("!!str x"),
            doc("Properties[Tag\"!!str\"] Scalar(Plain)[Plain\"x\"]")
        );
    }

    #[test]
    fn reference_tag_is_a_plain_local_tag() {
        assert_eq!(
            sig("--- !reference\n"),
            doc("DocumentStart\"---\" Properties[Tag\"!reference\"] Scalar(Plain)[]")
        );
    }

    #[test]
    fn named_handles_need_a_directive_of_the_same_document() {
        assert_eq!(
            sig("%TAG !e! tag:e,2000:\n---\n!e!x y\n"),
            "Stream[Document[Directive[Directive\"%TAG !e! tag:e,2000:\"] DocumentStart\"---\" \
             Properties[Tag\"!e!x\"] Scalar(Plain)[Plain\"y\"]]]"
        );
        assert_eq!(syntax("!e!x y\n"), (SyntaxKind::UndefinedTagHandle, 1, 1));
        assert_eq!(
            syntax("--- &a !e!x y\n"),
            (SyntaxKind::UndefinedTagHandle, 1, 8)
        );
        // Defined in the first document only.
        assert_eq!(
            syntax("%TAG !e! tag:e,2000:\n---\n!e!x a\n...\n---\n!e!x b\n"),
            (SyntaxKind::UndefinedTagHandle, 6, 1)
        );
        // A different handle is not defined.
        assert_eq!(
            syntax("%TAG !e! tag:e,2000:\n---\n!f!x a\n"),
            (SyntaxKind::UndefinedTagHandle, 3, 1)
        );
    }

    #[test]
    fn default_handles_need_no_directive() {
        assert!(parse_stream("!!str a\n", &Limits::new()).is_ok());
        assert!(parse_stream("! a\n", &Limits::new()).is_ok());
        assert!(parse_stream("!local a\n", &Limits::new()).is_ok());
        assert!(parse_stream("!<!bang> a\n", &Limits::new()).is_ok());
    }

    #[test]
    fn redefined_primary_handle_is_accepted() {
        assert!(parse_stream("%TAG ! tag:p,2000:\n---\n!x a\n", &Limits::new()).is_ok());
        assert!(parse_stream("%TAG !! tag:s,2000:\n---\n!!x a\n", &Limits::new()).is_ok());
    }

    #[test]
    fn properties_on_an_alias_are_rejected() {
        assert_eq!(syntax("&a *b\n"), (SyntaxKind::PropertiesOnAlias, 1, 4));
        assert_eq!(syntax("!!str *b\n"), (SyntaxKind::PropertiesOnAlias, 1, 7));
        assert_eq!(
            syntax("--- !t &a *b\n"),
            (SyntaxKind::PropertiesOnAlias, 1, 11)
        );
    }

    #[test]
    fn duplicate_properties_are_rejected() {
        assert_eq!(syntax("&a &b x\n"), (SyntaxKind::UnexpectedToken, 1, 4));
        assert_eq!(syntax("!a !b x\n"), (SyntaxKind::UnexpectedToken, 1, 4));
        assert_eq!(syntax("&a !t &b x\n"), (SyntaxKind::UnexpectedToken, 1, 7));
        assert_eq!(syntax("!a &x !b x\n"), (SyntaxKind::UnexpectedToken, 1, 7));
    }

    #[test]
    fn anchor_limit_counts_per_document() {
        let limits = Limits::new().with_max_anchors(1);
        assert!(parse_stream("&a\n--- &b\n--- &c\n", &limits).is_ok());
        let zero = Limits::new().with_max_anchors(0);
        match parse_err_with("&a x\n", &zero) {
            YamlError::Limit { limit, at } => {
                assert_eq!(limit, LimitKind::Anchors);
                assert_eq!((at.position.line, at.position.column), (1, 1));
            }
            other => panic!("unexpected {other}"),
        }
        assert!(parse_stream("x\n", &zero).is_ok());
    }

    #[test]
    fn the_root_node_must_not_be_followed_by_content() {
        assert_eq!(syntax("&a 'x'\n'y'\n"), (SyntaxKind::TrailingContent, 2, 1));
        assert_eq!(syntax("*a\n*b\n"), (SyntaxKind::TrailingContent, 2, 1));
    }

    #[test]
    fn scalar_size_limit_comes_from_the_scanner() {
        let limits = Limits::new().with_max_scalar_bytes(3);
        assert!(parse_stream("abc\n", &limits).is_ok());
        assert!(matches!(
            parse_err_with("abcd\n", &limits),
            YamlError::Limit {
                limit: LimitKind::ScalarBytes,
                ..
            }
        ));
        assert!(matches!(
            parse_err_with("&abcd x\n", &limits),
            YamlError::Limit {
                limit: LimitKind::ScalarBytes,
                ..
            }
        ));
    }

    #[test]
    fn unicode_scalars_and_positions() {
        assert_eq!(sig("é"), doc("Scalar(Plain)[Plain\"é\"]"));
        assert_eq!(syntax("é\n... é\n"), (SyntaxKind::TrailingContent, 2, 5));
        assert_eq!(syntax("\"é").0, SyntaxKind::UnterminatedQuoted);
    }

    #[test]
    fn many_documents_parse_without_recursion() {
        let mut text = String::new();
        for _ in 0..5000 {
            text.push_str("--- a\n");
        }
        let cst = parse_ok(&text);
        assert!(cst.node_count() > 10_000);
        let err = parse_err_with(&text, &Limits::new().with_max_documents(4999));
        assert!(matches!(
            err,
            YamlError::Limit {
                limit: LimitKind::Documents,
                ..
            }
        ));
    }

    #[test]
    fn long_trivia_runs_are_held_back_and_flushed() {
        let mut text = String::from("# head\n");
        for _ in 0..2000 {
            text.push_str("  # c\n\n");
        }
        text.push_str("x\n");
        let cst = parse_ok(&text);
        assert_eq!(render(&cst, false), doc("Scalar(Plain)[Plain\"x\"]"));
    }

    #[test]
    fn properties_come_before_a_flow_collection() {
        assert_eq!(
            sig("&a [b]\n"),
            doc(
                "Properties[Anchor\"&a\"] FlowSequence[FlowSequenceStart\"[\" \
                 Item[Scalar(Plain)[Plain\"b\"]] FlowSequenceEnd\"]\"]"
            )
        );
    }
}
