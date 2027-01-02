//! Event projection: the CST as the stream of events of the YAML 1.2 test
//! vocabulary.
//!
//! The projection is a pure, iterative walk of a finished [`Cst`]; the parser
//! builds no events of its own. Events carry spans into the source, never
//! text, so an event holds no input content. Scalar text is decoded and tags
//! are expanded by later layers (the composer, the conformance harness). The
//! contract is in `docs/spec-events.md`.

use crate::yaml::cst::{Children, Cst, Element, NodeKind, NodeRef, ScalarStyle, TokenKind};
use crate::yaml::error::YamlError;
use crate::yaml::span::Span;

/// What an [`Event`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EventKind {
    /// The start of the stream.
    StreamStart,
    /// The end of the stream.
    StreamEnd,
    /// The start of a document; `explicit` is `true` when `---` is written.
    DocumentStart {
        /// The document starts with a `---` marker.
        explicit: bool,
    },
    /// The end of a document; `explicit` is `true` when `...` is written.
    DocumentEnd {
        /// The document is closed by a `...` marker.
        explicit: bool,
    },
    /// The start of a mapping; `flow` is `true` for `{ ... }` and for the
    /// bracket-less single pair of a flow sequence.
    MappingStart {
        /// The mapping is in flow style.
        flow: bool,
    },
    /// The end of a mapping.
    MappingEnd,
    /// The start of a sequence; `flow` is `true` for `[ ... ]`.
    SequenceStart {
        /// The sequence is in flow style.
        flow: bool,
    },
    /// The end of a sequence.
    SequenceEnd,
    /// A scalar (an empty node is an empty plain scalar).
    Scalar {
        /// The presentation style.
        style: ScalarStyle,
    },
    /// An alias.
    Alias,
}

/// One event of the projection.
///
/// `span` is the source range of the thing the event stands for: a scalar or
/// an alias node, the whole collection on its start event and an empty span at
/// its end on the end event, the marker of an explicit document boundary and
/// an empty span at the boundary otherwise. `anchor` and `tag` are the spans of
/// the raw property tokens (`&name` and `!tag` as written, sigil included) of
/// the node the event starts or stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Event {
    /// What the event is.
    pub kind: EventKind,
    /// The source range of the event.
    pub span: Span,
    /// The anchor token, when the node has one.
    pub anchor: Option<Span>,
    /// The tag token as written, when the node has one.
    pub tag: Option<Span>,
}

impl Event {
    const fn plain(kind: EventKind, span: Span) -> Self {
        Self {
            kind,
            span,
            anchor: None,
            tag: None,
        }
    }
}

/// What a frame emits when its children are exhausted.
enum Close {
    /// Nothing (an item).
    Nothing,
    /// An entry: a lone key gets an empty value.
    Entry,
    /// This end event.
    Event(Event),
}

/// One open node: its remaining children and the properties seen in front of
/// the next content node.
struct Frame<'a> {
    children: Children<'a>,
    props: Option<NodeRef<'a>>,
    close: Close,
    contents: usize,
    end: usize,
}

impl<'a> Frame<'a> {
    const fn new(node: NodeRef<'a>, close: Close) -> Self {
        Self {
            children: node.children(),
            props: None,
            close,
            contents: 0,
            end: node.span().end,
        }
    }
}

/// Projects `cst` to events.
///
/// The walk is iterative with an explicit stack, so the depth of the input
/// never becomes native recursion. The events are balanced (every start has its
/// end) and appear in document order.
///
/// # Errors
///
/// `Syntax(Internal)` when the tree has a shape the parser never builds.
pub(crate) fn project(cst: &Cst) -> Result<Vec<Event>, YamlError> {
    let mut events = Vec::new();
    let Some(root) = cst.root() else {
        return Err(cst.internal_at(0));
    };
    let len = cst.text().len();
    events.push(Event::plain(EventKind::StreamStart, Span::new(0, 0)));
    let close = Close::Event(Event::plain(EventKind::StreamEnd, Span::new(len, len)));
    let mut stack = vec![Frame::new(root, close)];
    while let Some(frame) = stack.last_mut() {
        let Some(element) = frame.children.next() else {
            let Some(done) = stack.pop() else {
                return Err(cst.internal_at(0));
            };
            match done.close {
                Close::Nothing => {}
                Close::Event(event) => events.push(event),
                Close::Entry => {
                    if done.contents == 1 {
                        let at = Span::new(done.end, done.end);
                        let style = ScalarStyle::Plain;
                        events.push(Event::plain(EventKind::Scalar { style }, at));
                    }
                }
            }
            continue;
        };
        let Element::Node(node) = element else {
            continue;
        };
        let kind = node.kind();
        match kind {
            NodeKind::Properties => {
                frame.props = Some(node);
                continue;
            }
            NodeKind::Directive => continue,
            _ => {}
        }
        let props = frame.props.take();
        frame.contents = frame.contents.saturating_add(1);
        let (anchor, tag) = properties(props);
        let span = node.span();
        let end = Span::new(span.end, span.end);
        match kind {
            NodeKind::Document => {
                let start_marker = token_span(node, TokenKind::DocumentStart);
                let end_marker = token_span(node, TokenKind::DocumentEnd);
                events.push(Event::plain(
                    EventKind::DocumentStart {
                        explicit: start_marker.is_some(),
                    },
                    start_marker.unwrap_or(Span::new(span.start, span.start)),
                ));
                let close = Close::Event(Event::plain(
                    EventKind::DocumentEnd {
                        explicit: end_marker.is_some(),
                    },
                    end_marker.unwrap_or(end),
                ));
                stack.push(Frame::new(node, close));
            }
            NodeKind::BlockMapping | NodeKind::FlowMapping => {
                let flow = kind == NodeKind::FlowMapping;
                events.push(Event {
                    kind: EventKind::MappingStart { flow },
                    span,
                    anchor,
                    tag,
                });
                let close = Close::Event(Event::plain(EventKind::MappingEnd, end));
                stack.push(Frame::new(node, close));
            }
            NodeKind::BlockSequence | NodeKind::FlowSequence => {
                let flow = kind == NodeKind::FlowSequence;
                events.push(Event {
                    kind: EventKind::SequenceStart { flow },
                    span,
                    anchor,
                    tag,
                });
                let close = Close::Event(Event::plain(EventKind::SequenceEnd, end));
                stack.push(Frame::new(node, close));
            }
            NodeKind::Entry => stack.push(Frame::new(node, Close::Entry)),
            NodeKind::Item => stack.push(Frame::new(node, Close::Nothing)),
            NodeKind::Scalar(style) => events.push(Event {
                kind: EventKind::Scalar { style },
                span,
                anchor,
                tag,
            }),
            NodeKind::Alias => events.push(Event {
                kind: EventKind::Alias,
                span,
                anchor,
                tag,
            }),
            _ => return Err(cst.internal_at(span.start)),
        }
    }
    Ok(events)
}

/// The anchor and tag token spans of a `Properties` node.
fn properties(props: Option<NodeRef<'_>>) -> (Option<Span>, Option<Span>) {
    let mut anchor = None;
    let mut tag = None;
    if let Some(node) = props {
        for token in node.descendant_tokens() {
            match token.kind() {
                TokenKind::Anchor => anchor = Some(token.span()),
                TokenKind::Tag => tag = Some(token.span()),
                _ => {}
            }
        }
    }
    (anchor, tag)
}

/// The span of the first direct token of `kind`.
fn token_span(node: NodeRef<'_>, kind: TokenKind) -> Option<Span> {
    node.tokens().find(|t| t.kind() == kind).map(|t| t.span())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml::limits::Limits;
    use crate::yaml::parser::parse_stream;

    fn events_of(text: &str) -> Vec<Event> {
        let cst = parse_stream(text, &Limits::new()).expect("parses");
        project(&cst).expect("projects")
    }

    /// A compact signature: one letter per event.
    fn sig(text: &str) -> String {
        events_of(text)
            .iter()
            .map(|e| match e.kind {
                EventKind::StreamStart => "S",
                EventKind::StreamEnd => "s",
                EventKind::DocumentStart { explicit: true } => "D",
                EventKind::DocumentStart { explicit: false } => "d",
                EventKind::DocumentEnd { explicit: true } => "E",
                EventKind::DocumentEnd { explicit: false } => "e",
                EventKind::MappingStart { flow: true } => "{",
                EventKind::MappingStart { flow: false } => "M",
                EventKind::MappingEnd => "m",
                EventKind::SequenceStart { flow: true } => "[",
                EventKind::SequenceStart { flow: false } => "Q",
                EventKind::SequenceEnd => "q",
                EventKind::Scalar { .. } => "v",
                EventKind::Alias => "a",
            })
            .collect()
    }

    #[test]
    fn empty_and_comment_only_streams_have_no_document() {
        assert_eq!(sig(""), "Ss");
        assert_eq!(sig("# c\n\n"), "Ss");
    }

    #[test]
    fn scalar_documents() {
        assert_eq!(sig("a\n"), "Sdves");
        assert_eq!(sig("--- a\n...\n"), "SDvEs");
        assert_eq!(sig("---\n"), "SDves");
        assert_eq!(sig("a\n---\nb\n"), "SdveDves");
        assert_eq!(sig("*x\n"), "Sdaes");
    }

    #[test]
    fn block_collections() {
        assert_eq!(sig("a: b\nc: d\n"), "SdMvvvvmes");
        assert_eq!(sig("- a\n- b\n"), "SdQvvqes");
        assert_eq!(sig("? a\n"), "SdMvvmes");
        assert_eq!(sig("a:\n"), "SdMvvmes");
    }

    #[test]
    fn flow_collections_and_lone_keys() {
        assert_eq!(sig("[a, b]\n"), "Sd[vvqes");
        assert_eq!(sig("{a}\n"), "Sd{vvmes");
        assert_eq!(sig("[a: b]\n"), "Sd[{vvmqes");
    }

    #[test]
    fn properties_are_attached_to_the_node() {
        let text = "&a !!str x\n";
        let events = events_of(text);
        let scalar = events
            .iter()
            .find(|e| matches!(e.kind, EventKind::Scalar { .. }))
            .expect("scalar");
        assert_eq!(scalar.anchor.and_then(|s| s.slice(text)), Some("&a"));
        assert_eq!(scalar.tag.and_then(|s| s.slice(text)), Some("!!str"));
        assert_eq!(scalar.span.slice(text), Some("x"));
    }

    #[test]
    fn deep_nesting_is_not_recursive() {
        let text = "[".repeat(60) + &"]".repeat(60);
        // StreamStart, DocumentStart, 60 starts, 60 ends, an empty scalar is
        // not produced for an empty innermost sequence, DocumentEnd, StreamEnd.
        assert_eq!(events_of(&text).len(), 4 + 120);
    }
}
