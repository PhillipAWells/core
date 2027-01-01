//! The iterative document writer: budgets, layout, keys and the checks on
//! tagged values (R344 to R346, R352 and R354 to R356 of
//! `docs/spec-emit.md`).

use crate::yaml::error::LimitKind;
use crate::yaml::limits::Limits;
use crate::yaml::value::{Mapping, Number, Tagged, Value};

use super::block::{is_literal_eligible, write_literal};
use super::error::EmitError;
use super::options::EmitOptions;
use super::scalar::{ScalarValue, write_scalar};
use super::tag::TagForm;

/// The longest one-line form, in characters, of a key written as an implicit
/// entry (R352).
const MAX_IMPLICIT_KEY_CHARS: usize = 1024;

/// The width of an indicator and its space: where a collection after `- `,
/// `? ` or `: ` goes on, whatever the indentation step (R345).
const INDICATOR_WIDTH: usize = 2;

/// Where a node is written: what `out` ends with, and the column its layout is
/// measured from (R345). Columns count from 0.
///
/// There is no slot for a key: the writer places keys itself (R352).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    /// The root of a document. `out` is empty or ends with LF. A collection
    /// starts at column 0 (after its tag line when it is tagged); literal block
    /// content is at column `indent`.
    Root,
    /// The value of an implicit entry. `out` ends with the `:` that follows
    /// the key. A non-empty collection starts on the next line at column
    /// `column + indent`, which is also the column of literal block content.
    AfterKey {
        /// The column of the enclosing mapping.
        column: usize,
    },
    /// A sequence item or the value of an explicit entry. `out` ends with the
    /// `-` or `:` indicator. An untagged non-empty collection is compact and
    /// goes on at column `column + 2`, a tagged one starts on the next line at
    /// that column, and literal block content is at column `column + indent`.
    AfterIndicator {
        /// The column of the indicator.
        column: usize,
    },
}

/// Appends one node, with everything below it, to `out`.
///
/// # Contract
///
/// - Appends all text of the node, from the end of `out` that `slot` describes
///   through the final LF. After `:` or `-` this includes the separating space
///   or the line break. A string is written as a literal block wherever R350
///   allows it; no slot is a key.
/// - The layout is that of R345 and R352, with `indent`, `block_scalars` and
///   the limits taken from `options`.
/// - Budgets are those of R355. Depth is counted from `value`: each call
///   starts at depth 0, so a collection given as `value` is at level 1. Nodes
///   are added to `nodes`, the count of the documents written before (0 for
///   the first), so the node limit spans a stream as the composer's does. `max_bytes` bounds `out.len()` as a whole, so the text of earlier
///   documents or of a surrounding fragment counts. `max_documents` is not
///   checked here.
/// - The walk uses an explicit stack and never recurses on the depth of
///   `value` (R356). A mapping is checked for colliding `NaN` keys when it is
///   complete (R343).
///
/// # Errors
///
/// The first fault in the order of R355: `Limit`, `NestedTag`,
/// `TaggedScalar`, `UnsupportedTag` or `DuplicateKey`; `Internal` for a broken
/// invariant. What `out` holds after an error is unspecified: the public
/// functions drop it.
pub(crate) fn write_node(
    out: &mut String,
    value: &Value,
    slot: Slot,
    options: &EmitOptions,
    nodes: &mut usize,
) -> Result<(), EmitError> {
    Writer {
        out,
        options,
        nodes,
        stack: Vec::new(),
    }
    .run(value, slot)
}

/// A node that passed the checks made before its text is appended.
struct Node<'v> {
    /// The written form of the tag.
    tag: Option<String>,
    content: Content<'v>,
}

/// What a node holds, without its tag.
enum Content<'v> {
    /// A string, not yet written.
    String(&'v str),
    /// A null, bool or number, already written. `stray_nan` marks a `NaN`
    /// whose bits differ from those of `f64::NAN`.
    Typed {
        text: String,
        stray_nan: bool,
    },
    Sequence(&'v [Value]),
    Mapping(&'v Mapping),
}

/// What is left to do after a node has been started.
enum Placed<'v> {
    /// The node is complete.
    Done { stray_nan: bool },
    /// A non-empty collection whose entries or items follow.
    Open(Frame<'v>),
}

/// An open collection.
struct Frame<'v> {
    /// The column of the entries or items.
    column: usize,
    /// Whether the next entry or item goes on the line already begun.
    compact: bool,
    /// Whether this collection is a key of the enclosing mapping.
    is_key: bool,
    /// Whether anything in it holds a `NaN` with other bits than `f64::NAN`.
    stray_nan: bool,
    /// Whether one of its own keys does, at any depth.
    key_stray_nan: bool,
    body: Body<'v>,
}

enum Body<'v> {
    Sequence(std::slice::Iter<'v, Value>),
    Mapping {
        map: &'v Mapping,
        rest: Box<dyn Iterator<Item = (&'v Value, &'v Value)> + 'v>,
        /// The value of the entry whose key is written, and whether that
        /// entry is explicit.
        pending: Option<(&'v Value, bool)>,
    },
}

/// The next thing to write in an open collection.
enum Step<'v> {
    Item(&'v Value),
    Key(&'v Value, &'v Value),
    Value(&'v Value, bool),
    Close,
}

impl<'v> Frame<'v> {
    fn next_step(&mut self) -> Step<'v> {
        match &mut self.body {
            Body::Sequence(items) => items.next().map_or(Step::Close, Step::Item),
            Body::Mapping { rest, pending, .. } => {
                if let Some((value, explicit)) = pending.take() {
                    Step::Value(value, explicit)
                } else {
                    rest.next()
                        .map_or(Step::Close, |(key, value)| Step::Key(key, value))
                }
            }
        }
    }
}

struct Writer<'o, 'v> {
    out: &'o mut String,
    options: &'o EmitOptions,
    /// Nodes examined so far, those of earlier documents included.
    nodes: &'o mut usize,
    /// The open collections, outermost first: one per collection level.
    stack: Vec<Frame<'v>>,
}

impl<'v> Writer<'_, 'v> {
    fn run(mut self, value: &'v Value, slot: Slot) -> Result<(), EmitError> {
        let node = self.examine(value)?;
        let placed = self.place(node, slot)?;
        self.settle(placed, false);
        while let Some(frame) = self.stack.last_mut() {
            let column = frame.column;
            match frame.next_step() {
                Step::Item(item) => {
                    self.begin_line(column)?;
                    self.put("-")?;
                    let node = self.examine(item)?;
                    let placed = self.place(node, Slot::AfterIndicator { column })?;
                    self.settle(placed, false);
                }
                Step::Key(key, value) => {
                    self.begin_line(column)?;
                    let node = self.examine(key)?;
                    let (placed, explicit) = self.place_key(node, column)?;
                    // Recorded before the key's own frame is pushed.
                    if let Some(Frame {
                        body: Body::Mapping { pending, .. },
                        ..
                    }) = self.stack.last_mut()
                    {
                        *pending = Some((value, explicit));
                    }
                    self.settle(placed, true);
                }
                Step::Value(value, explicit) => {
                    let slot = if explicit {
                        self.indentation(column)?;
                        self.put(":")?;
                        Slot::AfterIndicator { column }
                    } else {
                        Slot::AfterKey { column }
                    };
                    let node = self.examine(value)?;
                    let placed = self.place(node, slot)?;
                    self.settle(placed, false);
                }
                Step::Close => self.close()?,
            }
        }
        Ok(())
    }

    /// Opens the collection of `placed`, or records what a complete node held.
    fn settle(&mut self, placed: Placed<'v>, is_key: bool) {
        match placed {
            Placed::Done { stray_nan } => self.record(stray_nan, is_key),
            Placed::Open(mut frame) => {
                frame.is_key = is_key;
                self.stack.push(frame);
            }
        }
    }

    /// Tells the enclosing collection, if any, what a complete child held.
    fn record(&mut self, stray_nan: bool, is_key: bool) {
        if let Some(parent) = self.stack.last_mut() {
            parent.stray_nan |= stray_nan;
            parent.key_stray_nan |= stray_nan && is_key;
        }
    }

    /// Completes the innermost collection.
    fn close(&mut self) -> Result<(), EmitError> {
        let frame = self.stack.pop().ok_or(EmitError::Internal)?;
        if let Body::Mapping { map, .. } = frame.body
            && frame.key_stray_nan
        {
            check_key_collision(map)?;
        }
        self.record(frame.stray_nan, frame.is_key);
        Ok(())
    }

    /// Makes the checks of R355 that come before the text of a node: the node
    /// count, the tag, and the depth or the scalar length. Nothing is
    /// appended and nothing below the node is visited.
    fn examine(&mut self, value: &'v Value) -> Result<Node<'v>, EmitError> {
        *self.nodes = self.nodes.saturating_add(1);
        if *self.nodes > self.options.limits().max_nodes() {
            return Err(EmitError::Limit(LimitKind::Nodes));
        }
        let (tag, inner) = match value {
            Value::Tagged(tagged) => (Some(self.tag_text(tagged)?), tagged.value()),
            other => (None, other),
        };
        let content = match inner {
            Value::Null => self.typed(ScalarValue::Null, false)?,
            Value::Bool(flag) => self.typed(ScalarValue::Bool(*flag), false)?,
            Value::Number(number) => {
                self.typed(ScalarValue::Number(number), is_stray_nan(number))?
            }
            Value::String(text) => {
                self.check_scalar_bytes(text.len())?;
                Content::String(text)
            }
            Value::Sequence(items) => {
                self.check_depth()?;
                Content::Sequence(items)
            }
            Value::Mapping(map) => {
                self.check_depth()?;
                Content::Mapping(map)
            }
            Value::Tagged(_) => return Err(EmitError::NestedTag),
        };
        Ok(Node { tag, content })
    }

    /// Checks a tagged node and returns the written form of its tag. The
    /// inner value is judged before the tag (R355).
    fn tag_text(&self, tagged: &Tagged) -> Result<String, EmitError> {
        match tagged.value() {
            Value::Tagged(_) => return Err(EmitError::NestedTag),
            Value::Null | Value::Bool(_) | Value::Number(_) => {
                return Err(EmitError::TaggedScalar);
            }
            Value::String(_) | Value::Sequence(_) | Value::Mapping(_) => {}
        }
        // The length is checked before the tag is encoded: encoding can take
        // three bytes for each byte of the tag.
        let form = TagForm::of(tagged.tag())?;
        let len = form.written_len();
        self.check_scalar_bytes(len)?;
        let mut text = String::with_capacity(len);
        form.write(&mut text);
        Ok(text)
    }

    /// Writes a null, bool or number aside: its limit counts the written text.
    fn typed(&self, scalar: ScalarValue<'_>, stray_nan: bool) -> Result<Content<'v>, EmitError> {
        let mut text = String::new();
        write_scalar(&mut text, scalar)?;
        self.check_scalar_bytes(text.len())?;
        Ok(Content::Typed { text, stray_nan })
    }

    /// Checks the level of a collection below the open ones against
    /// `max_depth`, capped at [`Limits::MAX_COMPOSE_DEPTH`] so that every
    /// returned text composes under the same limits (R355).
    fn check_depth(&self) -> Result<(), EmitError> {
        let max_depth = self
            .options
            .limits()
            .max_depth()
            .min(Limits::MAX_COMPOSE_DEPTH);
        if self.stack.len() >= max_depth {
            return Err(EmitError::Limit(LimitKind::Depth));
        }
        Ok(())
    }

    fn check_scalar_bytes(&self, len: usize) -> Result<(), EmitError> {
        if len > self.options.limits().max_scalar_bytes() {
            return Err(EmitError::Limit(LimitKind::ScalarBytes));
        }
        Ok(())
    }

    /// Writes a node that is not a key into `slot`.
    fn place(&mut self, node: Node<'v>, slot: Slot) -> Result<Placed<'v>, EmitError> {
        let tag = node.tag.as_deref();
        match node.content {
            Content::String(text) => {
                if self.options.block_scalars() && is_literal_eligible(text) {
                    self.literal(tag, text, slot)?;
                } else {
                    let written = string_text(text)?;
                    self.line(tag, &written, slot)?;
                }
                Ok(Placed::Done { stray_nan: false })
            }
            Content::Typed { text, stray_nan } => {
                self.line(tag, &text, slot)?;
                Ok(Placed::Done { stray_nan })
            }
            Content::Sequence([]) => {
                self.line(tag, "[]", slot)?;
                Ok(Placed::Done { stray_nan: false })
            }
            Content::Sequence(items) => self.open(tag, Body::Sequence(items.iter()), slot),
            Content::Mapping(map) if map.is_empty() => {
                self.line(tag, "{}", slot)?;
                Ok(Placed::Done { stray_nan: false })
            }
            Content::Mapping(map) => {
                let body = Body::Mapping {
                    map,
                    rest: Box::new(map.iter()),
                    pending: None,
                };
                self.open(tag, body, slot)
            }
        }
    }

    /// Writes a key of the mapping at `column`, choosing between an implicit
    /// and an explicit entry (R352). Returns whether it is explicit; for an
    /// implicit entry the `:` is written too.
    fn place_key(
        &mut self,
        node: Node<'v>,
        column: usize,
    ) -> Result<(Placed<'v>, bool), EmitError> {
        let (text, stray_nan) = match node.content {
            Content::String(text) => (string_text(text)?, false),
            Content::Typed { text, stray_nan } => (text, stray_nan),
            Content::Sequence(_) | Content::Mapping(_) => {
                self.put("?")?;
                let placed = self.place(node, Slot::AfterIndicator { column })?;
                return Ok((placed, true));
            }
        };
        // The written key is `tag text` (or `text`); it is measured and
        // written piece by piece, never assembled.
        let tag = node.tag.as_deref();
        let explicit = tag
            .into_iter()
            .flat_map(|tag| tag.chars().chain(std::iter::once(' ')))
            .chain(text.chars())
            .nth(MAX_IMPLICIT_KEY_CHARS)
            .is_some();
        if explicit {
            self.put("?")?;
            self.inline_start(None, Slot::AfterIndicator { column })?;
            self.put_key(tag, &text)?;
            self.put("\n")?;
        } else {
            self.put_key(tag, &text)?;
            self.put(":")?;
        }
        Ok((Placed::Done { stray_nan }, explicit))
    }

    /// Appends what stands in front of a scalar, an empty collection or a
    /// literal header: the space after an indicator, then the tag.
    fn inline_start(&mut self, tag: Option<&str>, slot: Slot) -> Result<(), EmitError> {
        if slot != Slot::Root {
            self.put(" ")?;
        }
        if let Some(tag) = tag {
            self.put(tag)?;
            self.put(" ")?;
        }
        Ok(())
    }

    /// Writes an inline node and ends the line.
    fn line(&mut self, tag: Option<&str>, text: &str, slot: Slot) -> Result<(), EmitError> {
        self.inline_start(tag, slot)?;
        self.put(text)?;
        self.put("\n")
    }

    fn literal(&mut self, tag: Option<&str>, text: &str, slot: Slot) -> Result<(), EmitError> {
        self.inline_start(tag, slot)?;
        let base = match slot {
            Slot::Root => 0,
            Slot::AfterKey { column } | Slot::AfterIndicator { column } => column,
        };
        write_literal(
            self.out,
            text,
            base.saturating_add(self.options.indent()),
            self.options.limits().max_bytes(),
        )
    }

    /// Writes what precedes the first entry or item of a non-empty
    /// collection and returns its frame.
    fn open(
        &mut self,
        tag: Option<&str>,
        body: Body<'v>,
        slot: Slot,
    ) -> Result<Placed<'v>, EmitError> {
        let (column, compact) = match slot {
            Slot::Root => {
                if let Some(tag) = tag {
                    self.put(tag)?;
                    self.put("\n")?;
                }
                (0, false)
            }
            Slot::AfterKey { column } => {
                if let Some(tag) = tag {
                    self.put(" ")?;
                    self.put(tag)?;
                }
                self.put("\n")?;
                (column.saturating_add(self.options.indent()), false)
            }
            Slot::AfterIndicator { column } => {
                self.put(" ")?;
                if let Some(tag) = tag {
                    self.put(tag)?;
                    self.put("\n")?;
                }
                (column.saturating_add(INDICATOR_WIDTH), tag.is_none())
            }
        };
        Ok(Placed::Open(Frame {
            column,
            compact,
            is_key: false,
            stray_nan: false,
            key_stray_nan: false,
            body,
        }))
    }

    /// Indents the next entry or item of the innermost collection, unless it
    /// goes on the line already begun.
    fn begin_line(&mut self, column: usize) -> Result<(), EmitError> {
        let frame = self.stack.last_mut().ok_or(EmitError::Internal)?;
        if std::mem::take(&mut frame.compact) {
            return Ok(());
        }
        self.indentation(column)
    }

    fn indentation(&mut self, column: usize) -> Result<(), EmitError> {
        self.out.extend(std::iter::repeat_n(' ', column));
        self.check_output()
    }

    /// Appends one piece of output and checks the output budget.
    /// Writes a key's tag (with its separating space) and text.
    fn put_key(&mut self, tag: Option<&str>, text: &str) -> Result<(), EmitError> {
        if let Some(tag) = tag {
            self.put(tag)?;
            self.put(" ")?;
        }
        self.put(text)
    }

    fn put(&mut self, piece: &str) -> Result<(), EmitError> {
        self.out.push_str(piece);
        self.check_output()
    }

    fn check_output(&self) -> Result<(), EmitError> {
        if self.out.len() > self.options.limits().max_bytes() {
            return Err(EmitError::Limit(LimitKind::Bytes));
        }
        Ok(())
    }
}

/// The one-line form of a string.
fn string_text(text: &str) -> Result<String, EmitError> {
    let mut written = String::new();
    write_scalar(&mut written, ScalarValue::String(text))?;
    Ok(written)
}

/// Whether `number` is a `NaN` whose bits differ from those of `f64::NAN`.
fn is_stray_nan(number: &Number) -> bool {
    number
        .as_f64()
        .is_some_and(|x| x.is_nan() && x.to_bits() != f64::NAN.to_bits())
}

/// Fails when two keys of `map` are equal once every `NaN` in them is
/// `f64::NAN` (R343). The caller has walked every key, so their depth is
/// within the limit, and no mapping inside a key has such a pair.
///
/// A mapping with fewer than two entries cannot collide, so no copy is made
/// and nothing recurses.
fn check_key_collision(map: &Mapping) -> Result<(), EmitError> {
    if map.len() < 2 {
        return Ok(());
    }
    let mut seen = Mapping::new();
    for key in map.keys() {
        if seen.insert(normalised(key), Value::Null).is_some() {
            return Err(EmitError::DuplicateKey);
        }
    }
    Ok(())
}

/// A copy of `value` with every `NaN` replaced by `f64::NAN`.
///
/// It recurses, as the comparison and the drop of the copy do (R356). Call it
/// only on a value that has passed the depth limit.
fn normalised(value: &Value) -> Value {
    match value {
        Value::Number(number) if number.as_f64().is_some_and(f64::is_nan) => Value::from(f64::NAN),
        Value::Sequence(items) => Value::Sequence(items.iter().map(normalised).collect()),
        Value::Mapping(map) => Value::Mapping(
            map.iter()
                .map(|(key, entry)| (normalised(key), normalised(entry)))
                .collect(),
        ),
        Value::Tagged(tagged) => Value::from(Tagged::new(
            tagged.tag().clone(),
            normalised(tagged.value()),
        )),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::{Slot, Writer, check_key_collision, is_stray_nan, normalised, write_node};

    #[test]
    fn a_writer_without_an_open_collection_reports_internal() {
        let options = EmitOptions::new();
        let mut out = String::new();
        let mut nodes = 0;
        let mut writer = Writer {
            out: &mut out,
            options: &options,
            nodes: &mut nodes,
            stack: Vec::new(),
        };
        for error in [writer.close(), writer.begin_line(2)] {
            assert_eq!(error, Err(EmitError::Internal));
            let shown = error.map_err(|e| e.to_string());
            assert_eq!(shown, Err("internal invariant violated".to_owned()));
        }
    }
    use crate::yaml::emit::emit;
    use crate::yaml::emit::error::EmitError;
    use crate::yaml::emit::options::EmitOptions;
    use crate::yaml::error::LimitKind;
    use crate::yaml::limits::Limits;
    use crate::yaml::options::Options;
    use crate::yaml::stream::parse;
    use crate::yaml::value::{Mapping, Number, Tag, Tagged, Value};

    // The tests up to "Scalars and tags" below write no scalar and no tag:
    // their leaves are empty collections, so they exercise this module alone.

    fn seq(items: impl IntoIterator<Item = Value>) -> Value {
        Value::Sequence(items.into_iter().collect())
    }

    fn map(entries: impl IntoIterator<Item = (Value, Value)>) -> Value {
        Value::Mapping(entries.into_iter().collect())
    }

    fn tagged(tag: &str, value: Value) -> Value {
        Value::from(Tagged::new(Tag::new(tag), value))
    }

    fn empty_seq() -> Value {
        seq([])
    }

    fn empty_map() -> Value {
        map([])
    }

    fn limited(limits: Limits) -> EmitOptions {
        EmitOptions::new().with_limits(limits)
    }

    fn written(value: &Value) -> Result<String, EmitError> {
        emit(value, &EmitOptions::new())
    }

    fn in_slot(
        before: &str,
        value: &Value,
        slot: Slot,
        options: &EmitOptions,
    ) -> Result<String, EmitError> {
        let mut out = before.to_owned();
        write_node(&mut out, value, slot, options, &mut 0)?;
        Ok(out)
    }

    /// The value is accepted under `at`, the text parses back under the same
    /// limits, and under `past` it is the limit error `kind`.
    fn assert_boundary(value: &Value, at: Limits, past: Limits, kind: LimitKind) {
        let text = emit(value, &limited(at)).expect("accepted at the limit");
        let back = parse(&text, &Options::new().with_limits(at)).expect("parses at the limit");
        assert_eq!(&back, value);
        assert_eq!(emit(value, &limited(past)), Err(EmitError::Limit(kind)));
    }

    /// `[[[], {}], {}, {[[]]: [{}]}, {{}: {[]: []}}]`
    fn skeleton() -> Value {
        seq([
            seq([empty_seq(), empty_map()]),
            empty_map(),
            map([(seq([empty_seq()]), seq([empty_map()]))]),
            map([(empty_map(), map([(empty_seq(), empty_seq())]))]),
        ])
    }

    const SKELETON: &str = "\
- - []
  - {}
- {}
- ? - []
  : - {}
- ? {}
  : ? []
    : []
";

    #[test]
    fn empty_collections_are_inline() {
        assert_eq!(written(&empty_seq()).as_deref(), Ok("[]\n"));
        assert_eq!(written(&empty_map()).as_deref(), Ok("{}\n"));
    }

    #[test]
    fn block_layout_of_items_and_explicit_entries() {
        let value = skeleton();
        assert_eq!(written(&value).as_deref(), Ok(SKELETON));
        assert_eq!(parse(SKELETON, &Options::new()), Ok(value));
    }

    #[test]
    fn indicator_columns_do_not_depend_on_the_indent() {
        let options = EmitOptions::new().with_indent(8);
        assert_eq!(emit(&skeleton(), &options).as_deref(), Ok(SKELETON));
    }

    #[test]
    fn explicit_entries_keep_mapping_order() {
        let value = map([(empty_map(), empty_seq()), (empty_seq(), empty_map())]);
        assert_eq!(written(&value).as_deref(), Ok("? {}\n: []\n? []\n: {}\n"));
    }

    #[test]
    fn slots_place_nodes() {
        let options = EmitOptions::new().with_indent(4);
        let list = seq([empty_seq(), empty_map()]);
        let table = [
            ("", Slot::Root, "- []\n- {}\n"),
            (
                "k:",
                Slot::AfterKey { column: 0 },
                "k:\n    - []\n    - {}\n",
            ),
            (
                "  k:",
                Slot::AfterKey { column: 2 },
                "  k:\n      - []\n      - {}\n",
            ),
            (
                "  -",
                Slot::AfterIndicator { column: 2 },
                "  - - []\n    - {}\n",
            ),
        ];
        for (before, slot, after) in table {
            assert_eq!(in_slot(before, &list, slot, &options).as_deref(), Ok(after));
        }
        for slot in [
            Slot::AfterKey { column: 6 },
            Slot::AfterIndicator { column: 6 },
        ] {
            assert_eq!(
                in_slot("x:", &empty_map(), slot, &options).as_deref(),
                Ok("x: {}\n")
            );
        }
    }

    #[test]
    fn slot_bytes_count_all_of_out() {
        // The node and depth budgets fit the value alone.
        let options = limited(
            Limits::new()
                .with_max_nodes(2)
                .with_max_depth(2)
                .with_max_bytes(11),
        );
        let value = seq([empty_seq()]);
        let slot = Slot::AfterKey { column: 0 };
        assert_eq!(
            in_slot("123:", &value, slot, &options),
            Err(EmitError::Limit(LimitKind::Bytes))
        );
        assert_eq!(
            in_slot("12:", &value, slot, &options).as_deref(),
            Ok("12:\n  - []\n")
        );
    }

    #[test]
    fn writer_does_not_check_documents() {
        let options = limited(Limits::new().with_max_documents(0));
        assert_eq!(
            in_slot("", &empty_seq(), Slot::Root, &options).as_deref(),
            Ok("[]\n")
        );
    }

    #[test]
    fn node_limit_counts_every_collection() {
        // The root, the empty key and the empty value.
        let value = map([(empty_seq(), empty_map())]);
        assert_boundary(
            &value,
            Limits::new().with_max_nodes(3),
            Limits::new().with_max_nodes(2),
            LimitKind::Nodes,
        );
        assert_eq!(
            emit(&empty_seq(), &limited(Limits::new().with_max_nodes(0))),
            Err(EmitError::Limit(LimitKind::Nodes))
        );
    }

    #[test]
    fn depth_limit_counts_empty_collections_and_keys() {
        for value in [
            seq([seq([empty_seq()])]),
            map([(seq([empty_map()]), empty_seq())]),
            map([(empty_seq(), seq([empty_map()]))]),
        ] {
            assert_boundary(
                &value,
                Limits::new().with_max_depth(3),
                Limits::new().with_max_depth(2),
                LimitKind::Depth,
            );
        }
        assert_eq!(
            emit(&empty_seq(), &limited(Limits::new().with_max_depth(0))),
            Err(EmitError::Limit(LimitKind::Depth))
        );
    }

    #[test]
    fn byte_limit_counts_the_whole_output() {
        assert_boundary(
            &skeleton(),
            Limits::new().with_max_bytes(SKELETON.len()),
            Limits::new().with_max_bytes(SKELETON.len() - 1),
            LimitKind::Bytes,
        );
    }

    #[test]
    fn output_is_checked_after_each_piece() {
        for max in 0..SKELETON.len() {
            let options = limited(Limits::new().with_max_bytes(max));
            let mut out = String::new();
            assert_eq!(
                write_node(&mut out, &skeleton(), Slot::Root, &options, &mut 0),
                Err(EmitError::Limit(LimitKind::Bytes))
            );
            // Writing stops at the first piece past the limit; no piece here
            // is longer than the deepest indentation.
            assert!(SKELETON.starts_with(&out));
            assert!(out.len() > max && out.len() <= max + 4);
        }
    }

    #[test]
    fn output_is_checked_before_the_next_node() {
        let value = seq([empty_seq(), empty_seq(), tagged("!x", Value::Null)]);
        assert_eq!(written(&value), Err(EmitError::TaggedScalar));
        // The third `-` ends at byte 11.
        assert_eq!(
            emit(&value, &limited(Limits::new().with_max_bytes(10))),
            Err(EmitError::Limit(LimitKind::Bytes))
        );
        assert_eq!(
            emit(&value, &limited(Limits::new().with_max_bytes(11))),
            Err(EmitError::TaggedScalar)
        );
    }

    #[test]
    fn long_string_is_refused_before_it_is_written() {
        let options = limited(Limits::new().with_max_scalar_bytes(3));
        for value in [
            Value::from("abcd"),
            seq([Value::from("abcd")]),
            map([(Value::from("abcd"), empty_seq())]),
        ] {
            assert_eq!(
                emit(&value, &options),
                Err(EmitError::Limit(LimitKind::ScalarBytes))
            );
        }
    }

    #[test]
    fn inner_value_of_a_tag_is_judged_before_the_tag() {
        // The empty tag is unwritable, so these errors come before it is read.
        for inner in [
            Value::Null,
            Value::from(true),
            Value::from(1_i64),
            Value::from(1.5),
        ] {
            assert_eq!(
                written(&tagged("", inner.clone())),
                Err(EmitError::TaggedScalar)
            );
            assert_eq!(
                written(&seq([tagged("!x", inner.clone())])),
                Err(EmitError::TaggedScalar)
            );
            assert_eq!(
                written(&map([(tagged("!x", inner), empty_seq())])),
                Err(EmitError::TaggedScalar)
            );
        }
        for inner in [tagged("!b", Value::from("a")), tagged("", Value::Null)] {
            assert_eq!(
                written(&tagged("", inner.clone())),
                Err(EmitError::NestedTag)
            );
            assert_eq!(
                written(&map([(empty_seq(), tagged("!a", inner))])),
                Err(EmitError::NestedTag)
            );
        }
    }

    #[test]
    fn node_count_comes_before_the_tag_checks() {
        let options = limited(Limits::new().with_max_nodes(0));
        assert_eq!(
            emit(&tagged("!x", Value::Null), &options),
            Err(EmitError::Limit(LimitKind::Nodes))
        );
    }

    #[test]
    fn first_fault_in_document_order_wins() {
        let nested = tagged("!a", tagged("!b", empty_seq()));
        let scalar = tagged("!x", Value::Null);
        assert_eq!(
            written(&map([(nested.clone(), scalar.clone())])),
            Err(EmitError::NestedTag)
        );
        assert_eq!(
            written(&map([(scalar, nested.clone())])),
            Err(EmitError::TaggedScalar)
        );
        // A parent comes before its children.
        let options = limited(Limits::new().with_max_depth(0));
        assert_eq!(
            emit(&seq([nested]), &options),
            Err(EmitError::Limit(LimitKind::Depth))
        );
    }

    const DEEP: usize = 100_000;

    /// An empty sequence wrapped `DEEP` times by `wrap`.
    fn deep(wrap: fn(Value) -> Value) -> Value {
        (0..DEEP).fold(empty_seq(), |inner, _| wrap(inner))
    }

    #[test]
    fn deep_values_fail_on_depth() {
        let wraps: [fn(Value) -> Value; 3] = [
            |inner| Value::Sequence(vec![inner]),
            |inner| {
                let mut mapping = Mapping::new();
                mapping.insert(Value::Sequence(Vec::new()), inner);
                Value::Mapping(mapping)
            },
            // A key: it is never cloned or compared before the depth check.
            |inner| {
                let mut mapping = Mapping::new();
                mapping.insert(inner, Value::Sequence(Vec::new()));
                Value::Mapping(mapping)
            },
        ];
        for wrap in wraps {
            let value = deep(wrap);
            let result = written(&value);
            // Dropping the value recurses.
            std::mem::forget(value);
            assert_eq!(result, Err(EmitError::Limit(LimitKind::Depth)));
        }
    }

    #[test]
    fn raised_depth_is_capped_at_the_compose_cap() {
        let value = deep(|inner| Value::Sequence(vec![inner]));
        let result = emit(&value, &limited(Limits::new().with_max_depth(DEEP + 1)));
        std::mem::forget(value);
        assert_eq!(result, Err(EmitError::Limit(LimitKind::Depth)));
        // The cap itself is accepted.
        let cap = Limits::MAX_COMPOSE_DEPTH;
        let value = (1..cap).fold(empty_seq(), |inner, _| Value::Sequence(vec![inner]));
        let result = emit(&value, &limited(Limits::new().with_max_depth(DEEP + 1)));
        assert!(result == Ok(format!("{}[]\n", "- ".repeat(cap - 1))));
    }

    /// A `NaN` that differs from `f64::NAN` in its bits.
    fn stray_nan() -> Value {
        let x = f64::from_bits(f64::NAN.to_bits() ^ 1);
        assert!(x.is_nan());
        Value::from(x)
    }

    #[test]
    fn stray_nan_is_told_by_its_bits() {
        assert!(!is_stray_nan(&Number::from_f64(f64::NAN)));
        assert!(is_stray_nan(&Number::from_f64(-f64::NAN)));
        assert!(!is_stray_nan(&Number::from_f64(f64::INFINITY)));
        assert!(!is_stray_nan(&Number::from_i64(0)));
    }

    #[test]
    fn normalised_copy_replaces_nan_at_every_position() {
        let build = |nan: fn() -> Value| {
            tagged(
                "!t",
                seq([nan(), map([(seq([nan()]), nan())]), Value::from("s")]),
            )
        };
        let canonical = build(|| Value::from(f64::NAN));
        let stray = build(stray_nan);
        assert!(stray != canonical);
        assert!(normalised(&stray) == canonical);
    }

    #[test]
    fn keys_equal_after_normalisation_collide() {
        let plain = || Value::from(f64::NAN);
        let pairs = [
            (plain(), stray_nan()),
            (seq([plain()]), seq([stray_nan()])),
            (
                tagged("!t", seq([plain()])),
                tagged("!t", seq([stray_nan()])),
            ),
            // Mapping keys compare without regard to order.
            (
                map([(plain(), empty_seq()), (empty_map(), empty_map())]),
                map([(empty_map(), empty_map()), (stray_nan(), empty_seq())]),
            ),
        ];
        for (first, second) in pairs {
            let mapping: Mapping = [(first, Value::Null), (second, Value::Null)]
                .into_iter()
                .collect();
            assert_eq!(mapping.len(), 2);
            assert_eq!(check_key_collision(&mapping), Err(EmitError::DuplicateKey));
        }
        let distinct: Mapping = [(seq([stray_nan()]), Value::Null), (plain(), Value::Null)]
            .into_iter()
            .collect();
        assert_eq!(check_key_collision(&distinct), Ok(()));
    }

    // Scalars and tags: from here on the tests also rely on the modules
    // `scalar`, `block` and `tag`.

    fn text(value: &str) -> Value {
        Value::from(value)
    }

    fn int(value: i64) -> Value {
        Value::from(value)
    }

    fn nan() -> Value {
        Value::from(f64::NAN)
    }

    const EXAMPLE: &str = "\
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
";

    fn example() -> Value {
        map([
            (text("name"), text("demo")),
            (text("ports"), seq([int(80), int(443)])),
            (
                text("steps"),
                seq([
                    map([
                        (text("name"), text("build")),
                        (text("script"), text("echo one\necho two")),
                    ]),
                    seq([int(1), int(2)]),
                ]),
            ),
            (
                seq([text("complex"), text("key")]),
                map([(text("first"), int(1)), (text("second"), empty_map())]),
            ),
            (
                text("ref"),
                tagged("!reference", seq([text(".base"), text("script")])),
            ),
            (
                text("list"),
                seq([tagged("!set", map([(text("a"), Value::Null)]))]),
            ),
        ])
    }

    #[test]
    fn layout_example_of_the_specification() {
        assert_eq!(written(&example()).as_deref(), Ok(EXAMPLE));
        assert_eq!(parse(EXAMPLE, &Options::new()), Ok(example()));
    }

    #[test]
    fn tags_are_placed_by_position() {
        let list = || seq([empty_seq()]);
        let table = [
            (tagged("!t", list()), "!t\n- []\n"),
            (tagged("!t", empty_seq()), "!t []\n"),
            (tagged("!t", empty_map()), "!t {}\n"),
            (tagged("!t", text("x")), "!t x\n"),
            (tagged("!t", text("5")), "!t '5'\n"),
            (tagged("!t", text("a\nb")), "!t |-\n  a\n  b\n"),
            (seq([tagged("!t", list())]), "- !t\n  - []\n"),
            (seq([tagged("!t", empty_seq())]), "- !t []\n"),
            (map([(text("k"), tagged("!t", list()))]), "k: !t\n  - []\n"),
            (map([(text("k"), tagged("!t", text("v")))]), "k: !t v\n"),
            (map([(tagged("!t", text("k")), int(1))]), "!t k: 1\n"),
            (
                map([(tagged("!t", list()), tagged("!u", list()))]),
                "? !t\n  - []\n: !u\n  - []\n",
            ),
            (map([(tagged("!t", empty_seq()), int(1))]), "? !t []\n: 1\n"),
        ];
        for (value, expected) in table {
            assert_eq!(written(&value).as_deref(), Ok(expected));
            assert_eq!(parse(expected, &Options::new()), Ok(value));
        }
    }

    #[test]
    fn literal_content_columns() {
        let options = EmitOptions::new().with_indent(4);
        let block = || text("a\nb");
        let table = [
            (block(), "|-\n    a\n    b\n"),
            (seq([block()]), "- |-\n    a\n    b\n"),
            (seq([seq([block()])]), "- - |-\n      a\n      b\n"),
            (
                map([(text("k"), map([(text("l"), block())]))]),
                "k:\n    l: |-\n        a\n        b\n",
            ),
            (map([(empty_seq(), block())]), "? []\n: |-\n    a\n    b\n"),
            // A key is never a literal block, explicit or not.
            (map([(block(), int(1))]), "\"a\\nb\": 1\n"),
            (
                map([(seq([block()]), int(1))]),
                "? - |-\n      a\n      b\n: 1\n",
            ),
        ];
        for (value, expected) in table {
            assert_eq!(emit(&value, &options).as_deref(), Ok(expected));
            assert_eq!(parse(expected, &Options::new()), Ok(value));
        }
        let off = options.with_block_scalars(false);
        assert_eq!(emit(&block(), &off).as_deref(), Ok("\"a\\nb\"\n"));
    }

    #[test]
    fn implicit_key_is_at_most_1024_characters() {
        // Two bytes per character: characters are counted, not bytes.
        let plain = |chars: usize| "\u{e9}".repeat(chars);
        // A leading space forces quotes; `chars` is the quoted length.
        let spaced = |chars: usize| format!(" {}", "a".repeat(chars - 3));
        let table = [
            (text(&plain(1024)), format!("{}: 1\n", plain(1024))),
            (text(&plain(1025)), format!("? {}\n: 1\n", plain(1025))),
            // The quotes count.
            (text(&spaced(1024)), format!("'{}': 1\n", spaced(1024))),
            (text(&spaced(1025)), format!("? '{}'\n: 1\n", spaced(1025))),
            // The tag and the space after it count.
            (
                tagged("!t", text(&plain(1021))),
                format!("!t {}: 1\n", plain(1021)),
            ),
            (
                tagged("!t", text(&plain(1022))),
                format!("? !t {}\n: 1\n", plain(1022)),
            ),
        ];
        for (key, expected) in table {
            let value = map([(key, int(1))]);
            assert_eq!(written(&value), Ok(expected.clone()));
            assert_eq!(parse(&expected, &Options::new()), Ok(value.clone()));
            // The same at a compact position.
            let nested = seq([value]);
            let out = written(&nested).expect("written");
            assert_eq!(parse(&out, &Options::new()), Ok(nested));
        }
    }

    #[test]
    fn node_limit_counts_scalars_and_not_tags() {
        let value = map([(text("k"), tagged("!t", seq([int(1)])))]);
        assert_boundary(
            &value,
            Limits::new().with_max_nodes(4),
            Limits::new().with_max_nodes(3),
            LimitKind::Nodes,
        );
    }

    #[test]
    fn depth_limit_does_not_count_tags() {
        let value = tagged("!t", seq([tagged("!u", map([(int(1), int(2))]))]));
        assert_boundary(
            &value,
            Limits::new().with_max_depth(2),
            Limits::new().with_max_depth(1),
            LimitKind::Depth,
        );
    }

    #[test]
    fn scalar_limit_counts_the_decoded_text() {
        let table = [
            // The string itself, before quoting, escaping and indentation.
            (text("abcde"), 5),
            (text(" '' "), 4),
            (text("\u{7}\t\u{e9}"), 4),
            (text("ab\ncd"), 5),
            // The written text of the other scalars.
            (Value::Null, 4),
            (Value::from(true), 4),
            (Value::from(false), 5),
            (int(-1234), 5),
            (Value::from(u64::MAX), 20),
            (Value::from(1.5), 3),
            (Value::from(f64::NEG_INFINITY), 5),
        ];
        for (scalar, len) in table {
            for value in [
                scalar.clone(),
                seq([scalar.clone()]),
                map([(scalar.clone(), empty_seq())]),
                map([(empty_seq(), scalar.clone())]),
            ] {
                assert_boundary(
                    &value,
                    Limits::new().with_max_scalar_bytes(len),
                    Limits::new().with_max_scalar_bytes(len - 1),
                    LimitKind::ScalarBytes,
                );
            }
        }
    }

    #[test]
    fn scalar_limit_counts_the_written_tag() {
        let table = [
            ("!abcdef", 7),
            // Written `!a%20b`.
            ("!a b", 6),
            // Written `!!binary`.
            ("tag:yaml.org,2002:binary", 8),
            // Written `!<x:abc>`.
            ("x:abc", 8),
        ];
        for (tag, len) in table {
            assert_boundary(
                &tagged(tag, empty_seq()),
                Limits::new().with_max_scalar_bytes(len),
                Limits::new().with_max_scalar_bytes(len - 1),
                LimitKind::ScalarBytes,
            );
        }
    }

    #[test]
    fn an_over_long_unwritable_tag_is_unsupported_not_over_the_limit() {
        let options = limited(Limits::new().with_max_scalar_bytes(4));
        // A space is not legal verbatim; a core name has no written form
        // under the core prefix.
        for tag in [
            format!("x:{} ", "a".repeat(100)),
            "tag:yaml.org,2002:str".to_owned(),
        ] {
            assert_eq!(
                emit(&tagged(&tag, empty_seq()), &options),
                Err(EmitError::UnsupportedTag)
            );
        }
    }

    #[test]
    fn the_limit_judges_the_written_tag_not_the_resolved_one() {
        // 24 bytes resolved and 8 written, as `!!binary`.
        let shorter = tagged("tag:yaml.org,2002:binary", empty_seq());
        let options = limited(Limits::new().with_max_scalar_bytes(8));
        assert_eq!(emit(&shorter, &options).as_deref(), Ok("!!binary []\n"));
        // 101 bytes resolved and 301 written: each space takes three.
        let longer = tagged(&format!("!{}", " ".repeat(100)), empty_seq());
        let at = limited(Limits::new().with_max_scalar_bytes(301));
        assert!(emit(&longer, &at).is_ok());
        let past = limited(Limits::new().with_max_scalar_bytes(300));
        assert_eq!(
            emit(&longer, &past),
            Err(EmitError::Limit(LimitKind::ScalarBytes))
        );
    }

    #[test]
    fn tag_checks_come_before_the_depth() {
        let options = limited(Limits::new().with_max_depth(0).with_max_scalar_bytes(0));
        assert_eq!(
            emit(&tagged("", empty_seq()), &options),
            Err(EmitError::UnsupportedTag)
        );
        assert_eq!(
            emit(&tagged("!t", empty_seq()), &options),
            Err(EmitError::Limit(LimitKind::ScalarBytes))
        );
    }

    #[test]
    fn byte_limit_covers_scalars_tags_and_literals() {
        for max in 0..EXAMPLE.len() {
            assert_eq!(
                emit(&example(), &limited(Limits::new().with_max_bytes(max))),
                Err(EmitError::Limit(LimitKind::Bytes))
            );
        }
        assert_boundary(
            &example(),
            Limits::new().with_max_bytes(EXAMPLE.len()),
            Limits::new().with_max_bytes(EXAMPLE.len() - 1),
            LimitKind::Bytes,
        );
    }

    #[test]
    fn colliding_nan_keys_are_a_duplicate_key() {
        let colliding = || map([(nan(), int(1)), (stray_nan(), int(2))]);
        let table = [
            colliding(),
            map([(seq([nan()]), int(1)), (seq([stray_nan()]), int(2))]),
            // A `NaN` that is a value inside a key counts too.
            map([
                (map([(text("x"), nan())]), int(1)),
                (map([(text("x"), stray_nan())]), int(2)),
            ]),
            map([
                (seq([seq([text("x")]), seq([nan()])]), int(1)),
                (seq([seq([text("x")]), seq([stray_nan()])]), int(2)),
            ]),
            // Inside a value, and inside a key.
            seq([colliding()]),
            map([(colliding(), int(1))]),
        ];
        for value in table {
            assert_eq!(written(&value), Err(EmitError::DuplicateKey));
        }
    }

    #[test]
    fn lone_stray_nan_and_nan_values_are_written() {
        let table = [
            (map([(stray_nan(), int(1))]), ".nan: 1\n"),
            (
                map([(int(1), stray_nan()), (int(2), stray_nan())]),
                "1: .nan\n2: .nan\n",
            ),
            (seq([stray_nan(), stray_nan()]), "- .nan\n- .nan\n"),
        ];
        for (value, expected) in table {
            assert_eq!(written(&value).as_deref(), Ok(expected));
        }
    }

    #[test]
    fn one_entry_mapping_needs_no_collision_check() {
        // The key and its mapping reach the depth cap.
        const LEVELS: usize = Limits::MAX_COMPOSE_DEPTH - 1;
        let emit_on_a_small_stack = || {
            let key = (0..LEVELS).fold(stray_nan(), |inner, _| Value::Sequence(vec![inner]));
            let value = map([(key, int(1))]);
            let options = limited(Limits::new().with_max_depth(LEVELS + 1));
            let result = emit(&value, &options);
            // Dropping the value recurses.
            std::mem::forget(value);
            result
        };
        let result = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(emit_on_a_small_stack)
            .expect("thread started")
            .join()
            .expect("thread finished");
        assert!(result == Ok(format!("? {}.nan\n: 1\n", "- ".repeat(LEVELS))));
    }

    #[test]
    fn duplicate_key_is_raised_when_its_mapping_is_complete() {
        let later = tagged("!x", Value::Null);
        let inside = map([
            (nan(), int(1)),
            (stray_nan(), int(2)),
            (int(3), later.clone()),
        ]);
        assert_eq!(written(&inside), Err(EmitError::TaggedScalar));
        let after = seq([map([(nan(), int(1)), (stray_nan(), int(2))]), later]);
        assert_eq!(written(&after), Err(EmitError::DuplicateKey));
    }

    #[test]
    fn depth_is_checked_before_duplicate_keys() {
        let value = map([(seq([nan()]), int(1)), (seq([stray_nan()]), int(2))]);
        assert_eq!(
            emit(&value, &limited(Limits::new().with_max_depth(1))),
            Err(EmitError::Limit(LimitKind::Depth))
        );
    }
}
