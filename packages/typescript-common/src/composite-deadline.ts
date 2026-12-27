import { assertDelay, startTimer } from './internal/timing.js';

/**
 * Configuration for {@link RunWithCompositeDeadline}.
 *
 * Combines a per-attempt timeout with an overall deadline budget to bound
 * the total time spent in a retry loop (attempts + backoff delays).
 *
 * @property perAttemptTimeoutMs - Timeout for a single attempt, in milliseconds (intended to be passed to `WithRetry` as `timeoutMs`)
 * @property maxAttempts - Total number of attempts (1 + retries)
 * @property maxTotalBudgetMs - Hard cap on the overall budget, in milliseconds (e.g., 20000 for 20 seconds)
 */
export interface TRunWithCompositeDeadlineConfig {
	perAttemptTimeoutMs: number;
	maxAttempts: number;
	maxTotalBudgetMs: number;
}

/**
 * Starts an overall deadline for a retry sequence and returns its handles. Synchronous; it does not
 * run, retry or time out any operation itself.
 *
 * Creates an `AbortController` that aborts after
 * `min(perAttemptTimeoutMs * maxAttempts + 500, maxTotalBudgetMs)` milliseconds. The caller passes
 * `perAttemptTimeoutMs` to `WithRetry` as `timeoutMs` and `overallController.signal` as `signal`,
 * which ends the attempt that is running or the backoff wait when the budget is spent.
 * `WithRetry` then rejects with the signal's reason.
 *
 * The 500 ms is all that the budget allows for backoff waits. The default waits of `WithRetry` are
 * much longer (1 s, then 2 s, each ±20%), so set them: 3 attempts of 5 s with waits of 100 ms and
 * 200 ms fit in the budget of 15.5 s.
 *
 * Always call `cleanup()` (in a `finally`) so the timer does not stay pending after the operation
 * ends.
 *
 * **Usage pattern:**
 * ```ts
 * const compositeDeadline = RunWithCompositeDeadline({
 *   perAttemptTimeoutMs: 5000,
 *   maxAttempts: 3,
 *   maxTotalBudgetMs: 20000
 * });
 *
 * try {
 *   await WithRetry<SomeType>(
 *     async (signal: AbortSignal) => {
 *       // Use signal for fetch/operations: it aborts on either limit
 *     },
 *     {
 *       timeoutMs: compositeDeadline.config.perAttemptTimeoutMs,
 *       signal: compositeDeadline.overallController.signal,
 *       maxRetries: 2,
 *       initialDelay: 100
 *     }
 *   );
 * }
 * finally {
 *   compositeDeadline.cleanup();
 * }
 * ```
 *
 * @param config - Composite deadline configuration
 * @returns `overallController` (aborts when the overall budget elapses), `overallTimeoutHandle`
 * (the pending timer), `config` (the same object that was passed in) and `cleanup` (clears the timer)
 */
export function RunWithCompositeDeadline(config: TRunWithCompositeDeadlineConfig): {
	overallController: AbortController;
	overallTimeoutHandle: ReturnType<typeof setTimeout>;
	config: TRunWithCompositeDeadlineConfig;
	cleanup: () => void;
} {
	// Calculate total budget: (per-attempt × attempts) + backoff overhead, capped at maxTotalBudgetMs
	assertDelay(config.perAttemptTimeoutMs, 'RunWithCompositeDeadline perAttemptTimeoutMs');
	assertDelay(config.maxAttempts, 'RunWithCompositeDeadline maxAttempts');
	assertDelay(config.maxTotalBudgetMs, 'RunWithCompositeDeadline maxTotalBudgetMs');
	const totalBudgetMs = Math.min(config.perAttemptTimeoutMs * config.maxAttempts + 500, config.maxTotalBudgetMs);

	const overallController = new AbortController();
	const timer = startTimer(() => overallController.abort(), totalBudgetMs);

	return {
		overallController,
		// A long budget is waited out in steps, so read the handle when you need it
		get overallTimeoutHandle() {
			return timer.handle;
		},
		config,
		cleanup: () => {
			timer.cancel();
		},
	};
}
