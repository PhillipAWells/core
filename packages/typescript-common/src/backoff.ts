import { assertBackoff } from './internal/timing.js';

/**
 * Options for {@link ComputeBackoffDelay}.
 */
export interface IBackoffOptions {
	/** Delay in milliseconds for the first attempt (attempt `0`). */
	initialDelay: number;

	/** Upper bound in milliseconds, jitter included. `Infinity` means no limit. */
	maxDelay: number;

	/** Growth factor per attempt for the `'exponential'` strategy. */
	backoffMultiplier: number;

	/** Backoff curve: `'exponential'` (`initialDelay * backoffMultiplier ** attempt`) or `'linear'` (`initialDelay * (attempt + 1)`). */
	backoffStrategy: 'exponential' | 'linear';

	/** Jitter magnitude as a fraction of the capped delay (e.g. `0.2` for ±20%); `0` disables jitter. */
	jitterFactor: number;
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
 * @param random - Source of uniform values in `[0, 1)`; inject for deterministic results
 * @returns The delay in milliseconds, from 0 to `maxDelay`
 * @throws {Error} If a delay, the multiplier or the jitter factor is negative or `NaN`, or if
 * `initialDelay`, `backoffMultiplier` or `jitterFactor` is infinite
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
	const jitter = jitterFactor > 0 ? capped * jitterFactor * (random() * 2 - 1) : 0;
	return Math.min(Math.max(0, Math.floor(capped + jitter)), maxDelay);
}
