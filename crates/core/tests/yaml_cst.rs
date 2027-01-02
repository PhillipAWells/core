//! Tests of the lossless CST: builder, invariants, navigation and comment
//! attachment over hand-built trees.
//!
//! The test uses internal items of the CST, which the crate does not export,
//! so it compiles the defining modules directly; module names match the
//! crate's so `crate::yaml::...` paths inside them resolve.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![allow(
    dead_code,
    reason = "compiles the CST modules by #[path] without the rest of the crate, so items only the parser or the views use look unused"
)]

mod yaml {
    #[path = "../../src/yaml/cst/mod.rs"]
    pub mod cst;
    #[path = "../../src/yaml/error.rs"]
    pub mod error;
    #[path = "../../src/yaml/limits.rs"]
    pub mod limits;
    #[path = "../../src/yaml/span.rs"]
    pub mod span;
}

use yaml::cst::{Cst, Element, NodeKind, ScalarStyle, TokenKind, TreeBuilder};
use yaml::error::{LimitKind, SyntaxKind, YamlError};
use yaml::limits::Limits;
use yaml::span::Span;

use TokenKind as T;

/// One step of a hand-built tree. Token steps name the exact text they cover.
enum Op {
    Open(NodeKind),
    Tok(TokenKind, &'static str),
    Close,
}
use Op::{Close, Open, Tok};

fn build(text: &str, ops: &[Op]) -> Cst {
    try_build(text, ops, &Limits::new()).expect("tree builds")
}

fn try_build(text: &str, ops: &[Op], limits: &Limits) -> Result<Cst, YamlError> {
    let mut builder = TreeBuilder::new(text.to_owned(), limits);
    for op in ops {
        match op {
            Open(kind) => {
                builder.start_node(*kind)?;
            }
            Tok(kind, piece) => {
                let start = builder.cursor();
                assert_eq!(text.get(start..start + piece.len()), Some(*piece));
                builder.token(*kind, Span::new(start, start + piece.len()))?;
            }
            Close => {
                builder.finish_node()?;
            }
        }
    }
    builder.finish()
}

/// `a: 1\nb: 2\n` as Stream > Document > BlockMapping > Entry, Entry.
fn two_entries() -> Cst {
    build(
        "a: 1\nb: 2\n",
        &[
            Open(NodeKind::Stream),
            Open(NodeKind::Document),
            Open(NodeKind::BlockMapping),
            Open(NodeKind::Entry),
            Open(NodeKind::Scalar(ScalarStyle::Plain)),
            Tok(T::Plain, "a"),
            Close,
            Tok(T::ValueIndicator, ":"),
            Tok(T::Whitespace, " "),
            Open(NodeKind::Scalar(ScalarStyle::Plain)),
            Tok(T::Plain, "1"),
            Close,
            Close,
            Tok(T::LineBreak, "\n"),
            Open(NodeKind::Entry),
            Open(NodeKind::Scalar(ScalarStyle::Plain)),
            Tok(T::Plain, "b"),
            Close,
            Tok(T::ValueIndicator, ":"),
            Tok(T::Whitespace, " "),
            Open(NodeKind::Scalar(ScalarStyle::Plain)),
            Tok(T::Plain, "2"),
            Close,
            Close,
            Tok(T::LineBreak, "\n"),
            Close,
            Close,
            Close,
        ],
    )
}

#[test]
fn identity_and_verify() {
    let cst = two_entries();
    assert_eq!(cst.text(), "a: 1\nb: 2\n");
    assert_eq!(cst.concat_tokens(), cst.text());
    assert!(cst.verify().is_ok());
    assert_eq!(cst.node_count(), 9);
    assert_eq!(cst.token_count(), 10);
    let root = cst.root().expect("root");
    assert_eq!(root.kind(), NodeKind::Stream);
    assert_eq!(root.span(), Span::new(0, 10));
    assert_eq!(root.text(), cst.text());
    assert!(root.parent().is_none());
}

#[test]
fn empty_text_and_empty_nodes() {
    let cst = build(
        "",
        &[
            Open(NodeKind::Stream),
            Open(NodeKind::Document),
            Open(NodeKind::Scalar(ScalarStyle::Plain)),
            Close,
            Close,
            Close,
        ],
    );
    assert!(cst.verify().is_ok());
    let root = cst.root().expect("root");
    assert!(root.is_empty());
    assert!(root.first_token().is_none());
    assert!(root.last_token().is_none());
    assert!(root.leading_comments().is_empty());
    assert!(root.trailing_comment().is_none());
    assert_eq!(root.descendant_nodes().count(), 2);
}

#[test]
fn empty_node_inside_text_has_empty_span_at_position() {
    let cst = build(
        "a:",
        &[
            Open(NodeKind::Stream),
            Open(NodeKind::Entry),
            Tok(T::Plain, "a"),
            Tok(T::ValueIndicator, ":"),
            Open(NodeKind::Scalar(ScalarStyle::Plain)),
            Close,
            Close,
            Close,
        ],
    );
    assert!(cst.verify().is_ok());
    let empty = cst
        .root()
        .expect("root")
        .descendant_nodes()
        .find(|n| matches!(n.kind(), NodeKind::Scalar(_)))
        .expect("scalar");
    assert_eq!(empty.span(), Span::new(2, 2));
    assert_eq!(empty.text(), "");
}

#[test]
fn builder_rejects_gaps_and_overlaps() {
    let mut b = TreeBuilder::new("abcd".to_owned(), &Limits::new());
    b.start_node(NodeKind::Stream).expect("root");
    // gap: starts at 1, cursor is 0
    assert!(b.token(T::Plain, Span::new(1, 2)).is_err());
    b.token(T::Plain, Span::new(0, 2)).expect("first");
    // overlap
    assert!(b.token(T::Plain, Span::new(1, 3)).is_err());
    // inverted
    assert!(b.token(T::Plain, Span::new(2, 1)).is_err());
    // past the end
    assert!(b.token(T::Plain, Span::new(2, 9)).is_err());
    // short tree: the last bytes are uncovered
    b.finish_node().expect("close");
    assert!(b.finish().is_err());
}

#[test]
fn builder_rejects_misuse() {
    let limits = Limits::new();
    // token outside any node
    let mut b = TreeBuilder::new("a".to_owned(), &limits);
    assert!(b.token_len(T::Plain, 1).is_err());
    // finish with no root
    assert!(TreeBuilder::new(String::new(), &limits).finish().is_err());
    // finish_node with nothing open
    let mut b = TreeBuilder::new(String::new(), &limits);
    assert!(b.finish_node().is_err());
    // unclosed node
    let mut b = TreeBuilder::new(String::new(), &limits);
    b.start_node(NodeKind::Stream).expect("root");
    assert_eq!(b.open_nodes(), 1);
    assert!(b.finish().is_err());
    // second root
    let mut b = TreeBuilder::new(String::new(), &limits);
    b.start_node(NodeKind::Stream).expect("root");
    b.finish_node().expect("close");
    assert!(b.start_node(NodeKind::Stream).is_err());
    // a token ending inside a multi-byte character
    let mut b = TreeBuilder::new("é".to_owned(), &limits);
    b.start_node(NodeKind::Stream).expect("root");
    assert!(b.token_len(T::Plain, 1).is_err());
    b.token_len(T::Plain, 2).expect("whole char");
    b.finish_node().expect("close");
    assert!(b.finish().is_ok());
}

#[test]
fn builder_errors_are_value_free() {
    let secret = "TOPSECRETVALUE";
    let mut b = TreeBuilder::new(format!("{secret}\n{secret}"), &Limits::new());
    b.start_node(NodeKind::Stream).expect("root");
    let err = b
        .token(T::Plain, Span::new(3, 5))
        .expect_err("gap is an error");
    assert!(matches!(
        err,
        YamlError::Syntax {
            kind: SyntaxKind::Internal,
            ..
        }
    ));
    assert!(!err.to_string().contains(secret));
    assert!(!format!("{err:?}").contains(secret));
    let shown = format!("{b:?}");
    assert!(shown.contains("TreeBuilder"));
    assert!(!shown.contains(secret));
}

#[test]
fn debug_of_tree_and_views_shows_no_text() {
    let secret = "TOPSECRETVALUE";
    let text = format!("{secret}: {secret}");
    let cst = build(
        &text,
        &[
            Open(NodeKind::Stream),
            Tok(T::Plain, secret),
            Tok(T::ValueIndicator, ":"),
            Tok(T::Whitespace, " "),
            Tok(T::Plain, secret),
            Close,
        ],
    );
    let root = cst.root().expect("root");
    let token = root.first_token().expect("token");
    for rendered in [
        format!("{cst:?}"),
        format!("{root:?}"),
        format!("{token:?}"),
        format!("{:?}", Element::Token(token)),
        format!("{:#?}", cst.root()),
    ] {
        assert!(!rendered.contains(secret), "debug leaked text");
    }
}

#[test]
fn depth_limit_counts_collections_only() {
    let limits = Limits::new().with_max_depth(2);
    let nested = |depth: usize| {
        let mut ops = vec![Open(NodeKind::Stream), Open(NodeKind::Document)];
        for _ in 0..depth {
            ops.push(Open(NodeKind::FlowSequence));
        }
        ops.extend((0..depth).map(|_| Close));
        ops.extend([Close, Close]);
        try_build("", &ops, &limits)
    };
    assert!(nested(2).is_ok());
    let err = nested(3).expect_err("depth 3 exceeds the limit");
    assert!(matches!(
        err,
        YamlError::Limit {
            limit: LimitKind::Depth,
            ..
        }
    ));
}

#[test]
fn navigation_children_tokens_parents() {
    let cst = two_entries();
    let root = cst.root().expect("root");
    let mapping = root
        .descendant_nodes()
        .find(|n| n.kind() == NodeKind::BlockMapping)
        .expect("mapping");
    let children: Vec<Element<'_>> = mapping.children().collect();
    assert_eq!(children.len(), 4);
    assert!(matches!(children[0], Element::Node(n) if n.kind() == NodeKind::Entry));
    assert!(matches!(children[1], Element::Token(t) if t.kind() == T::LineBreak));
    assert_eq!(mapping.child_nodes().count(), 2);
    assert_eq!(mapping.tokens().count(), 2);
    assert_eq!(mapping.first_token().expect("first").text(), "a");
    assert_eq!(mapping.last_token().expect("last").text(), "\n");
    assert_eq!(mapping.descendant_tokens().count(), 10);
    let entry = mapping.child_nodes().next().expect("entry");
    assert_eq!(entry.text(), "a: 1");
    assert_eq!(entry.parent(), Some(mapping));
    assert_eq!(entry.next_sibling().map(|e| e.text()), Some("\n"));
    let colon = entry.tokens().next().expect("colon");
    assert_eq!(colon.kind(), T::ValueIndicator);
    assert_eq!(colon.parent(), Some(entry));
    assert_eq!(colon.previous().expect("prev").text(), "a");
    assert_eq!(colon.next().expect("next").text(), " ");
    let kinds: Vec<NodeKind> = entry.ancestors().map(|n| n.kind()).collect();
    assert_eq!(
        kinds,
        [NodeKind::BlockMapping, NodeKind::Document, NodeKind::Stream]
    );
}

#[test]
fn descendants_are_in_document_order() {
    let cst = two_entries();
    let root = cst.root().expect("root");
    let mut texts = Vec::new();
    let mut last_end = 0;
    for element in root.descendants() {
        if let Element::Token(token) = element {
            texts.push(token.text());
            assert_eq!(token.span().start, last_end);
            last_end = token.span().end;
        }
    }
    assert_eq!(texts.concat(), cst.text());
    // parents come before their children
    let order: Vec<NodeKind> = root.descendant_nodes().map(|n| n.kind()).collect();
    assert_eq!(order[0], NodeKind::Document);
    assert_eq!(order[1], NodeKind::BlockMapping);
    assert_eq!(order[2], NodeKind::Entry);
    // descendants of a subtree stay inside it
    let second = root
        .descendant_nodes()
        .filter(|n| n.kind() == NodeKind::Entry)
        .nth(1)
        .expect("second entry");
    let inner: Vec<&str> = second
        .descendants()
        .filter_map(|e| match e {
            Element::Token(t) => Some(t.text()),
            Element::Node(_) => None,
        })
        .collect();
    assert_eq!(inner.concat(), "b: 2");
}

#[test]
fn deep_tree_walks_without_stack_growth() {
    const DEPTH: usize = 100_000;
    let limits = Limits::new().with_max_depth(DEPTH + 1);
    let text = "x";
    let mut b = TreeBuilder::new(text.to_owned(), &limits);
    b.start_node(NodeKind::Stream).expect("root");
    for _ in 0..DEPTH {
        b.start_node(NodeKind::BlockSequence).expect("open");
    }
    b.token_len(T::Plain, 1).expect("token");
    for _ in 0..DEPTH {
        b.finish_node().expect("close");
    }
    b.finish_node().expect("close root");
    let cst = b.finish().expect("tree");
    assert!(cst.verify().is_ok());
    let root = cst.root().expect("root");
    assert_eq!(root.descendants().count(), DEPTH + 1);
    let token = root.last_token().expect("token");
    assert_eq!(token.parent().expect("parent").ancestors().count(), DEPTH);
    assert_eq!(cst.concat_tokens(), text);
    drop(cst);
}

#[test]
fn depth_limit_applies_to_deep_trees() {
    let mut b = TreeBuilder::new(String::new(), &Limits::new());
    b.start_node(NodeKind::Stream).expect("root");
    for _ in 0..64 {
        b.start_node(NodeKind::FlowMapping).expect("within limit");
    }
    assert!(b.start_node(NodeKind::FlowMapping).is_err());
}

// ---- comment attachment ----------------------------------------------------

/// Builds a flat tree over `text` where every token is classified by `kinds`
/// and a node boundary list marks entries. `pieces` are consecutive token texts.
fn flat(pieces: &[(TokenKind, &'static str)]) -> Cst {
    let text: String = pieces.iter().map(|(_, s)| *s).collect();
    let mut ops = vec![Open(NodeKind::Stream)];
    ops.extend(pieces.iter().map(|(k, s)| Tok(*k, s)));
    ops.push(Close);
    build(&text, &ops)
}

fn token_at<'a>(cst: &'a Cst, text: &str) -> yaml::cst::TokenRef<'a> {
    cst.tokens().find(|t| t.text() == text).expect("token")
}

#[test]
fn leading_comments_run_directly_above() {
    let cst = flat(&[
        (T::Comment, "# one"),
        (T::LineBreak, "\n"),
        (T::Whitespace, "  "),
        (T::Comment, "# two"),
        (T::LineBreak, "\n"),
        (T::Plain, "key"),
        (T::LineBreak, "\n"),
    ]);
    let key = token_at(&cst, "key");
    let texts: Vec<&str> = key.leading_comments().iter().map(|t| t.text()).collect();
    assert_eq!(texts, ["# one", "# two"]);
}

#[test]
fn blank_line_detaches_comments() {
    let cst = flat(&[
        (T::Comment, "# detached"),
        (T::LineBreak, "\n"),
        (T::LineBreak, "\n"),
        (T::Comment, "# attached"),
        (T::LineBreak, "\n"),
        (T::Plain, "key"),
    ]);
    let texts: Vec<&str> = token_at(&cst, "key")
        .leading_comments()
        .iter()
        .map(|t| t.text())
        .collect();
    assert_eq!(texts, ["# attached"]);
    // whitespace-only line also separates
    let cst = flat(&[
        (T::Comment, "# c"),
        (T::LineBreak, "\n"),
        (T::Whitespace, "  "),
        (T::LineBreak, "\n"),
        (T::Plain, "key"),
    ]);
    assert!(token_at(&cst, "key").leading_comments().is_empty());
}

#[test]
fn leading_comments_need_line_start_and_stop_at_content() {
    let cst = flat(&[
        (T::Comment, "# c"),
        (T::LineBreak, "\n"),
        (T::Plain, "a"),
        (T::ValueIndicator, ":"),
        (T::Whitespace, " "),
        (T::Plain, "b"),
        (T::LineBreak, "\n"),
        (T::Plain, "next"),
    ]);
    // `b` is not first on its line
    assert!(token_at(&cst, "b").leading_comments().is_empty());
    // the line above `next` is content, not a comment
    assert!(token_at(&cst, "next").leading_comments().is_empty());
    // indentation before the token is fine
    let cst = flat(&[
        (T::Comment, "# c"),
        (T::LineBreak, "\n"),
        (T::Whitespace, "    "),
        (T::Plain, "k"),
    ]);
    assert_eq!(token_at(&cst, "k").leading_comments().len(), 1);
}

#[test]
fn leading_comments_after_byte_order_mark_and_crlf() {
    let cst = flat(&[
        (T::ByteOrderMark, "\u{feff}"),
        (T::Comment, "# c"),
        (T::LineBreak, "\r\n"),
        (T::Plain, "k"),
    ]);
    assert_eq!(token_at(&cst, "k").leading_comments().len(), 1);
    // the first token itself, after a mark, is at the start of the file
    let cst = flat(&[(T::ByteOrderMark, "\u{feff}"), (T::Plain, "k")]);
    assert!(token_at(&cst, "k").leading_comments().is_empty());
}

#[test]
fn trailing_comment_same_line_only() {
    let cst = flat(&[
        (T::Plain, "a"),
        (T::Whitespace, "  "),
        (T::Comment, "# same line"),
        (T::LineBreak, "\n"),
        (T::Comment, "# next line"),
        (T::LineBreak, "\n"),
        (T::Plain, "b"),
    ]);
    assert_eq!(
        token_at(&cst, "a").trailing_comment().map(|t| t.text()),
        Some("# same line")
    );
    assert!(token_at(&cst, "b").trailing_comment().is_none());
    // a line break has no trailing comment
    assert!(token_at(&cst, "\n").trailing_comment().is_none());
}

#[test]
fn comment_at_end_of_file() {
    let cst = flat(&[
        (T::Plain, "a"),
        (T::LineBreak, "\n"),
        (T::Comment, "# tail"),
    ]);
    // The tail comment is not on a's line.
    assert!(token_at(&cst, "a").trailing_comment().is_none());
    let cst = flat(&[
        (T::Plain, "a"),
        (T::Whitespace, " "),
        (T::Comment, "# tail"),
    ]);
    assert_eq!(
        token_at(&cst, "a").trailing_comment().map(|t| t.text()),
        Some("# tail")
    );
    // nothing follows
    let cst = flat(&[(T::Plain, "a")]);
    assert!(token_at(&cst, "a").trailing_comment().is_none());
}

/// `# lead\nkey: # head\n  # above\n  value # tail\n`
fn commented_entry() -> Cst {
    build(
        "# lead\nkey: # head\n  # above\n  value # tail\n",
        &[
            Open(NodeKind::Stream),
            Tok(T::Comment, "# lead"),
            Tok(T::LineBreak, "\n"),
            Open(NodeKind::Entry),
            Open(NodeKind::Scalar(ScalarStyle::Plain)),
            Tok(T::Plain, "key"),
            Close,
            Tok(T::ValueIndicator, ":"),
            Tok(T::Whitespace, " "),
            Tok(T::Comment, "# head"),
            Tok(T::LineBreak, "\n"),
            Tok(T::Whitespace, "  "),
            Tok(T::Comment, "# above"),
            Tok(T::LineBreak, "\n"),
            Tok(T::Whitespace, "  "),
            Open(NodeKind::Scalar(ScalarStyle::Plain)),
            Tok(T::Plain, "value"),
            Close,
            Close,
            Tok(T::Whitespace, " "),
            Tok(T::Comment, "# tail"),
            Tok(T::LineBreak, "\n"),
            Close,
        ],
    )
}

#[test]
fn comment_between_key_and_value() {
    let cst = commented_entry();
    assert!(cst.verify().is_ok());
    let root = cst.root().expect("root");
    let entry = root
        .child_nodes()
        .find(|n| n.kind() == NodeKind::Entry)
        .expect("entry");
    let mut scalars = entry.child_nodes();
    let key = scalars.next().expect("key");
    let value = scalars.next().expect("value");
    // own-line comment above the value
    let above: Vec<&str> = value.leading_comments().iter().map(|t| t.text()).collect();
    assert_eq!(above, ["# above"]);
    // the comment after the colon is the colon token's trailing comment
    let colon = token_at(&cst, ":");
    assert_eq!(colon.trailing_comment().map(|t| t.text()), Some("# head"));
    // the key is first on its line and the entry carries the file-level comment
    let lead: Vec<&str> = entry.leading_comments().iter().map(|t| t.text()).collect();
    assert_eq!(lead, ["# lead"]);
    assert_eq!(key.leading_comments().len(), 1);
    // the entry's trailing comment is the one after the value
    assert_eq!(entry.trailing_comment().map(|t| t.text()), Some("# tail"));
    assert_eq!(value.trailing_comment().map(|t| t.text()), Some("# tail"));
    assert!(key.trailing_comment().is_none());
}

#[test]
fn trailing_comment_inside_node_tail_is_found() {
    // The parser may place trailing trivia inside the entry; the rule still
    // finds the comment.
    let cst = build(
        "a # c\n",
        &[
            Open(NodeKind::Stream),
            Open(NodeKind::Entry),
            Tok(T::Plain, "a"),
            Tok(T::Whitespace, " "),
            Tok(T::Comment, "# c"),
            Close,
            Tok(T::LineBreak, "\n"),
            Close,
        ],
    );
    let entry = cst
        .root()
        .expect("root")
        .child_nodes()
        .next()
        .expect("entry");
    assert_eq!(entry.trailing_comment().map(|t| t.text()), Some("# c"));
}

#[test]
fn leading_comments_of_many_lines_are_linear() {
    // 20 000 comment lines above one key: one call, no quadratic behaviour
    // and no recursion.
    let mut pieces = Vec::new();
    for _ in 0..20_000 {
        pieces.push((T::Comment, "# c"));
        pieces.push((T::LineBreak, "\n"));
    }
    pieces.push((T::Plain, "key"));
    let cst = flat(&pieces);
    assert_eq!(token_at(&cst, "key").leading_comments().len(), 20_000);
}
