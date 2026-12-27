//! HMAC-SHA-256 (RFC 2104, RFC 4231) and the constant-time comparison.

use std::fmt;

use super::sha256::{Sha256, sha256};

const IPAD: u8 = 0x36;
const OPAD: u8 = 0x5c;

/// An incremental HMAC-SHA-256 computation.
///
/// The key may have any length: a key longer than the 64-byte block is hashed first.
///
/// ```
/// use pawells_common::digest::{HmacSha256, hmac_sha256};
///
/// let mut mac = HmacSha256::new(b"key");
/// mac.update(b"The quick brown fox ");
/// mac.update(b"jumps over the lazy dog");
/// assert_eq!(mac.finalize(), hmac_sha256(b"key", b"The quick brown fox jumps over the lazy dog"));
/// ```
///
/// `Debug` prints `HmacSha256 { .. }`: no field, so neither the padded key, the hash states nor a
/// byte count reaches a log line or a panic message.
#[derive(Clone)]
pub struct HmacSha256 {
    inner: Sha256,
    /// The outer hash with the padded outer key already absorbed; `finalize` feeds it the inner digest.
    outer: Sha256,
}

impl fmt::Debug for HmacSha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HmacSha256").finish_non_exhaustive()
    }
}

impl HmacSha256 {
    /// Starts a MAC under `key`.
    #[must_use]
    pub fn new(key: &[u8]) -> Self {
        let mut block = [0u8; Sha256::BLOCK_LEN];
        if key.len() > Sha256::BLOCK_LEN {
            let hashed = sha256(key);
            if let Some(dst) = block.get_mut(..hashed.len()) {
                dst.copy_from_slice(&hashed);
            }
        } else if let Some(dst) = block.get_mut(..key.len()) {
            dst.copy_from_slice(key);
        }
        let inner_key = block.map(|b| b ^ IPAD);
        let outer_key = block.map(|b| b ^ OPAD);
        let mut inner = Sha256::new();
        inner.update(&inner_key);
        let mut outer = Sha256::new();
        outer.update(&outer_key);
        Self { inner, outer }
    }

    /// Feeds `data` into the MAC.
    pub fn update(&mut self, data: &[u8]) {
        self.inner.update(data);
    }

    /// Returns the 32-byte tag, consuming the MAC. Compare tags with [`ct_eq`].
    #[must_use]
    pub fn finalize(self) -> [u8; 32] {
        let inner_digest = self.inner.finalize();
        let mut outer = self.outer;
        outer.update(&inner_digest);
        outer.finalize()
    }
}

/// The HMAC-SHA-256 tag of `data` under `key`.
///
/// ```
/// let tag = pawells_common::digest::hmac_sha256(b"Jefe", b"what do ya want for nothing?");
/// assert_eq!(tag[0], 0x5b);
/// ```
#[must_use]
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut mac = HmacSha256::new(key);
    mac.update(data);
    mac.finalize()
}

/// Compares two byte strings without an early exit on the first difference.
///
/// The loop runs over the longer length, so the time depends on the longer input and not on where
/// the inputs differ. Different lengths are never equal, and the length itself is not hidden: it
/// is meant for inputs of equal, public length such as two MAC tags. The accumulator passes
/// through [`std::hint::black_box`] on every byte so the optimiser cannot turn the loop into an
/// early exit. This is best effort in safe Rust, not a guarantee about the generated machine code.
///
/// ```
/// use pawells_common::digest::ct_eq;
///
/// assert!(ct_eq(b"tag", b"tag"));
/// assert!(!ct_eq(b"tag", b"tah"));
/// assert!(!ct_eq(b"tag", b"tags"));
/// ```
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let len = a.len().max(b.len());
    let mut diff = u8::from(a.len() != b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff = std::hint::black_box(diff | (x ^ y));
    }
    diff == 0
}
