import { assertBackoff } from './internal/timing.js';

/**
 * Options for {@link ComputeBackoffDelay}.
 */
export interface IBackoffOptions {
	/** Delay in milliseconds for the first attempt (attempt `0`). */
	initialDelay: number;

	/** Upper bound in milliseconds, jitter included. `Infinity` means no limit. */
	maxDelay: number;

	/** Growth factor per attempt for the `'exponential'` strategy, at least 1. Ignored by `'linear'`. */
	backoffMultiplier: number;

	/** Backoff curve: `'exponential'` (`initialDelay * backoffMultiplier ** attempt`) or `'linear'` (`initialDelay * (attempt + 1)`). */
	backoffStrategy: 'exponential' | 'linear';

	/** Jitter magnitude from 0 to 1 as a fraction of the capped delay (e.g. `0.2` for ±20%); `0` disables jitter. */
	jitterFactor: number;
}

/** An injected random value as a fraction from 0 to 1; one that is not finite is the midpoint. */
function unitInterval(value: number): number {
	return Number.isFinite(value) ? Math.min(Math.max(value, 0), 1) : 0.5;
}

/**
 * Computes the delay before the next retry. Pure and deterministic for a given `random`.
 *
 * The base delay follows `opts.backoffStrategy`, is capped at `opts.maxDelay`, then offset by
 * jitter of `±jitterFactor` of the capped delay (`random() * 2 - 1` scaled). The result is
 * floored, never negative and never above `opts.maxDelay`.
 *
 * @param attempt - Zero-based attempt number that just failed
 * @param opts - Backoff curve, cap and jitter options
 * @param random - Source of uniform values in `[0, 1)`; inject for deterministic results. A value that
 * is not finite counts as `0.5` (no jitter), and any other is clamped to the range from 0 to 1
 * @returns The delay in milliseconds, from 0 to `maxDelay`
 * @throws {Error} If a delay is negative or `NaN`, `initialDelay` is infinite, `jitterFactor` is not
 * from 0 to 1, or the multiplier of an exponential curve is below 1, infinite or `NaN`
 *
 * @example
 * ```typescript
 * ComputeBackoffDelay(2, { initialDelay: 100, maxDelay: 1000, backoffMultiplier: 2, backoffStrategy: 'exponential', jitterFactor: 0 }); // 400
 * ```
 */
export function ComputeBackoffDelay(attempt: number, opts: IBackoffOptions, random: () => number = Math.random): number {
	const { initialDelay, maxDelay, backoffMultiplier, backoffStrategy, jitterFactor } = opts;
	assertBackoff(opts);
	// 0 stays 0 even when the multiplier overflows to Infinity
	const growth = backoffStrategy === 'linear' ? attempt + 1 : Math.pow(backoffMultiplier, attempt);
	const baseDelay = initialDelay === 0 ? 0 : initialDelay * growth;
	// An unlimited delay that overflows is held at the longest timer
	const capped = Math.min(baseDelay, maxDelay, Number.MAX_SAFE_INTEGER);
	const jitter = jitterFactor > 0 ? capped * jitterFactor * (unitInterval(random()) * 2 - 1) : 0;
	return Math.min(Math.max(0, Math.floor(capped + jitter)), maxDelay);
}
