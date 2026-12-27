//! SHA-256, HMAC-SHA-256 and a constant-time comparison, implemented in-house.
//!
//! [`Sha256`] hashes incrementally, [`sha256`] is the one-shot form, [`HmacSha256`] and
//! [`hmac_sha256`] compute RFC 2104 tags and [`ct_eq`] compares tags without an early exit. There is
//! no third-party crypto dependency. SHA-1 is not provided here.
//!
//! These types do not wipe their state on drop (the crate forbids `unsafe` and has no `zeroize`
//! dependency); keep keys in short-lived values.
//!
//! ```
//! use pawells_common::digest::{ct_eq, hmac_sha256, sha256};
//!
//! let digest = sha256(b"abc");
//! assert_eq!(digest[..4], [0xba, 0x78, 0x16, 0xbf]);
//!
//! let tag = hmac_sha256(b"key", b"message");
//! assert!(ct_eq(&tag, &hmac_sha256(b"key", b"message")));
//! ```
//!
//! With the `encoding` feature also enabled, [`sha256_hex`] and [`hmac_sha256_hex`] return the
//! lowercase hex form.

mod hmac;
mod sha256;

pub use hmac::{HmacSha256, ct_eq, hmac_sha256};
pub use sha256::{Sha256, sha256};

/// The SHA-256 digest of `data` as 64 lowercase hex characters.
///
/// Available when both `digest` and `encoding` are enabled.
///
/// ```
/// assert_eq!(
///     pawells_common::digest::sha256_hex(b""),
///     "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
/// );
/// ```
#[cfg(feature = "encoding")]
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    crate::encoding::hex::encode(&sha256(data))
}

/// The HMAC-SHA-256 tag as 64 lowercase hex characters.
///
/// Available when both `digest` and `encoding` are enabled.
///
/// ```
/// let tag = pawells_common::digest::hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?");
/// assert!(tag.starts_with("5bdcc146"));
/// ```
#[cfg(feature = "encoding")]
#[must_use]
pub fn hmac_sha256_hex(key: &[u8], data: &[u8]) -> String {
    crate::encoding::hex::encode(&hmac_sha256(key, data))
}

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/digest/README.md")]
struct ReadmeDoctests;
