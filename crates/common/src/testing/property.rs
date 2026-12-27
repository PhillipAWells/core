//! A fixed-seed property loop. No shrinking: a failure reports the seed and case number, and the
//! same seed reproduces it.

use super::XorShift;

/// Runs `property` for `cases` iterations with a generator seeded from `seed`.
///
/// The closure returns `Err(reason)` to fail a case. The panic message names the seed, the case
/// index and the reason, so the failure can be replayed with the same arguments.
///
/// # Panics
///
/// When the property returns `Err` for any case.
///
/// ```
/// use pawells_common::testing::property;
///
/// property::check(0xC0FFEE, 100, |rng| {
///     let a = rng.below(1000);
///     let b = rng.below(1000);
///     if a + b == b + a { Ok(()) } else { Err(format!("{a} {b}")) }
/// });
/// ```
pub fn check<F>(seed: u64, cases: usize, mut property: F)
where
    F: FnMut(&mut XorShift) -> Result<(), String>,
{
    let mut rng = XorShift::new(seed);
    for case in 0..cases {
        if let Err(reason) = property(&mut rng) {
            panic!("property failed (seed {seed:#x}, case {case}): {reason}");
        }
    }
}
