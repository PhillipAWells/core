#![cfg(all(feature = "digest", feature = "encoding"))]
// Test code may use files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod vectors;

use pawells_core::{digest::sha256_hex, encoding::hex};
use vectors::{list, text};

#[test]
fn shared_cases() {
    for case in list("sha256.json", "cases") {
        let data = match case["text"].as_str() {
            Some(data) => data.as_bytes().to_vec(),
            None => hex::decode(text(&case, "hex")).unwrap(),
        };
        let repeat = usize::try_from(case["repeat"].as_u64().unwrap_or(1)).unwrap();
        assert_eq!(
            sha256_hex(&data.repeat(repeat)),
            text(&case, "sha256"),
            "{}",
            text(&case, "name")
        );
    }
}
