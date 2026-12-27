//! The entropy port and its deterministic implementation.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::EntropyError;

/// A source of random bytes.
///
/// `fill` takes `&self`, so one source can be shared by id generators and back-off code; an
/// implementation keeps its state behind interior mutability. The trait has no `Send + Sync`
/// supertraits: a native crate that shares a source across threads names
/// `dyn SharedEntropy` at its own boundary. This crate has no operating-system source;
/// a native adapter belongs to the native host and a browser adapter to the browser host.
///
/// A source that can fail (an operating-system source) overrides [`try_fill`](Self::try_fill) to
/// report the failure; its `fill` has no way to report one and must abort instead. Code that
/// generates keys, nonces or tokens calls `try_fill` (or [`Uuid::try_v4`](crate::ids::Uuid::try_v4))
/// and should take a [`CryptoEntropy`] so a deterministic source cannot be passed by mistake.
pub trait Entropy {
    /// Overwrites `dest` entirely with random bytes.
    fn fill(&self, dest: &mut [u8]);

    /// Overwrites `dest` entirely with random bytes, or reports that the source failed.
    ///
    /// The default delegates to [`fill`](Self::fill) and never fails; a fallible source overrides
    /// it. On `Err` the contents of `dest` are unspecified and must not be used.
    ///
    /// # Errors
    ///
    /// [`EntropyError`] when the source cannot produce random bytes.
    fn try_fill(&self, dest: &mut [u8]) -> Result<(), EntropyError> {
        self.fill(dest);
        Ok(())
    }

    /// A uniform value in `[0, 1)` built from 53 random bits.
    fn unit_f64(&self) -> f64 {
        let mut bytes = [0u8; 8];
        self.fill(&mut bytes);
        let bits = u64::from_le_bytes(bytes) >> 11;
        // 53 bits fit a f64 mantissa exactly, and 2^-53 is exactly representable.
        (bits as f64) * (1.0 / 9_007_199_254_740_992.0)
    }
}

/// An [`Entropy`] that is also `Send + Sync`, for boundaries that share one source across
/// threads.
///
/// Implemented for every `Entropy + Send + Sync` type, so nothing implements it by hand. A
/// source that is not `Send + Sync` does not implement it. The trait exists on every target.
/// `Arc<dyn SharedEntropy>` coerces to `Arc<dyn Entropy>` and to
/// `Arc<dyn Entropy + Send + Sync>`.
///
/// # Examples
///
/// ```
/// use std::sync::Arc;
/// use pawells_common::ids::{SeededEntropy, SharedEntropy};
///
/// fn takes(entropy: Arc<dyn SharedEntropy>) -> f64 {
///     entropy.unit_f64()
/// }
///
/// assert!(takes(Arc::new(SeededEntropy::new(1))) < 1.0);
/// ```
pub trait SharedEntropy: Entropy + Send + Sync {}

impl<T: Entropy + Send + Sync + ?Sized> SharedEntropy for T {}

/// An [`Entropy`] fit for secrets: keys, nonces, session tokens.
///
/// A marker trait implemented by hand only for unpredictable sources (the operating-system
/// source in a native host, a browser `crypto.getRandomValues` adapter). [`SeededEntropy`] does
/// not implement it, so code that takes `&dyn CryptoEntropy` cannot be handed a deterministic
/// source. It is forwarded through `&E`, `Box<E>` and `Arc<E>`.
///
/// ```
/// use pawells_common::ids::{CryptoEntropy, Entropy, EntropyError};
///
/// fn nonce(source: &dyn CryptoEntropy) -> Result<[u8; 12], EntropyError> {
///     let mut out = [0u8; 12];
///     source.try_fill(&mut out)?;
///     Ok(out)
/// }
///
/// struct Fixed;
/// impl Entropy for Fixed {
///     fn fill(&self, dest: &mut [u8]) { dest.fill(7) }
/// }
/// impl CryptoEntropy for Fixed {} // a real implementation reads the OS source
/// assert_eq!(nonce(&Fixed)?, [7; 12]);
/// # Ok::<(), EntropyError>(())
/// ```
pub trait CryptoEntropy: Entropy {}

impl<E: CryptoEntropy + ?Sized> CryptoEntropy for &E {}
impl<E: CryptoEntropy + ?Sized> CryptoEntropy for Box<E> {}
impl<E: CryptoEntropy + ?Sized> CryptoEntropy for Arc<E> {}

impl<E: Entropy + ?Sized> Entropy for &E {
    fn fill(&self, dest: &mut [u8]) {
        (**self).fill(dest);
    }
    fn try_fill(&self, dest: &mut [u8]) -> Result<(), EntropyError> {
        (**self).try_fill(dest)
    }
    fn unit_f64(&self) -> f64 {
        (**self).unit_f64()
    }
}

impl<E: Entropy + ?Sized> Entropy for Box<E> {
    fn fill(&self, dest: &mut [u8]) {
        (**self).fill(dest);
    }
    fn try_fill(&self, dest: &mut [u8]) -> Result<(), EntropyError> {
        (**self).try_fill(dest)
    }
    fn unit_f64(&self) -> f64 {
        (**self).unit_f64()
    }
}

impl<E: Entropy + ?Sized> Entropy for Arc<E> {
    fn fill(&self, dest: &mut [u8]) {
        (**self).fill(dest);
    }
    fn try_fill(&self, dest: &mut [u8]) -> Result<(), EntropyError> {
        (**self).try_fill(dest)
    }
    fn unit_f64(&self) -> f64 {
        (**self).unit_f64()
    }
}

const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

/// A deterministic [`Entropy`] for tests and simulation: SplitMix64 from a seed.
///
/// Each 8-byte group of output is the next SplitMix64 word in little-endian order, and a final
/// partial group uses the leading bytes of one more word. The same seed and the same sequence of
/// calls always give the same bytes. The state is atomic, so the type is `Send + Sync`; concurrent
/// callers each get distinct words but the interleaving is not deterministic.
///
/// Not for secrets: its output is predictable from the seed. It deliberately does not implement
/// [`CryptoEntropy`]; key, nonce and token code takes a `CryptoEntropy` to rule it out.
///
/// ```
/// use pawells_common::ids::{Entropy, SeededEntropy};
///
/// let a = SeededEntropy::new(7);
/// let b = SeededEntropy::new(7);
/// let (mut x, mut y) = ([0u8; 12], [0u8; 12]);
/// a.fill(&mut x);
/// b.fill(&mut y);
/// assert_eq!(x, y);
/// ```
#[derive(Debug)]
pub struct SeededEntropy {
    state: AtomicU64,
}

impl SeededEntropy {
    /// A generator starting from `seed`; any seed, including zero, is valid.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            state: AtomicU64::new(seed),
        }
    }

    /// The next SplitMix64 output word.
    pub fn next_u64(&self) -> u64 {
        let previous = self.state.fetch_add(GAMMA, Ordering::Relaxed);
        let mut z = previous.wrapping_add(GAMMA);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl Entropy for SeededEntropy {
    fn fill(&self, dest: &mut [u8]) {
        for chunk in dest.chunks_mut(8) {
            let word = self.next_u64().to_le_bytes();
            for (d, s) in chunk.iter_mut().zip(word) {
                *d = s;
            }
        }
    }
}
