//! Cost of alias resolution in `Document::span_of` (R227): the lookups over a
//! document with thousands of aliases and merge keys finish and agree with
//! the written sites. The step counts are asserted by the unit test
//! `anchor_index_is_built_once` in `src/yaml/stream.rs`.
#![cfg(feature = "yaml")]
// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use pawells_core::yaml::{Options, Path, Stream};

fn doc_text(stream: &Stream) -> pawells_core::yaml::Document<'_> {
    stream.documents().next().expect("one document")
}

/// `m0` holds `k0`; every `m<i>` merges `m<i-1>` and holds `k<i>`.
fn merge_chain(n: usize) -> String {
    let mut text = String::from("m0: &m0\n  k0: 0\n");
    for i in 1..n {
        text.push_str(&format!("m{i}: &m{i}\n  <<: *m{}\n  k{i}: {i}\n", i - 1));
    }
    text.push_str(&format!("use: *m{}\n", n - 1));
    text
}

#[test]
fn deep_merge_chain_resolves() {
    let n = 3000;
    let text = merge_chain(n);
    let stream = Stream::parse(&text, &Options::new()).expect("parses");
    let doc = doc_text(&stream);
    let path = Path::root().key("use").key("k0");
    let site = doc.span_of(&path).expect("found");
    assert_eq!(&text[site.start..site.end], format!("*m{}", n - 1));
    let path = Path::root().key(format!("m{}", n - 1)).key("k0");
    let site = doc.span_of(&path).expect("found");
    assert_eq!(&text[site.start..site.end], format!("*m{}", n - 2));
    assert!(doc.span_of(&Path::root().key("use").key("none")).is_none());
}

#[test]
fn many_aliases_to_one_large_node_resolve() {
    let n = 5000;
    let mut text = String::from("base: &b\n");
    for i in 0..200 {
        text.push_str(&format!("  k{i}: {i}\n"));
    }
    for i in 0..n {
        text.push_str(&format!("u{i}: *b\n"));
    }
    let stream = Stream::parse(&text, &Options::new()).expect("parses");
    let doc = doc_text(&stream);
    for i in (0..n).step_by(500) {
        let path = Path::root().key(format!("u{i}")).key("k199");
        let site = doc.span_of(&path).expect("found");
        assert_eq!(&text[site.start..site.end], "*b");
    }
}
