//! Public API tests: every item is imported from the crate root.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use pawells_core::yaml::{
    Document, Documents, DuplicateKeys, EmitError, EmitOptions, EncodingKind, EntryRef, Event,
    EventKind, Events, LimitKind, Limits, LineIndex, Location, Mapping, MappingRef, NodeKind,
    NodeRef, Number, Options, Path, Position, ScalarRef, ScalarStyle, Segment, SemanticKind,
    SequenceRef, Span, Stream, SyntaxKind, Tag, Tagged, TokenKind, TokenRef, Value, YamlError,
    emit, emit_all, parse, parse_all,
};

fn opts() -> Options {
    Options::new()
}

fn doc0(stream: &Stream) -> Document<'_> {
    stream.documents().next().expect("one document")
}

fn site(text: &str, span: Option<Span>) -> Option<&str> {
    span.and_then(|s| s.slice(text))
}

/// Names every exported item, so a rename or removal fails to compile here.
#[test]
fn every_item_is_at_the_crate_root() {
    macro_rules! name {
        ($($t:ty),* $(,)?) => {
            $(assert!(!std::any::type_name::<$t>().is_empty());)*
        };
    }
    name!(
        DuplicateKeys,
        EmitError,
        EmitOptions,
        EncodingKind,
        EventKind,
        LimitKind,
        LineIndex,
        Limits,
        Location,
        Mapping,
        NodeKind,
        Number,
        Position,
        ScalarStyle,
        Segment,
        SemanticKind,
        SyntaxKind,
        Tag,
        Tagged,
        TokenKind,
        YamlError,
        Documents<'static>,
        EntryRef<'static>,
        Event,
        Events<'static>,
        MappingRef<'static>,
        NodeRef<'static>,
        ScalarRef<'static>,
        SequenceRef<'static>,
        TokenRef<'static>,
    );
    let _ = (emit, emit_all);
}

#[test]
fn stream_is_lossless_and_reports_positions() {
    for text in [
        "",
        "# only a comment\n",
        "a: 1\r\nb: [x, y] # c\r\n",
        "\u{feff}a: 1",
        "---\n- a\n...\n--- b\n",
    ] {
        let stream = Stream::parse(text, &opts()).expect("parses");
        assert_eq!(stream.text(), text, "identity of {text:?}");
    }
    let stream = Stream::parse("a: 1\nb: 2\n", &opts()).expect("parses");
    assert_eq!(stream.position(5), Position::new(2, 1));
    assert_eq!(stream.position(99), Position::new(3, 1));
    assert_eq!(stream.documents().count(), 1);
    let comment_only = Stream::parse("# c\n", &opts()).expect("parses");
    assert_eq!(comment_only.documents().count(), 0);
    let two = Stream::parse("a\n---\nb\n", &opts()).expect("parses");
    assert_eq!(two.documents().count(), 2);
}

#[test]
fn from_slice_checks_encoding() {
    assert!(Stream::from_slice(b"a: 1\n", &opts()).is_ok());
    assert!(Stream::from_slice(b"\xef\xbb\xbfa: 1\n", &opts()).is_ok());
    let kind = |bytes: &[u8]| match Stream::from_slice(bytes, &opts()) {
        Err(YamlError::Encoding { kind }) => Some(kind),
        _ => None,
    };
    assert_eq!(kind(b"a: \xff\n"), Some(EncodingKind::InvalidUtf8));
    assert_eq!(kind(&[0xff, 0xfe, b'a', 0]), Some(EncodingKind::Utf16));
    assert_eq!(kind(&[0xfe, 0xff, 0, b'a']), Some(EncodingKind::Utf16));
    assert_eq!(
        kind(&[0xff, 0xfe, 0, 0, b'a', 0, 0, 0]),
        Some(EncodingKind::Utf32)
    );
    assert_eq!(
        kind(&[0, 0, 0xfe, 0xff, 0, 0, 0, b'a']),
        Some(EncodingKind::Utf32)
    );
}

#[test]
fn limits_apply_to_parse() {
    let small = Options::new().with_limits(Limits::new().with_max_bytes(4));
    assert!(matches!(
        Stream::parse("a: 1234\n", &small),
        Err(YamlError::Limit {
            limit: LimitKind::Bytes,
            ..
        })
    ));
}

#[test]
fn events_have_spans_and_balance() {
    let stream = Stream::parse("a: [1, 2]\n", &opts()).expect("parses");
    let events: Vec<Event> = stream.events().expect("projects").collect();
    assert!(matches!(
        events.first().map(|e| e.kind),
        Some(EventKind::StreamStart)
    ));
    assert!(matches!(
        events.last().map(|e| e.kind),
        Some(EventKind::StreamEnd)
    ));
    let starts = events
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                EventKind::MappingStart { .. } | EventKind::SequenceStart { .. }
            )
        })
        .count();
    let ends = events
        .iter()
        .filter(|e| matches!(e.kind, EventKind::MappingEnd | EventKind::SequenceEnd))
        .count();
    assert_eq!(starts, 2);
    assert_eq!(starts, ends);
}

#[test]
fn root_directives_and_value() {
    let text = "%YAML 1.2\n---\na: 1\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    assert_eq!(doc.directives().count(), 1);
    let root = doc.root().expect("root");
    assert_eq!(root.kind(), NodeKind::BlockMapping);
    assert_eq!(root.text(), "a: 1");
    assert!(root.parent().is_some());
    let value = doc.value().expect("composes");
    assert_eq!(
        value.as_mapping().and_then(|m| m.get_str("a")),
        Some(&Value::from(1_i64))
    );
    let empty = Stream::parse("---\n", &opts()).expect("parses");
    assert!(doc0(&empty).root().is_none());
    assert_eq!(doc0(&empty).value().expect("composes"), Value::Null);
    let anchored = Stream::parse("--- &a\n", &opts()).expect("parses");
    assert!(doc0(&anchored).root().is_some());
}

/// R224 to R226: `---` has no root, yet the empty path reaches its empty node.
#[test]
fn the_empty_path_of_a_document_without_a_root_is_its_empty_node() {
    let stream = Stream::parse("---\n", &opts()).expect("parses");
    let doc = doc0(&stream);
    assert!(doc.root().is_none());
    let node = doc.get(&Path::root()).expect("the empty node");
    assert!(node.is_empty());
    assert_eq!(node.span(), Span::new(3, 3));
    assert_eq!(doc.span_of(&Path::root()), Some(Span::new(3, 3)));
    assert!(doc.get(&Path::root().key("a")).is_none());
    assert!(doc.span_of(&Path::root().index(0)).is_none());
}

#[test]
fn a_scalar_under_an_unknown_tag_is_a_string() {
    let tagged =
        |tag: &str, value: Value| Value::Tagged(Box::new(Tagged::new(Tag::new(tag), value)));
    for (text, tag, content) in [
        ("!x 3", "!x", "3"),
        ("!x -1.5", "!x", "-1.5"),
        ("!x true", "!x", "true"),
        ("!x null", "!x", "null"),
        ("!x ~", "!x", "~"),
        ("!x", "!x", ""),
        ("!x '3'", "!x", "3"),
        ("!<tag:example.com,2000:t> 3", "tag:example.com,2000:t", "3"),
        ("!!timestamp 3", "tag:yaml.org,2002:timestamp", "3"),
    ] {
        let value = parse(text, &opts()).expect("composes");
        assert_eq!(value, tagged(tag, Value::from(content)), "{text:?}");
    }
    // Only a tagged scalar loses its type: the items of a tagged collection are
    // typed as usual.
    assert_eq!(
        parse("!x [3, true, null]", &opts()).expect("composes"),
        tagged(
            "!x",
            Value::Sequence(vec![Value::from(3_i64), Value::Bool(true), Value::Null])
        )
    );
}

/// R313: from text, the scalar payload of `!Variant payload` is a string, so
/// the tagged form expresses only payloads that accept one.
#[cfg(feature = "yaml-serde")]
#[test]
fn a_tagged_scalar_enum_payload_is_a_string() {
    use pawells_core::yaml::{Category, DataKind, from_str, from_value};

    #[derive(Debug, PartialEq, serde::Deserialize)]
    enum Action {
        Retry(u32),
        Offset(i64),
        Ratio(f64),
        Name(String),
        Force(bool),
        Limit(Option<String>),
        Count(Option<u32>),
        Flag(Option<bool>),
        Scale(Option<f64>),
        Nothing(Option<()>),
        Unit(()),
        Pair(u32, bool),
        Items(Option<Vec<u8>>),
        Stop,
    }

    let mismatch = |text: &str, expected: Category| {
        let error = from_str::<Action>(text).expect_err(text);
        assert_eq!(
            error.kind(),
            Some(DataKind::TypeMismatch {
                expected: Some(expected),
                found: Category::String,
            }),
            "{text:?}"
        );
    };
    for text in ["!Stop", "!Stop ~", "!Stop null"] {
        mismatch(text, Category::Null);
    }
    mismatch("!Force true", Category::Boolean);
    mismatch("!Retry 3", Category::Integer);
    mismatch("!Offset -3", Category::Integer);
    mismatch("!Ratio 1.5", Category::Float);
    mismatch("!Ratio 5", Category::Float);
    for payload in ["", " ~", " null", " 3"] {
        mismatch(&format!("!Count{payload}"), Category::Integer);
        mismatch(&format!("!Flag{payload}"), Category::Boolean);
        mismatch(&format!("!Scale{payload}"), Category::Float);
        mismatch(&format!("!Nothing{payload}"), Category::Null);
        mismatch(&format!("!Unit{payload}"), Category::Null);
    }

    let read = |text: &str| from_str::<Action>(text).expect(text);
    assert_eq!(read("!Name 3"), Action::Name("3".to_owned()));
    for (payload, content) in [("", ""), (" ~", "~"), (" null", "null")] {
        assert_eq!(
            read(&format!("!Limit{payload}")),
            Action::Limit(Some(content.to_owned()))
        );
        assert_eq!(
            read(&format!("!Name{payload}")),
            Action::Name(content.to_owned())
        );
    }
    // A tagged collection payload is read by kind, with typed items.
    assert_eq!(read("!Pair [3, true]"), Action::Pair(3, true));
    // So an `Option` of a collection can be some; a scalar never makes it none.
    assert_eq!(read("!Items [1, 2]"), Action::Items(Some(vec![1, 2])));
    assert_eq!(read("!Items []"), Action::Items(Some(Vec::new())));
    mismatch("!Items ~", Category::Sequence);

    // The forms to write instead.
    assert_eq!(read("Stop"), Action::Stop);
    assert_eq!(read("Stop: ~"), Action::Stop);
    assert_eq!(read("Retry: 3"), Action::Retry(3));
    assert_eq!(read("Offset: -3"), Action::Offset(-3));
    assert_eq!(read("Ratio: 1.5"), Action::Ratio(1.5));
    assert_eq!(read("Force: true"), Action::Force(true));
    assert_eq!(read("Limit: ~"), Action::Limit(None));
    assert_eq!(read("Count: ~"), Action::Count(None));
    assert_eq!(read("Count: 3"), Action::Count(Some(3)));
    assert_eq!(read("Flag: false"), Action::Flag(Some(false)));
    assert_eq!(read("Scale: 2.5"), Action::Scale(Some(2.5)));
    assert_eq!(read("Nothing: ~"), Action::Nothing(None));
    assert_eq!(read("Unit: ~"), Action::Unit(()));

    // A `Value` keeps the type of the tagged inner value.
    let from = |tag: &str, inner: Value| {
        let value = Value::Tagged(Box::new(Tagged::new(Tag::new(tag), inner)));
        from_value::<Action>(&value).expect(tag)
    };
    assert_eq!(from("!Retry", Value::from(3_i64)), Action::Retry(3));
    assert_eq!(from("!Stop", Value::Null), Action::Stop);
    assert_eq!(from("!Limit", Value::Null), Action::Limit(None));
}

#[test]
fn node_views_expose_collections_scalars_and_tokens() {
    let text = "# lead\nname: \"a\\tb\" # trail\nlist:\n  - 1\n  - &x two\nflow: {k: v}\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let mapping = doc.root().expect("root").as_mapping().expect("mapping");
    let entries: Vec<_> = mapping.entries().collect();
    assert_eq!(entries.len(), 3);
    let first = entries.first().expect("entry");
    let key = first.key().expect("key").as_scalar().expect("scalar key");
    assert_eq!(key.style(), ScalarStyle::Plain);
    assert_eq!(key.decode().expect("decodes"), "name");
    let value = first.value().expect("value").as_scalar().expect("scalar");
    assert_eq!(value.style(), ScalarStyle::DoubleQuoted);
    assert_eq!(value.raw(), "\"a\\tb\"");
    assert_eq!(value.decode().expect("decodes"), "a\tb");
    assert_eq!(first.leading_comments().len(), 1);
    assert_eq!(first.trailing_comment().map(|t| t.text()), Some("# trail"));
    assert_eq!(
        first.trailing_comment().map(|t| t.kind()),
        Some(TokenKind::Comment)
    );
    let list = entries.get(1).and_then(|e| e.value()).expect("list");
    let seq = list.as_sequence().expect("sequence");
    assert_eq!(seq.items().count(), 2);
    let two = seq.get(1).expect("item");
    assert_eq!(two.text(), "two");
    assert!(two.properties().is_some());
    let flow = entries.get(2).and_then(|e| e.value()).expect("flow");
    assert_eq!(flow.kind(), NodeKind::FlowMapping);
    assert!(
        flow.tokens()
            .any(|t| t.kind() == TokenKind::FlowMappingStart)
    );
    assert!(flow.as_scalar().is_none() && flow.as_sequence().is_none());
    assert!(mapping.node().children().count() >= 3);
}

#[test]
fn block_scalar_decodes_with_enclosing_indent() {
    let text = "a:\n  b: |\n    x\n    y\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let node = doc.get(&Path::root().key("a").key("b")).expect("explicit");
    let decoded = node.as_scalar().expect("scalar").decode();
    assert_eq!(decoded.expect("decodes"), "x\ny\n");
}

#[test]
fn get_and_span_of_through_explicit_entries() {
    let text = "jobs:\n  build:\n    script: [a, b]\n  empty:\nitems:\n  - x\n  - y: 1\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let b = Path::root().key("jobs").key("build").key("script").index(1);
    assert_eq!(doc.get(&b).map(|n| n.text()), Some("b"));
    assert_eq!(site(text, doc.span_of(&b)), Some("b"));
    let y = Path::root().key("items").index(1).key("y");
    assert_eq!(doc.get(&y).map(|n| n.text()), Some("1"));
    assert_eq!(
        doc.get(&Path::root()).map(|n| n.kind()),
        Some(NodeKind::BlockMapping)
    );
    let empty = doc
        .get(&Path::root().key("jobs").key("empty"))
        .expect("empty value");
    assert!(empty.is_empty());
    for missing in [
        Path::root().key("nope"),
        Path::root().key("items").index(5),
        Path::root().key("jobs").index(0),
        Path::root().index(0),
        Path::root().key("items").key("x"),
    ] {
        assert!(doc.get(&missing).is_none());
        assert!(doc.span_of(&missing).is_none());
    }
}

#[test]
fn quoted_and_escaped_keys_match_by_decoded_text() {
    let text = "'a b': 1\n\"c\\td\": 2\n? plain\n: 3\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let get = |key: &str| doc.get(&Path::root().key(key)).map(|n| n.text());
    assert_eq!(get("a b"), Some("1"));
    assert_eq!(get("c\td"), Some("2"));
    assert_eq!(get("plain"), Some("3"));
}

#[test]
fn span_of_reports_the_outermost_written_site_through_aliases() {
    let text = "base: &b\n  x: 1\n  y: {z: 2}\nuse: *b\nnested:\n  - *b\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let alias = Path::root().key("use");
    assert_eq!(doc.get(&alias).map(|n| n.kind()), Some(NodeKind::Alias));
    assert_eq!(site(text, doc.span_of(&alias)), Some("*b"));
    let through = Path::root().key("use").key("y").key("z");
    assert!(doc.get(&through).is_none());
    assert_eq!(site(text, doc.span_of(&through)), Some("*b"));
    let item = Path::root().key("nested").index(0).key("x");
    assert!(doc.get(&item).is_none());
    assert_eq!(site(text, doc.span_of(&item)), Some("*b"));
    assert!(doc.span_of(&Path::root().key("use").key("w")).is_none());
}

#[test]
fn span_of_reports_the_merge_source_for_merged_entries() {
    let text =
        "a: &a {x: 1, y: 1}\nb: &b {y: 2, z: 2}\nc:\n  <<: [*a, *b]\n  w: 3\nd:\n  <<: {q: 1}\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let at = |path: Path| (doc.get(&path).is_some(), site(text, doc.span_of(&path)));
    assert_eq!(at(Path::root().key("c").key("w")), (true, Some("3")));
    assert_eq!(at(Path::root().key("c").key("x")), (false, Some("*a")));
    assert_eq!(at(Path::root().key("c").key("y")), (false, Some("*a")));
    assert_eq!(at(Path::root().key("c").key("z")), (false, Some("*b")));
    assert_eq!(at(Path::root().key("d").key("q")), (false, Some("{q: 1}")));
    assert_eq!(at(Path::root().key("c").key("nope")), (false, None));
    let off = Options::new().with_merge_keys(false);
    let stream = Stream::parse(text, &off).expect("parses");
    let doc = doc0(&stream);
    assert!(doc.span_of(&Path::root().key("c").key("x")).is_none());
}

#[test]
fn merge_through_nested_sources_and_self_reference_terminate() {
    let text = "a: &a {x: 1}\nb: &b {<<: *a}\nc: {<<: *b}\nloop: &l {<<: *l}\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    assert_eq!(
        site(text, doc.span_of(&Path::root().key("c").key("x"))),
        Some("*b")
    );
    assert!(doc.span_of(&Path::root().key("loop").key("x")).is_none());
}

/// The value the composed document holds at `path`.
fn composed_at<'v>(value: &'v Value, path: &Path) -> Option<&'v Value> {
    path.segments()
        .iter()
        .try_fold(value, |value, segment| match segment {
            Segment::Key(key) => value.as_mapping()?.get_str(key),
            Segment::Index(index) => value.as_sequence()?.get(*index),
        })
}

/// Asserts that `span_of` finds a merged path exactly when the composed value
/// holds it, and that every found one is at the site `expected`.
fn assert_merged(text: &str, expected: &str, present: &[Path], absent: &[Path]) {
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let value = doc.value().expect("composes");
    for path in present {
        assert!(composed_at(&value, path).is_some(), "{text:?}");
        assert!(doc.get(path).is_none(), "{text:?}");
        assert_eq!(site(text, doc.span_of(path)), Some(expected), "{text:?}");
    }
    for path in absent {
        assert!(composed_at(&value, path).is_none(), "{text:?}");
        assert!(doc.span_of(path).is_none(), "{text:?}");
    }
}

#[test]
fn span_of_follows_an_alias_to_a_sequence_of_merge_sources() {
    let k = || Path::root().key("c").key("k");
    let c = |key: &str| Path::root().key("c").key(key);
    // Items written in place; the first item wins.
    let text = "s: &s\n  - {k: {one: 1}, a: 1}\n  - {k: {two: 2}, b: 2}\nc:\n  <<: *s\n";
    assert_merged(
        text,
        "*s",
        &[k(), k().key("one"), c("a"), c("b")],
        &[k().key("two"), c("nope")],
    );
    // Items that are aliases, in a flow host.
    let text = "a: &a {k: {one: 1}}\nb: &b {k: {two: 2}, z: 0}\ns: &s [*a, *b]\nc: {<<: *s}\n";
    assert_merged(text, "*s", &[k().key("one"), c("z")], &[k().key("two")]);
    // A merge nested in the first item beats an explicit key of the second.
    let text = "n: &n {k: {nested: 1}}\ns: &s [{<<: *n}, {k: {explicit: 2}}]\nc: {<<: *s}\n";
    assert_merged(text, "*s", &[k().key("nested")], &[k().key("explicit")]);
    // The first source and the host merge the same sequence: it keeps its
    // precedence over the later source of the first one.
    let text = "s: &s [{k: {s: 1}}]\nz: &z {k: {z: 1}, w: 1}\nx: &x {<<: *s, <<: *z}\n\
                c: {<<: *x, <<: *s}\n";
    assert_merged(text, "*x", &[k().key("s"), c("w")], &[k().key("z")]);
}

#[test]
fn an_aliased_merge_sequence_keeps_the_outermost_site_and_explicit_entries() {
    let k = || Path::root().key("c").key("k");
    let base = "s: &s [{p: 1}, {k: {one: 1}}]\nm: &m {<<: *s}\n";
    assert_merged(&format!("{base}c: {{<<: *m}}\n"), "*m", &[k()], &[]);
    assert_merged(
        &format!("{base}c: {{<<: [{{<<: *s}}]}}\n"),
        "{<<: *s}",
        &[k()],
        &[],
    );
    // Several mappings merge the same sequence: the first source still wins.
    assert_merged(
        &format!("{base}c: {{<<: [{{<<: *s}}, {{<<: *s}}, {{k: {{late: 1}}}}]}}\n"),
        "{<<: *s}",
        &[k().key("one")],
        &[k().key("late")],
    );

    let text = format!("{base}c: {{<<: *s, k: {{host: 1}}}}\n");
    let stream = Stream::parse(&text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let host = doc.get(&k().key("host")).map(|n| n.text());
    assert_eq!(host, Some("1"), "the explicit entry wins");
    assert!(doc.span_of(&k().key("one")).is_none());

    let off = Options::new().with_merge_keys(false);
    let text = format!("{base}c: {{<<: *s}}\n");
    let stream = Stream::parse(&text, &off).expect("parses");
    assert!(doc0(&stream).span_of(&k()).is_none());
}

#[test]
fn a_self_referencing_merge_sequence_ends_the_search() {
    let text = "a: &s [{<<: *s}, {<<: *s, y: 1}]\nb: {<<: *s}\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    assert!(doc.value().is_err(), "a recursive alias does not compose");
    assert!(doc.span_of(&Path::root().key("b").key("x")).is_none());
    let y = Path::root().key("b").key("y");
    assert_eq!(site(text, doc.span_of(&y)), Some("*s"));
}

#[test]
fn explicit_override_wins_over_merge() {
    let text = "a: &a {x: 1}\nc: {<<: *a, x: 2}\n";
    let stream = Stream::parse(text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let path = Path::root().key("c").key("x");
    assert_eq!(doc.get(&path).map(|n| n.text()), Some("2"));
}

#[test]
fn parse_and_parse_all() {
    let one = parse("a: 1\n", &opts()).expect("one");
    assert!(one.as_mapping().is_some());
    let kind = |text: &str| match parse(text, &opts()) {
        Err(YamlError::Semantic { kind, at }) => Some((kind, at.position)),
        _ => None,
    };
    assert_eq!(
        kind("a\n---\nb\n"),
        Some((SemanticKind::ExpectedOneDocument, Position::new(2, 1)))
    );
    assert_eq!(
        kind("# none\n"),
        Some((SemanticKind::ExpectedOneDocument, Position::new(2, 1)))
    );
    let all = parse_all("a\n---\nb\n---\n", &opts()).expect("all");
    assert_eq!(all, vec![Value::from("a"), Value::from("b"), Value::Null]);
    assert!(parse_all("", &opts()).expect("empty").is_empty());
    let dup = "a: 1\na: 2\n";
    assert!(matches!(
        parse(dup, &opts()),
        Err(YamlError::Semantic {
            kind: SemanticKind::DuplicateKey,
            ..
        })
    ));
    let last = Options::new().with_duplicate_keys(DuplicateKeys::LastWins);
    assert!(parse(dup, &last).is_ok());
    assert!(Stream::parse(dup, &opts()).is_ok());
}

#[test]
fn debug_of_views_never_prints_text() {
    const SECRET: &str = "S3CR3T-sentinel";
    let text = format!("{SECRET}: &{SECRET} {SECRET} # {SECRET}\n");
    let stream = Stream::parse(&text, &opts()).expect("parses");
    let doc = doc0(&stream);
    let root = doc.root().expect("root");
    let mapping = root.as_mapping().expect("mapping");
    let entry = mapping.entries().next().expect("entry");
    let scalar = entry.key().expect("key").as_scalar().expect("scalar");
    let token = mapping.node().tokens().next();
    let rendered = [
        format!("{stream:?} {:?} {doc:?} {root:?}", stream.documents()),
        format!("{mapping:?} {entry:?} {scalar:?} {token:?}"),
        format!("{:?}", entry.value()),
        format!(
            "{:?}",
            stream.events().expect("projects").collect::<Vec<_>>()
        ),
        format!("{:?}", entry.trailing_comment()),
        format!("{:#?}", stream.events().expect("projects")),
    ];
    for out in rendered {
        assert!(!out.contains(SECRET), "Debug leaked text");
    }
}

/// Names every item of the typed layer, so a rename or removal fails to compile here.
#[cfg(feature = "yaml-serde")]
#[test]
fn every_serde_item_is_at_the_crate_root() {
    use pawells_core::yaml::{
        Category, DataKind, DeError, DocumentDeserializer, DocumentDeserializers, SerError,
        SerKind, from_str, from_str_all, from_str_with, from_value, from_value_with, to_string,
        to_string_with, to_value, to_value_with,
    };
    macro_rules! name {
        ($($t:ty),* $(,)?) => {
            $(assert!(!std::any::type_name::<$t>().is_empty());)*
        };
    }
    name!(
        Category,
        DataKind,
        DeError,
        DocumentDeserializers<'static>,
        DocumentDeserializer<'static>,
        SerError,
        SerKind,
    );
    let _ = (
        from_str::<Value>,
        from_str_with::<Value>,
        from_str_all::<Value>,
        from_value::<Value>,
        from_value_with::<Value>,
        to_value::<Value>,
        to_value_with::<Value>,
        to_string::<Value>,
        to_string_with::<Value>,
    );
}

#[test]
fn scalar_views_cover_every_style() {
    // (text of the value after `k: `, style, raw, decoded)
    let table = [
        ("a b\n", ScalarStyle::Plain, "a b", "a b"),
        ("a\n  b\n", ScalarStyle::Plain, "a\n  b", "a b"),
        ("'it''s'\n", ScalarStyle::SingleQuoted, "'it''s'", "it's"),
        ("\"a\tb\"\n", ScalarStyle::DoubleQuoted, "\"a\tb\"", "a\tb"),
        (
            "|\n  x\n  y\n",
            ScalarStyle::Literal,
            "|\n  x\n  y\n",
            "x\ny\n",
        ),
        (
            ">\n  x\n  y\n",
            ScalarStyle::Folded,
            ">\n  x\n  y\n",
            "x y\n",
        ),
    ];
    for (value, style, raw, decoded) in table {
        let text = format!("top: 1\nk: {value}");
        let stream = Stream::parse(&text, &opts()).expect("parses");
        let doc = doc0(&stream);
        let node = doc.get(&Path::root().key("k")).expect("value");
        let scalar = node.as_scalar().expect("scalar");
        assert_eq!(scalar.style(), style, "{raw}");
        assert_eq!(node.kind(), NodeKind::Scalar(style), "{raw}");
        assert_eq!(scalar.raw(), raw, "{raw}");
        assert_eq!(scalar.decode().expect("decodes"), decoded, "{raw}");
        assert_eq!(scalar.node(), node);
        assert_eq!(stream.position(node.span().start), Position::new(2, 4));
    }
}

#[test]
fn scalar_limit_and_syntax_errors_are_located_in_the_scalar() {
    let limited = Options::new().with_limits(Limits::new().with_max_scalar_bytes(4));
    let table = [
        ("abcdefghij", ScalarStyle::Plain),
        ("'abcdefghij'", ScalarStyle::SingleQuoted),
        ("\"abcdefghij\"", ScalarStyle::DoubleQuoted),
        ("|\n  abcdefghij", ScalarStyle::Literal),
        (">\n  abcdefghij", ScalarStyle::Folded),
    ];
    for (value, style) in table {
        let text = format!("top: 1\nk: {value}\n");
        // Under the default limits the scalar is fine.
        let stream = Stream::parse(&text, &opts()).expect("parses");
        let node = doc0(&stream).get(&Path::root().key("k")).expect("value");
        assert_eq!(node.kind(), NodeKind::Scalar(style));
        let scalar = node.span();
        // Over the configured limit the error points inside the scalar.
        let error = Stream::parse(&text, &limited).expect_err("over the limit");
        let YamlError::Limit {
            limit: LimitKind::ScalarBytes,
            at,
        } = error
        else {
            panic!("{value}: not a scalar limit error");
        };
        assert_eq!(at.position.line, 2, "{value}");
        assert!(
            at.span.start >= scalar.start && at.span.end <= scalar.end,
            "{value}"
        );
        assert_eq!(stream.position(at.span.start), at.position, "{value}");
        assert_eq!(error.location(), Some(at));
    }
    // A syntax error inside a double-quoted scalar: line, column and span.
    let text = "top: 1\nk: \"a\\qb\"\n";
    let error = Stream::parse(text, &opts()).expect_err("bad escape");
    let YamlError::Syntax {
        kind: SyntaxKind::InvalidEscape,
        at,
    } = error
    else {
        panic!("not an escape error");
    };
    assert_eq!(at.span, Span::new(12, 13));
    assert_eq!(at.position, Position::new(2, 6));
}

#[test]
fn a_key_segment_prefers_a_string_key_and_skips_merge_keys() {
    let get = |text: &str, options: &Options, key: &str| {
        let stream = Stream::parse(text, options).expect("parses");
        let doc = doc0(&stream);
        doc.get(&Path::root().key(key)).map(|n| n.text().to_owned())
    };
    // A quoted "1" is the string; a plain 1 is an integer.
    for text in ["1: int\n\"1\": str\n", "\"1\": str\n1: int\n"] {
        assert_eq!(get(text, &opts(), "1").as_deref(), Some("str"), "{text}");
    }
    // Without a string key of that text, a scalar written so still matches,
    // so the typed layer can locate integer keys.
    assert_eq!(get("1: int\n", &opts(), "1").as_deref(), Some("int"));
    assert_eq!(
        get("!!str 1: s\n1: i\n", &opts(), "1").as_deref(),
        Some("s")
    );
    assert_eq!(
        get("true: t\n'true': s\n", &opts(), "true").as_deref(),
        Some("s")
    );
    // `<<` is a merge key while merge keys are on, an ordinary key otherwise.
    let text = "<<: {x: 1}\ny: 2\n";
    assert_eq!(get(text, &opts(), "<<"), None);
    let stream = Stream::parse(text, &opts()).expect("parses");
    let merged = doc0(&stream).span_of(&Path::root().key("x"));
    assert_eq!(site(text, merged), Some("{x: 1}"));
    let off = Options::new().with_merge_keys(false);
    assert_eq!(get(text, &off, "<<").as_deref(), Some("{x: 1}"));
    assert_eq!(get("'<<': q\n", &opts(), "<<").as_deref(), Some("q"));
    // Multi-line and escaped keys still match by decoded text.
    assert_eq!(get("? a\n  b\n: v\n", &opts(), "a b").as_deref(), Some("v"));
    assert_eq!(get("'a''b': v\n", &opts(), "a'b").as_deref(), Some("v"));
}

#[test]
fn entry_key_and_events_of_a_parsed_stream() {
    let stream = Stream::parse("a: 1\n? b\n", &opts()).expect("parses");
    let mapping = doc0(&stream)
        .root()
        .and_then(|r| r.as_mapping())
        .expect("mapping");
    for entry in mapping.entries() {
        assert!(entry.key().is_some());
    }
    assert!(stream.events().is_ok_and(|events| events.count() > 0));
}
