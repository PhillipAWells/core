//! Identifiers, entropy and the token grammar.
//!
//! - [`Id128`]: sixteen opaque bytes with a 32-digit lowercase hex form.
//! - [`Uuid`]: RFC 4122 parsing and formatting, and random (version 4) generation.
//! - [`TimeOrderedId`]: 48 bits of Unix milliseconds plus 80 random bits, sortable as bytes, hex
//!   and a 26-character base-32 text.
//! - [`Entropy`], [`SharedEntropy`], [`CryptoEntropy`] and [`SeededEntropy`]: the injected
//!   randomness port (with the fallible [`Entropy::try_fill`]), its `Send + Sync` form, the
//!   marker for sources fit for secrets and a deterministic source (not for secrets).
//!   There is no operating-system source here, and `getrandom` is not linked.
//! - [`TokenRule`], [`validate_token`] and [`define_token_type!`](crate::define_token_type): the
//!   token grammar and a macro for validated newtypes.
//!
//! Errors ([`IdError`], [`TokenError`]) never contain the rejected text.
//!
//! ```
//! use pawells_common::ids::{Entropy, SeededEntropy, Uuid};
//!
//! let entropy = SeededEntropy::new(2024);
//! let id = Uuid::v4(&entropy);
//! assert_eq!(id.simple().len(), 32);
//! assert!((0.0..1.0).contains(&entropy.unit_f64()));
//! ```

mod entropy;
mod error;
mod id128;
mod time_ordered;
mod token;
mod uuid;

pub use entropy::{CryptoEntropy, Entropy, SeededEntropy, SharedEntropy};
pub use error::{EntropyError, IdError, TokenError};
pub use id128::Id128;
pub use time_ordered::TimeOrderedId;
pub use token::{Class, TokenRule, validate_token};
pub use uuid::{Uuid, UuidVariant};

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/ids/README.md")]
struct ReadmeDoctests;
