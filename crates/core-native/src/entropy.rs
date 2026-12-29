//! Operating-system entropy for the [`Entropy`] and [`CryptoEntropy`] ports of
//! `pawells_core::ids`.

use pawells_core::ids::{CryptoEntropy, Entropy};

/// Attempts made by the infallible [`Entropy::fill`] before it gives up.
const FILL_ATTEMPTS: usize = 3;

/// Errors reported by [`OsEntropy`].
///
/// The messages are fixed and carry no operating-system detail or caller data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EntropyError {
    /// The operating-system random source failed or is unavailable.
    #[error("operating-system entropy source unavailable")]
    Unavailable,
}

/// The one place the operating system is called; tests substitute failing sources.
fn os_fill(dest: &mut [u8]) -> Result<(), EntropyError> {
    getrandom::fill(dest).map_err(|_| EntropyError::Unavailable)
}

/// Fills `dest` from `source`, retrying up to `attempts` times (at least once).
///
/// A failed attempt may leave `dest` partly written, so after a final failure the caller must
/// treat `dest` as unusable.
fn fill_with<F>(source: &F, dest: &mut [u8], attempts: usize) -> Result<(), EntropyError>
where
    F: Fn(&mut [u8]) -> Result<(), EntropyError>,
{
    for _ in 0..attempts.max(1) {
        if source(dest).is_ok() {
            return Ok(());
        }
    }
    Err(EntropyError::Unavailable)
}

/// Fills `dest` from `source` once, without retrying; an empty `dest` succeeds without a call.
fn try_fill_from<F>(source: &F, dest: &mut [u8]) -> Result<(), EntropyError>
where
    F: Fn(&mut [u8]) -> Result<(), EntropyError>,
{
    if dest.is_empty() {
        return Ok(());
    }
    source(dest)
}

/// [`try_fill_from`] with the error mapped to the value-free error of the [`Entropy`] port.
fn port_try_fill<F>(source: &F, dest: &mut [u8]) -> Result<(), pawells_core::ids::EntropyError>
where
    F: Fn(&mut [u8]) -> Result<(), EntropyError>,
{
    try_fill_from(source, dest).map_err(|_| pawells_core::ids::EntropyError::new())
}

/// Random bytes from the operating system, through `getrandom`.
///
/// `OsEntropy` is a stateless handle: it is `Copy`, `Send` and `Sync`, and any number of threads
/// can share one. [`OsEntropy::new`] is the only constructor: it probes the source, so a host
/// that creates its handle at start-up detects a broken operating-system source there, as an
/// error, instead of through the abort below. There is no `Default` implementation, because it
/// could not probe. Use [`OsEntropy::try_fill`] where a failure must be handled.
///
/// `OsEntropy` implements [`CryptoEntropy`], so it is accepted where secrets are generated (for
/// example `pawells_core::ids::Uuid::try_v4`), and it overrides [`Entropy::try_fill`]: through
/// the trait (`&dyn Entropy`, `&dyn CryptoEntropy`, `Arc<dyn SharedEntropy>`) a failure of the
/// operating-system source is returned as `pawells_core::ids::EntropyError` and never aborts.
/// The inherent [`OsEntropy::try_fill`] makes the same single attempt and returns this module's
/// [`EntropyError`].
///
/// [`Entropy::fill`] cannot report errors. If the operating-system source fails on three
/// consecutive attempts, `fill` aborts the process with [`std::process::abort`]: it never panics,
/// never returns zeros and never substitutes a weaker source.
///
/// # Examples
///
/// ```
/// use pawells_core::ids::Entropy;
/// use pawells_core_native::entropy::OsEntropy;
///
/// # fn main() -> Result<(), pawells_core_native::entropy::EntropyError> {
/// let entropy = OsEntropy::new()?;
/// let mut key = [0u8; 16];
/// entropy.try_fill(&mut key)?;
///
/// // Shared across threads behind the trait object.
/// let shared: Box<dyn Entropy + Send + Sync> = Box::new(entropy);
/// let unit = shared.unit_f64();
/// assert!((0.0..1.0).contains(&unit));
/// # Ok(())
/// # }
/// ```
///
/// A UUID that must be unguessable, with a failure reported instead of aborting:
///
/// ```
/// use pawells_core::ids::{EntropyError, Uuid};
/// use pawells_core_native::entropy::OsEntropy;
///
/// let entropy = OsEntropy::new().map_err(|_| EntropyError::new())?;
/// let id = Uuid::try_v4(&entropy)?;
/// assert_eq!(id.version(), 4);
/// # Ok::<(), EntropyError>(())
/// ```
#[derive(Debug, Clone, Copy)]
pub struct OsEntropy {
    _private: (),
}

impl OsEntropy {
    /// Creates a handle after checking that the operating-system source works.
    ///
    /// Call it at start-up: it is the only constructor, and its probe is what turns a broken
    /// source into an error before [`Entropy::fill`] would have to abort the process.
    ///
    /// # Errors
    ///
    /// Returns [`EntropyError::Unavailable`] if the operating system cannot supply random bytes.
    pub fn new() -> Result<Self, EntropyError> {
        let mut probe = [0u8; 1];
        os_fill(&mut probe)?;
        Ok(Self { _private: () })
    }

    /// Overwrites `dest` entirely with random bytes, or reports failure.
    ///
    /// An empty `dest` succeeds. On error the contents of `dest` are unspecified and must not be
    /// used.
    ///
    /// # Errors
    ///
    /// Returns [`EntropyError::Unavailable`] if the operating-system source fails.
    ///
    /// # Examples
    ///
    /// ```
    /// use pawells_core_native::entropy::OsEntropy;
    ///
    /// # fn main() -> Result<(), pawells_core_native::entropy::EntropyError> {
    /// let mut buf = [0u8; 32];
    /// OsEntropy::new()?.try_fill(&mut buf)?;
    /// # Ok(())
    /// # }
    /// ```
    pub fn try_fill(&self, dest: &mut [u8]) -> Result<(), EntropyError> {
        try_fill_from(&os_fill, dest)
    }
}

impl Entropy for OsEntropy {
    fn fill(&self, dest: &mut [u8]) {
        if dest.is_empty() {
            return;
        }
        if fill_with(&os_fill, dest, FILL_ATTEMPTS).is_err() {
            // The trait cannot report failure. Fail closed: no zeros, no weaker fallback.
            std::process::abort();
        }
    }

    /// One attempt at the operating-system source; a failure is returned, never an abort.
    fn try_fill(&self, dest: &mut [u8]) -> Result<(), pawells_core::ids::EntropyError> {
        port_try_fill(&os_fill, dest)
    }
}

/// The operating-system source is unpredictable, so it is fit for keys, nonces and tokens.
impl CryptoEntropy for OsEntropy {}

/// Compiles and runs the fenced `rust` blocks of `docs/entropy.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../docs/entropy.md")]
struct ReadmeDoctests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Arc;

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn handle_is_send_sync() {
        assert_send_sync::<OsEntropy>();
        assert_send_sync::<EntropyError>();
    }

    #[test]
    fn dyn_entropy_send_sync() {
        let shared: Arc<dyn Entropy + Send + Sync> = Arc::new(OsEntropy::new().unwrap());
        let other = Arc::clone(&shared);
        let handle = std::thread::spawn(move || {
            let mut b = [0u8; 8];
            other.fill(&mut b);
            b
        });
        let mut mine = [0u8; 8];
        shared.fill(&mut mine);
        assert!(handle.join().is_ok());
    }

    #[test]
    fn successive_fills_differ() {
        let e = OsEntropy::new().unwrap();
        let mut a = [0u8; 32];
        let mut b = [0u8; 32];
        e.fill(&mut a);
        e.fill(&mut b);
        assert_ne!(a, b);
        assert_ne!(a, [0u8; 32]);
        e.try_fill(&mut a).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn zero_length_fill_works() {
        let e = OsEntropy::new().unwrap();
        e.fill(&mut []);
        e.try_fill(&mut []).unwrap();
    }

    #[test]
    fn large_fill_is_not_zero() {
        let e = OsEntropy::new().unwrap();
        let mut big = vec![0u8; 4096];
        e.try_fill(&mut big).unwrap();
        assert!(big.iter().any(|b| *b != 0));
    }

    #[test]
    fn unit_f64_in_range() {
        let e = OsEntropy::new().unwrap();
        for _ in 0..64 {
            assert!((0.0..1.0).contains(&e.unit_f64()));
        }
    }

    #[test]
    fn fill_with_retries_then_succeeds() {
        let calls = Cell::new(0);
        let source = |d: &mut [u8]| {
            calls.set(calls.get() + 1);
            if calls.get() < 3 {
                Err(EntropyError::Unavailable)
            } else {
                d.fill(7);
                Ok(())
            }
        };
        let mut buf = [0u8; 4];
        assert_eq!(fill_with(&source, &mut buf, 3), Ok(()));
        assert_eq!(buf, [7; 4]);
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn fill_with_reports_persistent_failure() {
        let calls = Cell::new(0);
        let source = |_: &mut [u8]| {
            calls.set(calls.get() + 1);
            Err(EntropyError::Unavailable)
        };
        let mut buf = [0u8; 4];
        assert_eq!(
            fill_with(&source, &mut buf, 3),
            Err(EntropyError::Unavailable)
        );
        assert_eq!(calls.get(), 3);
        // Zero attempts still tries once.
        calls.set(0);
        assert!(fill_with(&source, &mut buf, 0).is_err());
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn try_v4_takes_os_entropy() {
        use pawells_core::ids::{SharedEntropy, Uuid};
        let e = OsEntropy::new().unwrap();
        let a = Uuid::try_v4(&e).unwrap();
        let b = Uuid::try_v4(&e).unwrap();
        assert_eq!(a.version(), 4);
        assert_ne!(a, b);
        // Through the forwarding impls and a shared trait object.
        let boxed: Box<dyn CryptoEntropy> = Box::new(e);
        assert_eq!(Uuid::try_v4(&boxed).unwrap().version(), 4);
        let shared: Arc<dyn SharedEntropy> = Arc::new(e);
        let mut buf = [0u8; 32];
        Entropy::try_fill(&*shared, &mut buf).unwrap();
        assert_ne!(buf, [0u8; 32]);
    }

    #[test]
    fn trait_try_fill_overrides_the_default() {
        let e = OsEntropy::new().unwrap();
        let source: &dyn CryptoEntropy = &e;
        source.try_fill(&mut []).unwrap();
        let mut buf = [0u8; 64];
        source.try_fill(&mut buf).unwrap();
        assert!(buf.iter().any(|b| *b != 0));
    }

    #[test]
    fn port_try_fill_reports_failure_once_without_retry() {
        let calls = Cell::new(0);
        let source = |_: &mut [u8]| {
            calls.set(calls.get() + 1);
            Err(EntropyError::Unavailable)
        };
        let mut buf = [0u8; 4];
        assert_eq!(
            port_try_fill(&source, &mut buf),
            Err(pawells_core::ids::EntropyError::new())
        );
        assert_eq!(calls.get(), 1);
        // An empty buffer never reaches the source.
        assert_eq!(port_try_fill(&source, &mut []), Ok(()));
        assert_eq!(calls.get(), 1);
        assert_eq!(
            try_fill_from(&source, &mut buf),
            Err(EntropyError::Unavailable)
        );
    }

    #[test]
    fn error_message_is_fixed() {
        assert_eq!(
            EntropyError::Unavailable.to_string(),
            "operating-system entropy source unavailable"
        );
    }
}
