//! The serde examples of `README.md`, mirrored verbatim as code.
//!
//! `readme_examples_are_mirrored` extracts the `rust,ignore` blocks of the
//! README and checks that each one appears in this file, so a drifting README
//! fails.

// Test code may use files and threads; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]
#![cfg(feature = "yaml-serde")]

#[test]
fn struct_from_text() -> Result<(), Box<dyn std::error::Error>> {
    use pawells_core::yaml::from_str;
    use serde::Deserialize;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Job {
        image: String,
        script: Vec<String>,
        retry: Option<u8>,
    }

    let job: Job = from_str("image: rust:1\nscript: [cargo test]\n")?;
    assert_eq!(job.image, "rust:1");
    assert_eq!(job.script, ["cargo test"]);
    assert_eq!(job.retry, None);
    Ok::<(), Box<dyn std::error::Error>>(())
}

#[test]
fn many_documents() -> Result<(), Box<dyn std::error::Error>> {
    use pawells_core::yaml::{DocumentDeserializers, Options, Stream};
    use serde::Deserialize;
    use std::collections::BTreeMap;

    let stream = Stream::parse("a: 1\n---\na: 2\n", &Options::new())?;
    let mut total = 0;
    for document in DocumentDeserializers::new(&stream) {
        let map = BTreeMap::<String, u32>::deserialize(document)?;
        total += map.get("a").copied().unwrap_or(0);
    }
    assert_eq!(total, 3);
    Ok::<(), Box<dyn std::error::Error>>(())
}

#[test]
fn values_both_ways() -> Result<(), Box<dyn std::error::Error>> {
    use pawells_core::yaml::{Value, from_str, from_value, to_value};

    let value: Value = from_str("ports: [80, 443]\n")?;
    let ports: Vec<u16> = match value.as_mapping().and_then(|map| map.get_str("ports")) {
        Some(found) => from_value(found)?,
        None => Vec::new(),
    };
    assert_eq!(ports, [80, 443]);
    let back = to_value(&ports)?;
    assert_eq!(back.as_sequence().map(<[Value]>::len), Some(2));
    Ok::<(), Box<dyn std::error::Error>>(())
}

#[test]
fn typed_to_text() -> Result<(), Box<dyn std::error::Error>> {
    use pawells_core::yaml::{from_str, to_string};
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Deserialize, PartialEq, Serialize)]
    struct Step {
        image: String,
        script: Vec<String>,
    }

    let step = Step {
        image: "1.10".to_owned(),
        script: vec!["cargo test".to_owned()],
    };
    let text = to_string(&step)?;
    assert_eq!(text, "image: '1.10'\nscript:\n  - cargo test\n");
    assert_eq!(from_str::<Step>(&text)?, step);
    Ok::<(), Box<dyn std::error::Error>>(())
}

#[test]
fn error_with_path_and_location() {
    use pawells_core::yaml::from_str;

    let error = from_str::<Vec<u8>>("- 1\n- 300\n").expect_err("300 does not fit a u8");
    let at = error.location().expect("text errors are located");
    assert_eq!(at.position.line, 2);
    assert_eq!(error.path().len(), 1);
}

#[test]
fn reference_tag() -> Result<(), Box<dyn std::error::Error>> {
    use pawells_core::yaml::{Value, from_str};

    let steps: Vec<Value> = from_str("[!reference [.setup, script], make]\n")?;
    let tagged = steps.first().and_then(Value::as_tagged).expect("tagged");
    assert_eq!(tagged.tag().as_str(), "!reference");
    assert_eq!(steps.get(1).and_then(Value::as_str), Some("make"));
    Ok::<(), Box<dyn std::error::Error>>(())
}

/// Lines of `text` without leading whitespace, so indentation does not matter.
fn flatten(text: &str) -> String {
    text.lines().map(str::trim).collect::<Vec<_>>().join("\n")
}

/// The `rust,ignore` blocks of `readme`, hidden `# ` lines resolved.
fn ignored_blocks(readme: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<Vec<String>> = None;
    for line in readme.lines() {
        match (&mut current, line.trim_end()) {
            (None, "```rust,ignore") => current = Some(Vec::new()),
            (Some(lines), "```") => {
                blocks.push(lines.join("\n"));
                current = None;
            }
            (Some(lines), text) => {
                let resolved = if text == "#" {
                    ""
                } else {
                    text.strip_prefix("# ").unwrap_or(text)
                };
                lines.push(resolved.to_owned());
            }
            (None, _) => {}
        }
    }
    blocks
}

#[test]
fn readme_examples_are_mirrored() {
    let readme = include_str!("../docs/yaml/README.md");
    let source = flatten(include_str!("yaml_readme_serde.rs"));
    let blocks = ignored_blocks(readme);
    assert!(blocks.len() >= 6, "the README has the serde examples");
    for (index, block) in blocks.iter().enumerate() {
        // Blank lines separate statements in the README only; compare per chunk.
        for chunk in flatten(block).split("\n\n") {
            assert!(
                source.contains(chunk),
                "README serde example {index} drifted from tests/yaml_readme_serde.rs"
            );
        }
    }
}
