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

mod codec;
mod error;
mod limits;
mod paths;
mod value;
mod walk;

pub use codec::{decode, encode, validate};
pub use error::BsonError;
pub use limits::{Limits, MAX_DEPTH_CEILING};
pub use paths::{PathSet, paths, remove_paths, retain_paths};
pub use value::{BsonDocument, BsonValue};

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/bson/README.md")]
struct ReadmeDoctests;
