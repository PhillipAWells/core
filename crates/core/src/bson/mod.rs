//! Strict canonical BSON codec for payloads that cross a process boundary.
//!
//! The module has a closed value model ([`BsonValue`], [`BsonDocument`]),
//! exactly one canonical byte form per document, a strict and total decoder
//! ([`decode`]), a deterministic encoder ([`encode`]), tree-free validation
//! ([`validate`]) and byte-level path operations ([`paths`], [`retain_paths`],
//! [`remove_paths`]) over a [`PathSet`]. It performs no I/O and holds no clock
//! or entropy source.
//!
//! # Examples
//!
//! ```
//! use pawells_core::bson::{decode, encode, BsonDocument, BsonValue, Limits};
//!
//! let limits = Limits::default();
//! let document = BsonDocument::new()
//!     .with_field("name", BsonValue::String("ada".to_owned()))?
//!     .with_field("age", BsonValue::Int(36))?;
//! let bytes = encode(&document, &limits)?;
//! assert_eq!(decode(&bytes, &limits)?, document);
//! # Ok::<(), pawells_core::bson::BsonError>(())
//! ```
//!
#![cfg_attr(
    feature = "bson-serde",
    doc = r#"# Typed layer (feature `bson-serde`)

[`to_vec`], [`to_document`] and [`to_value`] serialize any `Serialize` type into the same
closed value model and canonical bytes; [`from_slice`] deserializes straight from bytes,
validating while it reads and borrowing `&str` and `&[u8]` fields from the input;
[`from_value`] and [`from_document`] read from a tree. [`DateTime`] and the [`bytes`]
module cover BSON datetimes and Binary values. Numeric typing is strict, a plain `Vec<u8>`
is an Array of Int, and serde error messages are dropped so [`BsonError`] stays value-free.

```
use pawells_core::bson::{from_slice, to_vec, DateTime, Limits};
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Event<'a> {
    name: &'a str,
    at: DateTime,
    #[serde(with = "pawells_core::bson::bytes")]
    payload: Vec<u8>,
}

let limits = Limits::default();
let event = Event {
    name: "login",
    at: DateTime::from_millis(1_700_000_000_000),
    payload: vec![1, 2, 3],
};
let bytes = to_vec(&event, &limits)?;
let back: Event<'_> = from_slice(&bytes, &limits)?;
assert_eq!(back, event);
# Ok::<(), pawells_core::bson::BsonError>(())
```"#
)]

#[cfg(feature = "bson-serde")]
pub mod bytes;
mod codec;
mod error;
mod limits;
mod paths;
#[cfg(feature = "bson-serde")]
mod typed;
mod value;
mod walk;

pub use codec::{decode, encode, validate};
pub use error::BsonError;
pub use limits::{Limits, MAX_DEPTH_CEILING};
pub use paths::{PathSet, paths, remove_paths, retain_paths};
#[cfg(feature = "bson-serde")]
pub use typed::datetime::DateTime;
#[cfg(feature = "bson-serde")]
pub use typed::de::{from_document, from_value};
#[cfg(feature = "bson-serde")]
pub use typed::ser::{to_document, to_value, to_vec};
#[cfg(feature = "bson-serde")]
pub use typed::slice::de::from_slice;
pub use value::{BsonDocument, BsonValue};

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/bson/README.md")]
struct ReadmeDoctests;
