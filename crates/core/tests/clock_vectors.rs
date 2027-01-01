#![cfg(feature = "clock")]
// Test code may use files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

mod vectors;

use pawells_core::clock::format_iso8601_millis;
use vectors::{list, text};

#[test]
fn shared_cases() {
    for case in list("iso8601.json", "cases") {
        let millis = case["unixMillis"].as_i64().unwrap();
        assert_eq!(format_iso8601_millis(millis), text(&case, "text"));
    }
}
