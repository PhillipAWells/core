//! Parser: scanner tokens to the lossless CST.
//!
//! The parser pulls tokens from the [`Scanner`] and drives a [`TreeBuilder`],
//! so the CST is the single product of a parse. It owns the stream and
//! document structure (markers, directives, the root node), node properties,
//! aliases and scalar nodes; block and flow collections are filled in by
//! `block.rs` and `flow.rs`. The first error wins: there is no recovery.
//!
//! Trivia (whitespace, line breaks, comments, the byte order mark) is held back
//! and appended to the CST just before the next token that is part of the
//! syntax, or when a node starts, so a node never begins or ends with trivia
//! and the trivia between two nodes belongs to their common parent. The
//! contract is in `docs/spec-parser.md`.

mod block;
mod flow;
mod node;

use crate::yaml::cst::{Cst, NodeKind, TokenKind as CstToken, TreeBuilder};
use crate::yaml::error::{LimitKind, SyntaxKind, YamlError};
use crate::yaml::limits::Limits;
use crate::yaml::scanner::Scanner;
use crate::yaml::scanner::token::{Token, TokenKind as ScanToken};
use crate::yaml::span::{LineIndex, Location, Span};

/// Parses `text` into a [`Cst`] that owns a copy of it.
///
/// This is the syntax layer only: aliases are not resolved, tags are not
/// interpreted and duplicate keys are not looked for.
///
/// # Errors
///
/// The first syntax or limit error of the text, located at the offending
/// token.
pub(crate) fn parse_stream(text: &str, limits: &Limits) -> Result<Cst, YamlError> {
    let mut parser = Parser::new(text, limits)?;
    parser.parse_stream()?;
    parser.builder.finish()
}

/// The parser state: the token source, the tree under construction and the
/// bookkeeping of the document being parsed.
pub(crate) struct Parser<'a> {
    text: &'a str,
    scanner: Scanner<'a>,
    builder: TreeBuilder,
    limits: Limits,
    /// The next token that is part of the syntax, scanned but not consumed.
    ahead: Option<Token>,
    /// Trivia scanned before `ahead`, not yet appended to the tree.
    trivia: Vec<Token>,
    /// Documents started so far.
    documents: usize,
    /// A `%YAML` directive was seen in the current document.
    saw_yaml: bool,
    /// The tag handles the current document's `%TAG` directives define.
    handles: Vec<String>,
    /// Anchors seen in the current document.
    anchors: usize,
    /// End offset of the `---` of the current document until its root node has
    /// started; a block collection may not start on the same line.
    marker_end: Option<usize>,
}

/// Prints counts only, never the input text.
impl std::fmt::Debug for Parser<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Parser")
            .field("len", &self.text.len())
            .field("documents", &self.documents)
            .field("pending_trivia", &self.trivia.len())
            .field("builder", &self.builder)
            .finish_non_exhaustive()
    }
}

/// Maps a scanner token kind to the CST token kind it becomes, or `None` for
/// the kinds that have no single CST token: the end of the stream, the
/// synthesised structure tokens and the block scalars (which are split).
const fn cst_kind(kind: ScanToken) -> Option<CstToken> {
    Some(match kind {
        ScanToken::Bom => CstToken::ByteOrderMark,
        ScanToken::Whitespace => CstToken::Whitespace,
        ScanToken::LineBreak => CstToken::LineBreak,
        ScanToken::Comment => CstToken::Comment,
        ScanToken::DocumentStart => CstToken::DocumentStart,
        ScanToken::DocumentEnd => CstToken::DocumentEnd,
        ScanToken::Directive => CstToken::Directive,
        ScanToken::BlockEntry => CstToken::BlockEntry,
        ScanToken::Key => CstToken::KeyIndicator,
        ScanToken::Value => CstToken::ValueIndicator,
        ScanToken::FlowSequenceStart => CstToken::FlowSequenceStart,
        ScanToken::FlowSequenceEnd => CstToken::FlowSequenceEnd,
        ScanToken::FlowMappingStart => CstToken::FlowMappingStart,
        ScanToken::FlowMappingEnd => CstToken::FlowMappingEnd,
        ScanToken::FlowEntry => CstToken::FlowSeparator,
        ScanToken::Anchor => CstToken::Anchor,
        ScanToken::Alias => CstToken::Alias,
        ScanToken::Tag => CstToken::Tag,
        ScanToken::Plain => CstToken::Plain,
        ScanToken::SingleQuoted => CstToken::SingleQuoted,
        ScanToken::DoubleQuoted => CstToken::DoubleQuoted,
        ScanToken::StreamEnd
        | ScanToken::BlockSequenceStart
        | ScanToken::BlockMappingStart
        | ScanToken::BlockEnd
        | ScanToken::ImplicitKey
        | ScanToken::Literal
        | ScanToken::Folded => return None,
    })
}

impl<'a> Parser<'a> {
    /// Creates a parser over `text`.
    fn new(text: &'a str, limits: &Limits) -> Result<Self, YamlError> {
        let scanner = Scanner::new(text, limits)?;
        Ok(Self {
            text,
            scanner,
            builder: TreeBuilder::new(text.to_owned(), limits),
            limits: *limits,
            ahead: None,
            trivia: Vec::new(),
            documents: 0,
            saw_yaml: false,
            handles: Vec::new(),
            anchors: 0,
            marker_end: None,
        })
    }

    // ---- errors ----------------------------------------------------------

    /// The location of `span`; an empty span covers the character at its
    /// offset, as the scanner's errors do.
    fn locate(&self, span: Span) -> Location {
        let mut start = span.start.min(self.text.len());
        while !self.text.is_char_boundary(start) {
            start = start.saturating_sub(1);
        }
        let mut end = span.end.max(start).min(self.text.len());
        if end == start {
            let width = self
                .text
                .get(start..)
                .and_then(|rest| rest.chars().next())
                .map_or(0, char::len_utf8);
            end = start.saturating_add(width);
        }
        LineIndex::new(self.text).locate(self.text, Span::new(start, end))
    }

    /// A syntax error of `kind` at `span`.
    fn syntax_at(&self, kind: SyntaxKind, span: Span) -> YamlError {
        YamlError::Syntax {
            kind,
            at: self.locate(span),
        }
    }

    /// A limit error of `limit` at `span`.
    fn limit_at(&self, limit: LimitKind, span: Span) -> YamlError {
        YamlError::Limit {
            limit,
            at: self.locate(span),
        }
    }

    /// An internal-invariant error at the current tree position.
    fn internal(&self) -> YamlError {
        let cursor = self.builder.cursor();
        self.syntax_at(SyntaxKind::Internal, Span::new(cursor, cursor))
    }

    // ---- token access ----------------------------------------------------

    /// Scans up to the next token that is part of the syntax, collecting the
    /// trivia in front of it.
    fn fill(&mut self) -> Result<(), YamlError> {
        while self.ahead.is_none() {
            match self.scanner.next_token()? {
                Some(token) if token.kind.is_trivia() => self.trivia.push(token),
                Some(token) => self.ahead = Some(token),
                None => return Err(self.internal()),
            }
        }
        Ok(())
    }

    /// Returns the next token that is part of the syntax without consuming it.
    fn peek(&mut self) -> Result<Token, YamlError> {
        self.fill()?;
        self.ahead.ok_or_else(|| self.internal())
    }

    /// Returns `true` when a line break lies between the previous token and
    /// the next one. Call after [`Parser::peek`].
    fn break_before_next(&self) -> bool {
        self.trivia
            .iter()
            .any(|token| token.kind == ScanToken::LineBreak)
    }

    /// Appends the held-back trivia to the innermost open node.
    fn flush_trivia(&mut self) -> Result<(), YamlError> {
        let mut pending = std::mem::take(&mut self.trivia);
        for token in &pending {
            if let Some(kind) = cst_kind(token.kind) {
                self.builder.token(kind, token.span)?;
            }
        }
        pending.clear();
        self.trivia = pending;
        Ok(())
    }

    /// Consumes the next token. A token of the syntax is appended to the
    /// innermost open node after the held-back trivia; a synthesised token
    /// (and the end of the stream) leaves no trace in the tree.
    fn bump(&mut self) -> Result<Token, YamlError> {
        self.fill()?;
        let token = self.ahead.take().ok_or_else(|| self.internal())?;
        match token.kind {
            ScanToken::Literal | ScanToken::Folded => {
                self.flush_trivia()?;
                self.emit_block_scalar(token.span)?;
            }
            kind => {
                if let Some(cst) = cst_kind(kind) {
                    self.flush_trivia()?;
                    self.builder.token(cst, token.span)?;
                }
            }
        }
        Ok(token)
    }

    // ---- nodes -----------------------------------------------------------

    /// Starts a node of `kind` as the next child of the innermost open node,
    /// after the trivia that precedes it.
    fn open(&mut self, kind: NodeKind) -> Result<(), YamlError> {
        self.fill()?;
        self.flush_trivia()?;
        self.builder.start_node(kind)?;
        Ok(())
    }

    /// Closes the innermost open node.
    fn close(&mut self) -> Result<(), YamlError> {
        self.builder.finish_node()?;
        Ok(())
    }

    // ---- stream ----------------------------------------------------------

    /// Parses the whole stream: documents and stray end markers.
    fn parse_stream(&mut self) -> Result<(), YamlError> {
        self.builder.start_node(NodeKind::Stream)?;
        loop {
            let token = self.peek()?;
            match token.kind {
                ScanToken::StreamEnd => break,
                // A `...` with no open document belongs to the stream.
                ScanToken::DocumentEnd => {
                    self.bump()?;
                    self.after_end_marker()?;
                }
                _ => self.parse_document()?,
            }
        }
        self.flush_trivia()?;
        self.close()
    }

    /// Only comments may follow `...` on its line.
    fn after_end_marker(&mut self) -> Result<(), YamlError> {
        let next = self.peek()?;
        if next.kind != ScanToken::StreamEnd && !self.break_before_next() {
            return Err(self.syntax_at(SyntaxKind::TrailingContent, next.span));
        }
        Ok(())
    }

    /// Parses one document: directives, `---`, the root node and `...`.
    fn parse_document(&mut self) -> Result<(), YamlError> {
        let first = self.peek()?;
        if self.documents >= self.limits.max_documents() {
            return Err(self.limit_at(LimitKind::Documents, first.span));
        }
        self.documents = self.documents.saturating_add(1);
        self.saw_yaml = false;
        self.handles.clear();
        self.anchors = 0;
        self.open(NodeKind::Document)?;
        let mut directives = false;
        while self.peek()?.kind == ScanToken::Directive {
            self.parse_directive()?;
            directives = true;
        }
        let token = self.peek()?;
        if token.kind == ScanToken::DocumentStart {
            self.bump()?;
            self.marker_end = Some(token.span.end);
        } else if directives {
            return Err(self.syntax_at(SyntaxKind::UnexpectedToken, token.span));
        }
        self.parse_node()?;
        self.marker_end = None;
        let next = self.peek()?;
        match next.kind {
            ScanToken::StreamEnd | ScanToken::DocumentStart => {}
            ScanToken::DocumentEnd => {
                self.bump()?;
                self.after_end_marker()?;
            }
            ScanToken::FlowSequenceEnd | ScanToken::FlowMappingEnd => {
                return Err(self.syntax_at(SyntaxKind::MismatchedBracket, next.span));
            }
            // A directive needs `...` before it; anything else is content that
            // does not belong to the root node.
            ScanToken::Directive => {
                return Err(self.syntax_at(SyntaxKind::UnexpectedToken, next.span));
            }
            _ => return Err(self.syntax_at(SyntaxKind::TrailingContent, next.span)),
        }
        self.close()
    }

    /// Parses one directive line into a `Directive` node and applies it to the
    /// current document: `%YAML` is checked, `%TAG` defines a handle.
    fn parse_directive(&mut self) -> Result<(), YamlError> {
        self.open(NodeKind::Directive)?;
        let token = self.bump()?;
        self.close()?;
        let text = token.span.slice(self.text).ok_or_else(|| self.internal())?;
        let mut words = text.split([' ', '\t']).filter(|word| !word.is_empty());
        match words.next() {
            Some("%YAML") => {
                if self.saw_yaml {
                    return Err(self.syntax_at(SyntaxKind::DuplicateDirective, token.span));
                }
                self.saw_yaml = true;
                let major = words
                    .next()
                    .and_then(|version| version.split('.').next())
                    .and_then(|major| major.parse::<u64>().ok());
                if major != Some(1) {
                    return Err(self.syntax_at(SyntaxKind::UnsupportedVersion, token.span));
                }
            }
            Some("%TAG") => {
                let handle = words.next().unwrap_or("");
                if self.handles.len() >= self.limits.max_tag_directives() {
                    return Err(self.limit_at(LimitKind::TagDirectives, token.span));
                }
                if self.handles.iter().any(|known| known == handle) {
                    return Err(self.syntax_at(SyntaxKind::InvalidDirective, token.span));
                }
                self.handles.push(handle.to_owned());
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::cst::{Element, NodeRef};

    /// Renders the tree: nodes as `Kind[children]`, tokens as `Kind"text"`,
    /// trivia left out unless `trivia` is set.
    pub(super) fn render(cst: &Cst, trivia: bool) -> String {
        fn walk(node: NodeRef<'_>, trivia: bool, out: &mut String) {
            out.push_str(&format!("{:?}[", node.kind()));
            let mut first = true;
            for child in node.children() {
                match child {
                    Element::Node(inner) => {
                        if !first {
                            out.push(' ');
                        }
                        first = false;
                        walk(inner, trivia, out);
                    }
                    Element::Token(token) => {
                        if token.kind().is_trivia() && !trivia {
                            continue;
                        }
                        if !first {
                            out.push(' ');
                        }
                        first = false;
                        out.push_str(&format!("{:?}{:?}", token.kind(), token.text()));
                    }
                }
            }
            out.push(']');
        }
        let mut out = String::new();
        if let Some(root) = cst.root() {
            walk(root, trivia, &mut out);
        }
        out
    }

    /// Parses `text` with default limits and checks the tree invariants.
    pub(super) fn parse_ok(text: &str) -> Cst {
        let cst = match parse_stream(text, &Limits::new()) {
            Ok(cst) => cst,
            Err(error) => panic!("{text:?} failed: {error}"),
        };
        assert_eq!(cst.verify(), Ok(()), "verify of {text:?}");
        assert_eq!(cst.text(), text);
        assert_eq!(cst.concat_tokens(), text, "identity of {text:?}");
        cst
    }

    /// The significant structure of `text`.
    pub(super) fn sig(text: &str) -> String {
        render(&parse_ok(text), false)
    }

    pub(super) fn parse_err(text: &str) -> YamlError {
        parse_err_with(text, &Limits::new())
    }

    pub(super) fn parse_err_with(text: &str, limits: &Limits) -> YamlError {
        match parse_stream(text, limits) {
            Ok(_) => panic!("{text:?} parsed"),
            Err(error) => error,
        }
    }

    /// `(kind, line, column)` of a syntax error.
    pub(super) fn syntax(text: &str) -> (SyntaxKind, usize, usize) {
        match parse_err(text) {
            YamlError::Syntax { kind, at } => (kind, at.position.line, at.position.column),
            other => panic!("{text:?}: not a syntax error: {other}"),
        }
    }

    #[test]
    fn empty_stream_is_a_bare_stream_node() {
        assert_eq!(sig(""), "Stream[]");
        assert_eq!(parse_ok("").token_count(), 0);
    }

    #[test]
    fn comment_only_stream_has_no_document() {
        assert_eq!(sig("# nothing\n"), "Stream[]");
        assert_eq!(
            render(&parse_ok("# nothing\n"), true),
            "Stream[Comment\"# nothing\" LineBreak\"\\n\"]"
        );
        assert_eq!(sig("\n\n  \n# a\n# b"), "Stream[]");
    }

    #[test]
    fn implicit_scalar_document() {
        assert_eq!(
            sig("hello"),
            "Stream[Document[Scalar(Plain)[Plain\"hello\"]]]"
        );
        assert_eq!(
            sig("hello\n"),
            "Stream[Document[Scalar(Plain)[Plain\"hello\"]]]"
        );
    }

    #[test]
    fn trivia_before_and_after_a_node_belongs_to_the_parent() {
        let cst = parse_ok("# lead\nhello # tail\n");
        assert_eq!(
            render(&cst, true),
            "Stream[Comment\"# lead\" LineBreak\"\\n\" Document[Scalar(Plain)[Plain\"hello\"]] \
             Whitespace\" \" Comment\"# tail\" LineBreak\"\\n\"]"
        );
    }

    #[test]
    fn explicit_documents_and_markers() {
        assert_eq!(
            sig("--- a\n"),
            "Stream[Document[DocumentStart\"---\" Scalar(Plain)[Plain\"a\"]]]"
        );
        assert_eq!(
            sig("--- a\n...\n"),
            "Stream[Document[DocumentStart\"---\" Scalar(Plain)[Plain\"a\"] DocumentEnd\"...\"]]"
        );
        assert_eq!(
            sig("a\n...\n"),
            "Stream[Document[Scalar(Plain)[Plain\"a\"] DocumentEnd\"...\"]]"
        );
    }

    #[test]
    fn empty_documents_get_an_empty_root() {
        assert_eq!(
            sig("---\n"),
            "Stream[Document[DocumentStart\"---\" Scalar(Plain)[]]]"
        );
        assert_eq!(
            sig("---\n---\n"),
            "Stream[Document[DocumentStart\"---\" Scalar(Plain)[]] \
             Document[DocumentStart\"---\" Scalar(Plain)[]]]"
        );
        assert_eq!(
            sig("---\n...\n"),
            "Stream[Document[DocumentStart\"---\" Scalar(Plain)[] DocumentEnd\"...\"]]"
        );
        let cst = parse_ok("--- # c\n");
        let root = cst.root().expect("root");
        let doc = root.child_nodes().next().expect("document");
        let scalar = doc.child_nodes().next().expect("empty root");
        assert!(scalar.is_empty());
        assert_eq!(scalar.span().start, scalar.span().end);
        assert_eq!(scalar.span().start, 3);
    }

    #[test]
    fn multiple_documents() {
        assert_eq!(
            sig("a\n---\nb\n"),
            "Stream[Document[Scalar(Plain)[Plain\"a\"]] \
             Document[DocumentStart\"---\" Scalar(Plain)[Plain\"b\"]]]"
        );
        assert_eq!(
            sig("a\n...\nb\n"),
            "Stream[Document[Scalar(Plain)[Plain\"a\"] DocumentEnd\"...\"] \
             Document[Scalar(Plain)[Plain\"b\"]]]"
        );
        assert_eq!(
            sig("--- a\n... \n--- b\n...\n"),
            "Stream[Document[DocumentStart\"---\" Scalar(Plain)[Plain\"a\"] DocumentEnd\"...\"] \
             Document[DocumentStart\"---\" Scalar(Plain)[Plain\"b\"] DocumentEnd\"...\"]]"
        );
    }

    #[test]
    fn stray_end_markers_belong_to_the_stream() {
        assert_eq!(sig("...\n"), "Stream[DocumentEnd\"...\"]");
        assert_eq!(
            sig("a\n...\n...\n"),
            "Stream[Document[Scalar(Plain)[Plain\"a\"] DocumentEnd\"...\"] DocumentEnd\"...\"]"
        );
        assert_eq!(
            sig("...\n# c\n---\nx\n"),
            "Stream[DocumentEnd\"...\" Document[DocumentStart\"---\" Scalar(Plain)[Plain\"x\"]]]"
        );
    }

    #[test]
    fn comments_after_end_marker_start_no_document() {
        assert_eq!(
            sig("a\n...\n# only a comment\n"),
            "Stream[Document[Scalar(Plain)[Plain\"a\"] DocumentEnd\"...\"]]"
        );
        assert_eq!(
            sig("a\n... # same line\n"),
            "Stream[Document[Scalar(Plain)[Plain\"a\"] DocumentEnd\"...\"]]"
        );
    }

    #[test]
    fn content_after_end_marker_on_its_line_is_an_error() {
        assert_eq!(syntax("a\n... b\n"), (SyntaxKind::TrailingContent, 2, 5));
        assert_eq!(syntax("... b\n"), (SyntaxKind::TrailingContent, 1, 5));
    }

    #[test]
    fn directives_bind_to_their_document() {
        assert_eq!(
            sig("%YAML 1.2\n---\na\n"),
            "Stream[Document[Directive[Directive\"%YAML 1.2\"] DocumentStart\"---\" \
             Scalar(Plain)[Plain\"a\"]]]"
        );
        assert_eq!(
            sig("%FOO bar baz\n%TAG !e! tag:example.com,2000:\n---\n!e!x a\n"),
            "Stream[Document[Directive[Directive\"%FOO bar baz\"] \
             Directive[Directive\"%TAG !e! tag:example.com,2000:\"] DocumentStart\"---\" \
             Properties[Tag\"!e!x\"] Scalar(Plain)[Plain\"a\"]]]"
        );
        assert_eq!(
            sig("a\n...\n%YAML 1.2\n---\nb\n"),
            "Stream[Document[Scalar(Plain)[Plain\"a\"] DocumentEnd\"...\"] \
             Document[Directive[Directive\"%YAML 1.2\"] DocumentStart\"---\" \
             Scalar(Plain)[Plain\"b\"]]]"
        );
    }

    #[test]
    fn directive_comment_and_blank_lines_are_trivia_of_the_document() {
        let cst = parse_ok("%YAML 1.2 # v\n\n---\na\n");
        assert_eq!(
            render(&cst, true),
            "Stream[Document[Directive[Directive\"%YAML 1.2\"] Whitespace\" \" Comment\"# v\" \
             LineBreak\"\\n\" LineBreak\"\\n\" DocumentStart\"---\" LineBreak\"\\n\" \
             Scalar(Plain)[Plain\"a\"]] LineBreak\"\\n\"]"
        );
    }

    #[test]
    fn directive_errors() {
        assert_eq!(
            syntax("%YAML 1.2\na\n"),
            (SyntaxKind::UnexpectedToken, 2, 1)
        );
        assert_eq!(syntax("%YAML 1.2\n"), (SyntaxKind::UnexpectedToken, 2, 1));
        assert_eq!(
            syntax("%YAML 1.2\n%YAML 1.2\n---\n"),
            (SyntaxKind::DuplicateDirective, 2, 1)
        );
        assert_eq!(
            syntax("%YAML 2.0\n---\n"),
            (SyntaxKind::UnsupportedVersion, 1, 1)
        );
        assert_eq!(
            syntax("%YAML 0.9\n---\n"),
            (SyntaxKind::UnsupportedVersion, 1, 1)
        );
        assert_eq!(
            syntax("%YAML 99999999999999999999999.1\n---\n"),
            (SyntaxKind::UnsupportedVersion, 1, 1)
        );
        assert_eq!(
            syntax("%TAG !e! a:\n%TAG !e! b:\n---\n"),
            (SyntaxKind::InvalidDirective, 2, 1)
        );
        // A directive needs `...` before it when a document is open.
        assert_eq!(
            syntax("'a'\n%YAML 1.2\n---\nb\n"),
            (SyntaxKind::UnexpectedToken, 2, 1)
        );
        assert_eq!(
            syntax("--- 'a'\n%YAML 1.2\n---\nb\n"),
            (SyntaxKind::UnexpectedToken, 2, 1)
        );
    }

    #[test]
    fn minor_versions_are_accepted() {
        assert_eq!(
            sig("%YAML 1.1\n---\na\n"),
            "Stream[Document[Directive[Directive\"%YAML 1.1\"] DocumentStart\"---\" \
             Scalar(Plain)[Plain\"a\"]]]"
        );
        assert!(parse_stream("%YAML 1.9\n---\n", &Limits::new()).is_ok());
    }

    #[test]
    fn yaml_directive_repeats_in_another_document() {
        assert!(
            parse_stream(
                "%YAML 1.2\n---\na\n...\n%YAML 1.2\n---\nb\n",
                &Limits::new()
            )
            .is_ok()
        );
    }

    #[test]
    fn tag_directive_limit() {
        let limits = Limits::new().with_max_tag_directives(2);
        assert!(parse_stream("%TAG !a! x:\n%TAG !b! y:\n---\n", &limits).is_ok());
        match parse_err_with("%TAG !a! x:\n%TAG !b! y:\n%TAG !c! z:\n---\n", &limits) {
            YamlError::Limit { limit, at } => {
                assert_eq!(limit, LimitKind::TagDirectives);
                assert_eq!((at.position.line, at.position.column), (3, 1));
            }
            other => panic!("unexpected {other}"),
        }
        // The count is per document.
        assert!(
            parse_stream(
                "%TAG !a! x:\n%TAG !b! y:\n---\n...\n%TAG !a! x:\n%TAG !b! y:\n---\n",
                &limits
            )
            .is_ok()
        );
    }

    #[test]
    fn document_limit() {
        let limits = Limits::new().with_max_documents(2);
        assert!(parse_stream("--- a\n--- b\n", &limits).is_ok());
        match parse_err_with("--- a\n--- b\n--- c\n", &limits) {
            YamlError::Limit { limit, at } => {
                assert_eq!(limit, LimitKind::Documents);
                assert_eq!((at.position.line, at.position.column), (3, 1));
            }
            other => panic!("unexpected {other}"),
        }
        // Stray end markers and comments are not documents.
        assert!(parse_stream("...\n...\n# c\n--- a\n...\n--- b\n", &limits).is_ok());
        assert!(parse_stream("", &Limits::new().with_max_documents(0)).is_ok());
        assert!(matches!(
            parse_err_with("a", &Limits::new().with_max_documents(0)),
            YamlError::Limit {
                limit: LimitKind::Documents,
                ..
            }
        ));
    }

    #[test]
    fn content_after_the_root_is_an_error() {
        assert_eq!(syntax("\"a\" \"b\"\n"), (SyntaxKind::TrailingContent, 1, 5));
        assert_eq!(syntax("'a'\n'b'\n"), (SyntaxKind::TrailingContent, 2, 1));
        assert_eq!(syntax("]\n"), (SyntaxKind::MismatchedBracket, 1, 1));
        assert_eq!(syntax("}\n"), (SyntaxKind::MismatchedBracket, 1, 1));
        assert_eq!(syntax("--- 'a'\n,\n"), (SyntaxKind::TrailingContent, 2, 1));
    }

    #[test]
    fn collections_may_not_start_on_the_marker_line() {
        // A mapping is reported at its `:`, where the scanner opens it.
        assert_eq!(syntax("--- a: b\n"), (SyntaxKind::UnexpectedToken, 1, 6));
        assert_eq!(syntax("--- - a\n"), (SyntaxKind::UnexpectedToken, 1, 5));
        assert_eq!(syntax("--- &x a: b\n"), (SyntaxKind::UnexpectedToken, 1, 9));
        assert_eq!(
            syntax("--- !!map a: b\n"),
            (SyntaxKind::UnexpectedToken, 1, 12)
        );
        // A flow collection or a scalar may.
        assert!(parse_stream("--- {a: 1}\n", &Limits::new()).is_ok());
        assert!(parse_stream("--- |\n x\n", &Limits::new()).is_ok());
        // After a line break the collection is fine as far as this check goes.
        assert!(parse_stream("--- !!map\na: b\n", &Limits::new()).is_ok());
        assert!(parse_stream("--- # c\na: b\n", &Limits::new()).is_ok());
    }

    #[test]
    fn scanner_errors_pass_through_with_their_location() {
        assert_eq!(syntax("\"abc"), (SyntaxKind::UnterminatedQuoted, 1, 1));
        assert_eq!(syntax("a\0"), (SyntaxKind::ControlCharacter, 1, 2));
        assert!(matches!(
            parse_err_with("abcdef", &Limits::new().with_max_bytes(3)),
            YamlError::Limit {
                limit: LimitKind::Bytes,
                ..
            }
        ));
    }

    #[test]
    fn depth_errors_of_the_scanner_surface_before_the_stub() {
        let limits = Limits::new().with_max_depth(0);
        assert!(matches!(
            parse_err_with("[a]", &limits),
            YamlError::Limit {
                limit: LimitKind::Depth,
                ..
            }
        ));
    }

    #[test]
    fn byte_order_mark_and_line_endings_are_kept() {
        let cst = parse_ok("\u{feff}a\r\n");
        assert_eq!(
            render(&cst, true),
            "Stream[ByteOrderMark\"\\u{feff}\" Document[Scalar(Plain)[Plain\"a\"]] \
             LineBreak\"\\r\\n\"]"
        );
        assert_eq!(sig("--- a\r\n...\r\n"), sig("--- a\n...\n"));
        let cst = parse_ok("a\r...\r");
        assert_eq!(cst.token_count(), 4);
    }

    #[test]
    fn debug_never_shows_the_input() {
        let text = "sentinel-secret\n";
        let mut parser = Parser::new(text, &Limits::new()).expect("parser");
        let _ = parser.peek();
        let rendered = format!("{parser:?}");
        assert!(!rendered.contains("sentinel"), "{rendered}");
    }

    #[test]
    fn errors_are_value_free() {
        for text in [
            "%YAML 2.0 sentinel\n---\n",
            "sentinel\n... sentinel\n",
            "!sentinel!x a\n",
            "&sentinel *sentinel\n",
            "&sentinel &sentinel2 a\n",
            "--- sentinel: x\n",
        ] {
            let error = parse_err(text);
            let shown = format!("{error} {error:?}");
            assert!(!shown.contains("sentinel"), "{text:?}: {shown}");
        }
    }

    /// Every vendored case that parses keeps the tree invariants; none panics.
    #[test]
    fn vendored_inputs_that_parse_verify() {
        fn visit(dir: &std::path::Path, parsed: &mut usize, total: &mut usize) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
            paths.sort();
            for path in paths {
                if path.is_dir() {
                    visit(&path, parsed, total);
                } else if path.file_name().is_some_and(|name| name == "in.yaml") {
                    let Ok(bytes) = std::fs::read(&path) else {
                        continue;
                    };
                    let Ok(text) = String::from_utf8(bytes) else {
                        continue;
                    };
                    *total += 1;
                    if let Ok(cst) = parse_stream(&text, &Limits::new()) {
                        *parsed += 1;
                        assert_eq!(cst.verify(), Ok(()), "{}", path.display());
                        assert_eq!(cst.concat_tokens(), text, "{}", path.display());
                    }
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("data")
            .join("yaml")
            .join("yaml-test-suite");
        let (mut parsed, mut total) = (0, 0);
        visit(&root, &mut parsed, &mut total);
        assert!(total > 300, "suite not found: {total}");
        assert!(parsed > 0, "no vendored input parsed");
    }

    /// Pseudo-random inputs never panic and keep identity on success.
    #[test]
    fn random_inputs_never_panic_and_keep_identity() {
        let alphabet: [&str; 24] = [
            "a",
            "b",
            " ",
            "\n",
            "\r\n",
            "---",
            "...",
            "&x ",
            "*x",
            "!t ",
            "!!str ",
            "# c",
            "%YAML 1.2",
            "%TAG !e! t:",
            "'q'",
            "\"d\"",
            "|",
            ">-",
            ": ",
            "- ",
            "? ",
            "[",
            "]",
            "\t",
        ];
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        for _ in 0..3000 {
            let mut text = String::new();
            let pieces = next() % 10;
            for _ in 0..pieces {
                let index = usize::try_from(next() % 24).unwrap_or(0);
                text.push_str(alphabet.get(index).copied().unwrap_or(""));
            }
            if let Ok(cst) = parse_stream(&text, &Limits::new()) {
                assert_eq!(cst.verify(), Ok(()), "{text:?}");
                assert_eq!(cst.concat_tokens(), text, "{text:?}");
            }
        }
    }
}
