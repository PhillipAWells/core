//! Helpers shared by the integration tests (`mod common;`), kept out of the crate's public API.
//!
//! The wall-clock budget mirrors the crate's unit-test helper `secrets::patterns::test_support`
//! (`REDOS_BUDGET`, `TIME_BUDGET_SCALE_ENV`, `scaled_budget`), which integration tests cannot
//! reach; keep the two in step.

// Test code may use threads, time and files; see clippy.toml.
#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::time::{Duration, Instant};

/// Base wall-clock budget for a large or adversarial scan. The engine is linear-time, so this
/// guards against pathological (quadratic or worse) slowdowns rather than measuring speed, and is
/// generous enough for an unoptimized coverage build on a loaded machine.
const REDOS_BUDGET: Duration = Duration::from_secs(60);

/// Environment variable holding a positive integer that multiplies every wall-clock budget in the
/// tests, for very slow machines. An unset, unparsable or zero value means 1.
const TIME_BUDGET_SCALE_ENV: &str = "PAWELLS_CORE_TIME_BUDGET_SCALE";

/// `base` multiplied by the [`TIME_BUDGET_SCALE_ENV`] factor (default 1).
fn scaled_budget(base: Duration) -> Duration {
    let scale = std::env::var(TIME_BUDGET_SCALE_ENV)
        .ok()
        .and_then(|value| value.trim().parse::<u32>().ok())
        .filter(|&scale| scale > 0)
        .unwrap_or(1);
    base.saturating_mul(scale)
}

/// Runs `body`, asserts it finished within the scaled [`REDOS_BUDGET`] and returns its result.
pub fn within_budget<T>(label: &str, body: impl FnOnce() -> T) -> T {
    let budget = scaled_budget(REDOS_BUDGET);
    let started = Instant::now();
    let result = body();
    let elapsed = started.elapsed();
    assert!(
        elapsed < budget,
        "{label} took {elapsed:?}, budget {budget:?}"
    );
    result
}
