#![cfg(feature = "resilience")]

use std::cell::Cell;
use std::time::Duration;

use pawells_common::resilience::{Backoff, BackoffStrategy, ResilienceError, default_random};

fn ms(millis: u64) -> Duration {
    Duration::from_millis(millis)
}

/// 100 ms initial delay, 1 s cap, multiplier 2, no jitter.
fn base() -> Backoff {
    Backoff::default()
        .with_strategy(BackoffStrategy::Exponential)
        .with_initial_delay(ms(100))
        .with_max_delay(ms(1000))
        .with_multiplier(2.0)
        .with_jitter(0.0)
}

#[test]
fn defaults() {
    let backoff = Backoff::default();
    assert_eq!(backoff.strategy, BackoffStrategy::Exponential);
    assert_eq!(backoff.initial_delay, ms(1000));
    assert_eq!(backoff.max_delay, ms(30_000));
    assert!((backoff.multiplier - 2.0).abs() < f64::EPSILON);
    assert!((backoff.jitter - 0.2).abs() < f64::EPSILON);
    assert!(backoff.validate().is_ok());
}

#[test]
fn grows_exponentially() {
    let delays: Vec<_> = (0..4)
        .map(|attempt| base().delay(attempt, || 0.5))
        .collect();
    assert_eq!(delays, [100, 200, 400, 800].map(ms));
}

#[test]
fn grows_linearly() {
    let backoff = base().with_strategy(BackoffStrategy::Linear);
    let delays: Vec<_> = (0..3)
        .map(|attempt| backoff.delay(attempt, || 0.5))
        .collect();
    assert_eq!(delays, [100, 200, 300].map(ms));
}

#[test]
fn linear_ignores_the_multiplier() {
    let backoff = base()
        .with_strategy(BackoffStrategy::Linear)
        .with_initial_delay(ms(50))
        .with_multiplier(10.0);
    let delays: Vec<_> = (0..3)
        .map(|attempt| backoff.delay(attempt, || 0.5))
        .collect();
    assert_eq!(delays, [50, 100, 150].map(ms));
}

#[test]
fn caps_at_max_delay() {
    assert_eq!(base().delay(10, || 0.5), ms(1000));
    let linear = base()
        .with_strategy(BackoffStrategy::Linear)
        .with_initial_delay(ms(1000));
    assert_eq!(linear.with_max_delay(ms(300)).delay(0, || 0.5), ms(300));
}

#[test]
fn saturates_instead_of_overflowing() {
    assert_eq!(base().delay(u32::MAX, || 0.5), ms(1000));
    assert_eq!(base().delay(5000, || 0.5), ms(1000));
    let linear = base().with_strategy(BackoffStrategy::Linear);
    assert_eq!(linear.delay(u32::MAX, || 0.5), ms(1000));
}

#[test]
fn zero_initial_delay_stays_zero_even_with_a_degenerate_multiplier() {
    let backoff = base()
        .with_initial_delay(Duration::ZERO)
        .with_multiplier(f64::INFINITY);
    assert_eq!(backoff.delay(3, || 0.5), Duration::ZERO);
}

#[test]
fn applies_jitter_deterministically() {
    let backoff = base().with_jitter(0.5);
    assert_eq!(backoff.delay(0, || 1.0), ms(150));
    assert_eq!(backoff.delay(0, || 0.0), ms(50));
    assert_eq!(backoff.delay(0, || 0.5), ms(100));
}

#[test]
fn jitter_applies_to_the_capped_delay() {
    let backoff = base().with_jitter(0.5);
    assert_eq!(backoff.delay(10, || 0.0), ms(500));
    assert_eq!(backoff.delay(10, || 0.25), ms(750));
}

#[test]
fn jitter_never_exceeds_the_maximum_delay() {
    let backoff = base().with_jitter(0.5);
    assert_eq!(backoff.delay(10, || 1.0), ms(1000));
    // Below the cap, upward jitter is cut off where it would pass it.
    assert_eq!(backoff.delay(3, || 1.0), ms(1000));
    assert_eq!(
        backoff.with_max_delay(Duration::ZERO).delay(0, || 1.0),
        ms(0)
    );
}

#[test]
fn jitter_applies_to_the_linear_curve() {
    let backoff = base()
        .with_strategy(BackoffStrategy::Linear)
        .with_jitter(0.5);
    assert_eq!(backoff.delay(1, || 1.0), ms(300));
}

#[test]
fn random_is_not_called_when_jitter_is_disabled() {
    let calls = Cell::new(0_u32);
    let _ = base().delay(0, || {
        calls.set(calls.get() + 1);
        0.5
    });
    assert_eq!(calls.get(), 0);
}

#[test]
fn random_is_called_once_when_jitter_is_enabled() {
    let calls = Cell::new(0_u32);
    let _ = base().with_jitter(0.2).delay(0, || {
        calls.set(calls.get() + 1);
        0.5
    });
    assert_eq!(calls.get(), 1);
}

#[test]
fn keeps_jitter_within_bounds() {
    let backoff = base().with_jitter(0.2);
    for random in [0.0, 0.25, 0.5, 0.75, 0.999_999] {
        let delay = backoff.delay(0, || random);
        assert!(
            (ms(80)..=ms(120)).contains(&delay),
            "{delay:?} for {random}"
        );
    }
}

#[test]
fn results_are_whole_milliseconds() {
    let backoff = base().with_initial_delay(Duration::from_micros(10_900));
    assert_eq!(backoff.delay(0, || 0.5), ms(10));
    let jittered = base().with_jitter(0.3).delay(0, || 0.7);
    assert_eq!(jittered.subsec_nanos() % 1_000_000, 0);
}

#[test]
fn never_goes_below_zero() {
    // A jitter above 1 is rejected by `validate`, but `delay` must still not underflow.
    let backoff = base().with_jitter(2.0);
    assert_eq!(backoff.delay(0, || 0.0), Duration::ZERO);
}

#[test]
fn delays_follow_the_schedule() {
    let delays: Vec<_> = base().delays_with(|| 0.5).take(5).collect();
    assert_eq!(delays, [100, 200, 400, 800, 1000].map(ms));
}

#[test]
fn delays_draw_one_random_value_per_attempt() {
    let backoff = base().with_jitter(0.5);
    let mut values = [1.0, 0.0, 0.5].into_iter();
    let delays: Vec<_> = backoff
        .delays_with(move || values.next().unwrap_or(0.5))
        .take(3)
        .collect();
    assert_eq!(delays, [150, 100, 400].map(ms));
}

#[test]
fn default_delays_stay_within_jitter_bounds() {
    let backoff = base().with_jitter(0.2);
    for delay in backoff.delays().take(20) {
        assert!(delay <= ms(1200));
    }
    let first = backoff.delays().next();
    assert!(matches!(first, Some(d) if (ms(80)..=ms(120)).contains(&d)));
}

#[test]
fn default_random_is_in_the_unit_interval_and_varies() {
    let values: Vec<f64> = (0..1000).map(|_| default_random()).collect();
    assert!(values.iter().all(|value| (0.0..1.0).contains(value)));
    assert!(values.windows(2).any(|pair| pair[0] != pair[1]));
}

#[test]
fn validate_rejects_bad_settings() {
    let bad = [
        base().with_multiplier(f64::NAN),
        base().with_multiplier(f64::INFINITY),
        base().with_multiplier(f64::NEG_INFINITY),
        base().with_multiplier(-1.0),
        base().with_multiplier(0.0),
        base().with_multiplier(0.99),
        base().with_jitter(-0.1),
        base().with_jitter(1.1),
        base().with_jitter(f64::NAN),
        base().with_jitter(f64::INFINITY),
        base().with_jitter(f64::NEG_INFINITY),
        base().with_initial_delay(ms(2000)),
    ];
    for backoff in bad {
        assert!(
            matches!(
                backoff.validate(),
                Err(ResilienceError::InvalidConfig { .. })
            ),
            "{backoff:?}"
        );
    }
}

#[test]
fn validate_accepts_boundaries() {
    assert!(base().with_jitter(0.0).validate().is_ok());
    assert!(base().with_jitter(1.0).validate().is_ok());
    assert!(base().with_multiplier(1.0).validate().is_ok());
    assert!(base().with_initial_delay(ms(1000)).validate().is_ok());
}

#[test]
fn validate_ignores_the_multiplier_for_the_linear_strategy() {
    let linear = base().with_strategy(BackoffStrategy::Linear);
    for multiplier in [f64::NAN, f64::INFINITY, -1.0, 0.0, 0.5] {
        assert!(linear.with_multiplier(multiplier).validate().is_ok());
    }
}

#[test]
fn delay_sanitises_an_injected_random_value() {
    let backoff = base().with_jitter(0.5);
    // Non-finite values are the neutral midpoint: no jitter offset.
    for random in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(backoff.delay(0, || random), ms(100), "{random}");
    }
    // Finite values are clamped into [0, 1].
    assert_eq!(backoff.delay(0, || -0.5), ms(50));
    assert_eq!(backoff.delay(0, || 1.5), ms(150));
}

#[test]
fn delays_with_sanitises_an_injected_random_value() {
    let delays: Vec<_> = base()
        .with_jitter(0.5)
        .delays_with(|| f64::NAN)
        .take(2)
        .collect();
    assert_eq!(delays, [100, 200].map(ms));
}
