//! Byte-to-text encodings.
//!
//! [`hex`], [`base64`] (standard alphabet, padded) and [`base64url`] (URL-safe alphabet,
//! unpadded). Decoding is strict: the wrong
//! alphabet, a bad length, misplaced padding and non-canonical bits are errors, and an error never
//! carries the input.
//!
//! # Security
//!
//! The codecs are not constant-time: they branch on and index tables by the data, and a decode
//! error reports the offset of the first bad byte. Do not encode or decode secret key material
//! where an attacker can measure timing; keep secrets in binary form instead.
//!
//! ```
//! use pawells_common::encoding::{base64, hex};
//!
//! assert_eq!(hex::encode(b"foobar"), "666f6f626172");
//! assert_eq!(hex::decode("666F6f626172")?, b"foobar");
//! assert!(hex::decode("abc").is_err());
//! assert_eq!(base64::encode(b"foobar"), "Zm9vYmFy");
//! assert_eq!(base64::decode("Zm9vYmFy")?, b"foobar");
//! # Ok::<(), pawells_common::encoding::EncodingError>(())
//! ```

pub mod base64;
pub mod base64url;
mod error;
pub mod hex;

pub use error::EncodingError;

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/encoding/README.md")]
struct ReadmeDoctests;
