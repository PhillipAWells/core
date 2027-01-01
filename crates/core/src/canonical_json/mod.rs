//! Canonical JSON: one fixed text for equal JSON data, so that it can be hashed or signed.
//!
//! [`canonicalize`] turns JSON text into the form of RFC 8785 (JSON Canonicalization Scheme):
//! no whitespace, object keys sorted by UTF-16 code units, and the number and string forms of
//! ECMAScript. Input that has no single meaning in every JSON parser is an error: duplicate
//! keys, lone surrogates and integers that a 64-bit float cannot hold exactly.
//!
//! ```
//! use pawells_core::canonical_json::{CanonicalJsonError, canonicalize};
//!
//! assert_eq!(canonicalize(r#"{ "b": 1.50, "a": [1e3, "\u00e9"] }"#)?, r#"{"a":[1000,"é"],"b":1.5}"#);
//! assert_eq!(canonicalize("9007199254740993"), Err(CanonicalJsonError::IntegerOutOfRange));
//! # Ok::<(), CanonicalJsonError>(())
//! ```

mod error;
mod number;
mod parse;
mod write;

pub use error::CanonicalJsonError;

/// The deepest accepted nesting of arrays and objects.
pub const MAX_DEPTH: usize = 128;

/// The largest accepted magnitude of an integer, `2^53 - 1`.
pub const MAX_INTEGER: u64 = (1 << 53) - 1;

/// Returns the canonical form (RFC 8785) of the JSON text `json`.
///
/// A number written without a fraction and exponent is an integer, and its magnitude must not
/// exceed [`MAX_INTEGER`]. Any other number is read as a 64-bit float. A large float can have a
/// canonical form that looks like an integer above the limit (`1e20` becomes
/// `100000000000000000000`), and passing that form in again is an error.
///
/// # Errors
///
/// [`CanonicalJsonError`] when the text is not valid JSON, is nested deeper than [`MAX_DEPTH`],
/// has an object with a duplicate key, a string with a lone surrogate or a number out of range.
pub fn canonicalize(json: &str) -> Result<String, CanonicalJsonError> {
    let value = parse::parse(json)?;
    let mut out = String::with_capacity(json.len());
    write::write(&value, &mut out);
    Ok(out)
}

/// Compiles and runs the fenced `rust` blocks of `docs/canonical-json/README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/canonical-json/README.md")]
struct ReadmeDoctests;
