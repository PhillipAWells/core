//! The typed example of `docs/bson/README.md`. It runs here under feature `serde`, and
//! `readme_block_is_this_example` checks that the README's `rust,ignore` block
//! is exactly the marked body of `readme_typed_example`, so the two cannot
//! drift apart.

#![cfg(feature = "bson-serde")]

const README: &str = include_str!("../docs/bson/README.md");
const SOURCE: &str = include_str!("bson_readme_serde.rs");

#[test]
fn readme_typed_example() -> Result<(), pawells_core::bson::BsonError> {
    // README example: begin
    use pawells_core::bson::{DateTime, Limits, from_slice, to_vec};
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Event<'a> {
        name: &'a str,
        at: DateTime,
        #[serde(with = "pawells_core::bson::bytes")]
        payload: Vec<u8>,
        retries: u32,
    }

    let limits = Limits::default();
    let event = Event {
        name: "login",
        at: DateTime::from_millis(1_700_000_000_000),
        payload: vec![1, 2, 3],
        retries: 2,
    };
    let bytes = to_vec(&event, &limits)?;
    let back: Event<'_> = from_slice(&bytes, &limits)?;
    assert_eq!(back, event);
    // README example: end
    Ok(())
}

/// The lines of `text` strictly between the line equal to `open` and the
/// next line equal to `close` (line-based, so CRLF checkouts work too).
fn between(text: &'static str, open: &str, close: &str) -> Vec<&'static str> {
    let mut lines = text.lines().skip_while(|line| *line != open);
    assert_eq!(lines.next(), Some(open), "{open} not found");
    let body: Vec<&str> = lines.by_ref().take_while(|line| *line != close).collect();
    assert!(!lines.any(|line| line == open), "{open} must appear once");
    body
}

/// The visible lines of the README's single `rust,ignore` block.
fn readme_block() -> Vec<&'static str> {
    between(README, "```rust,ignore", "```")
        .into_iter()
        .filter(|line| !line.starts_with("# "))
        .collect()
}

/// The lines between the markers of `readme_typed_example`, de-indented.
fn example_body() -> Vec<&'static str> {
    between(
        SOURCE,
        "    // README example: begin",
        "    // README example: end",
    )
    .into_iter()
    .map(|line| line.strip_prefix("    ").unwrap_or(line))
    .collect()
}

#[test]
fn readme_block_is_this_example() {
    assert_eq!(readme_block(), example_body());
}
