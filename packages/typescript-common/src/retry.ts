import type { TErrorMetadata } from './error/base-error.js';

import { ComputeBackoffDelay } from './backoff.js';
import { BaseError } from './error/base-error.js';
import { ToError } from './error/error-utils.js';
import { Sleep } from './function/sleep.js';
import { assertCount } from './internal/assert-count.js';
import { assertBackoff, assertDelay, startTimer } from './internal/timing.js';

/**
 * Retry configuration options
 *
 * @typeParam T - The resolved type of the retried operation, used only to type {@link IRetryConfig.fallback}
 */
export interface IRetryConfig<T = never> {
	/**
	 * Maximum number of retry attempts
	 * @default 3
	 */
	maxRetries?: number;

	/**
	 * Initial delay in milliseconds before first retry
	 * @default 1000
	 */
	initialDelay?: number;

	/**
	 * Maximum delay in milliseconds between retries
	 * @default 30000
	 */
	maxDelay?: number;

	/**
	 * Backoff multiplier for exponential backoff, at least 1; the linear curve ignores it
	 * @default 2
	 */
	backoffMultiplier?: number;

	/**
	 * Backoff curve used to compute the delay before each retry:
	 * - `'exponential'` (default): `initialDelay * backoffMultiplier ** attempt`, capped at `maxDelay`.
	 * - `'linear'`: `initialDelay * (attempt + 1)` — delay increases by a fixed increment
	 *   (`initialDelay`) per attempt rather than multiplicatively — capped at `maxDelay`.
	 *
	 * `backoffMultiplier`/`jitterFactor` continue to apply as documented for `'exponential'`; jitter
	 * is applied identically for both curves.
	 * @default 'exponential'
	 */
	backoffStrategy?: 'exponential' | 'linear';

	/**
	 * Jitter magnitude from 0 to 1 as a fraction of the computed backoff delay (e.g. `0.2` for ±20%). Set to
	 * `0` to disable jitter and use the exact computed (capped) delay every time.
	 * @default 0.2
	 */
	jitterFactor?: number;

	/**
	 * Per-attempt timeout in milliseconds. When set, each attempt races the call to `fn` against
	 * this timeout: `fn` is invoked with an `AbortSignal` that aborts once the timeout elapses (for
	 * implementations that cooperate with cancellation), and — regardless of whether `fn` observes
	 * the signal — the attempt itself is treated as failed (and retried like any other error, or
	 * counted toward exhaustion) once the timeout wins the race.
	 */
	timeoutMs?: number | undefined;

	/**
	 * Cancels the whole call. Once it aborts, the running attempt is given up (its `AbortSignal` aborts
	 * too), a backoff wait ends, no further attempt starts, and {@link WithRetry} rejects with the
	 * signal's `reason`, bypassing `fallback`.
	 */
	signal?: AbortSignal | undefined;

	/**
	 * Value (or zero-argument factory) returned instead of throwing once retry attempts are
	 * exhausted. Only applies to that final "ran out of retries" exhaustion path — a custom
	 * `onError` that returns `false` for a non-retryable error still throws that error immediately,
	 * bypassing `fallback`.
	 */
	fallback?: (T | (() => T | Promise<T>)) | undefined;

	/**
	 * Optional callback invoked after each failed attempt except the final one (when
	 * `attempt === maxRetries` the loop ends without consulting it). Replaces the default, which
	 * returns `attempt < maxRetries`. If it throws or rejects, that error propagates out of
	 * {@link WithRetry} immediately.
	 *
	 * @param error - The raw value thrown by the failed attempt (not normalized with `ToError`).
	 * @param config - The resolved retry configuration (with defaults applied).
	 * @param attempt - The 0-based number of the attempt that just failed.
	 * @returns `true` (or a promise of `true`) to wait and retry; `false` (or a promise of `false`)
	 * to stop and rethrow `error` immediately, bypassing `fallback`.
	 */
	onError?: (error: unknown, config: TResolvedRetryConfig<T>, attempt: number) => boolean | Promise<boolean>;
}

/**
 * Fully resolved {@link IRetryConfig}, as passed to {@link IRetryConfig.onError}: every option that
 * has a concrete default (`maxRetries`, `initialDelay`, `maxDelay`, `backoffMultiplier`,
 * `backoffStrategy`, `jitterFactor`, `onError`) is guaranteed present; `timeoutMs`/`fallback` have no meaningful
 * default and remain optional (as does `signal`), reflecting whether the caller configured them.
 *
 * @typeParam T - The resolved type of the retried operation, used only to type `fallback`
 */
export type TResolvedRetryConfig<T = never> = Required<Omit<IRetryConfig<T>, 'timeoutMs' | 'fallback' | 'signal'>> &
	Pick<IRetryConfig<T>, 'timeoutMs' | 'fallback' | 'signal'>;

/**
 * Numeric/backoff defaults shared by every {@link WithRetry} call that doesn't override them.
 * `onError`, `timeoutMs`, and `fallback` are resolved separately in {@link WithRetry} since their
 * defaults depend on the call's generic `T` (or have no meaningful default at all).
 */
const DEFAULT_RETRY_CONFIG = Object.freeze({
	maxRetries: 3,
	initialDelay: 1000,
	maxDelay: 30000,
	backoffMultiplier: 2,
	backoffStrategy: 'exponential' as const,
	jitterFactor: 0.2,
});

/**
 * Type guard narrowing a {@link IRetryConfig.fallback} value to its zero-argument factory form.
 *
 * @param fallback - The configured fallback value or factory
 * @returns `true` if `fallback` is a callable factory, `false` if it is a literal value
 */
function IsFallbackFactory<T>(fallback: T | (() => T | Promise<T>)): fallback is () => T | Promise<T> {
	return typeof fallback === 'function';
}

/**
 * Metadata carried by {@link RetryTimeoutError}.
 */
export type TRetryTimeoutErrorMetadata = TErrorMetadata & { readonly timeoutMs: number };

/**
 * Thrown by {@link WithRetry} (via its internal per-attempt runner) when a single attempt does not
 * settle before `config.timeoutMs` elapses. Distinctly typed (rather than a bare `Error`) so
 * callers can `instanceof`-check specifically for "this attempt timed out" and distinguish it from
 * any other failure `fn` itself might throw/reject with.
 *
 * @example
 * ```typescript
 * try {
 *   await WithRetry(fn, { timeoutMs: 2000, maxRetries: 0 });
 * } catch (error) {
 *   if (error instanceof RetryTimeoutError) {
 *     console.log(`Timed out after ${error.TimeoutMs}ms`);
 *   }
 * }
 * ```
 */
export class RetryTimeoutError extends BaseError<TRetryTimeoutErrorMetadata> {
	private readonly _timeoutMs: number;

	/**
	 * @param timeoutMs - The per-attempt timeout, in milliseconds, that elapsed
	 */
	constructor(timeoutMs: number) {
		super(`Attempt timed out after ${timeoutMs}ms`, { timeoutMs, code: 'RETRY_ATTEMPT_TIMEOUT' });
		this._timeoutMs = timeoutMs;
	}

	/**
	 * The per-attempt timeout, in milliseconds, that elapsed and triggered this error.
	 */
	public get TimeoutMs(): number {
		return this._timeoutMs;
	}
}

/** Why `signal` aborted. Some older engines do not record a reason. */
function abortReason(signal: AbortSignal): unknown {
	return signal.reason ?? new Error('Aborted');
}

/**
 * Runs `fn` once, giving up when `timeoutMs` elapses or `signal` aborts.
 *
 * @param fn - The attempt to run; receives an `AbortSignal` that aborts when the attempt is given up
 * @param timeoutMs - Timeout in milliseconds, or `undefined` for no timeout
 * @param signal - The caller's signal, if any
 * @returns The resolved value of `fn`
 * @throws {RetryTimeoutError} If `timeoutMs` elapses before `fn` settles
 * @throws The reason of `signal` if it aborts first
 * @throws Any error thrown/rejected by `fn` itself
 */
async function RunAttempt<T>(
	fn: (signal: AbortSignal) => Promise<T>,
	timeoutMs: number | undefined,
	signal: AbortSignal | undefined,
): Promise<T> {
	const controller = new AbortController();
	const timed = timeoutMs !== undefined && timeoutMs !== Infinity;
	// Nothing can give the attempt up, so its signal never aborts
	if (!timed && !signal) return fn(controller.signal);

	let giveUp!: (reason: unknown) => void;
	const givenUp = new Promise<never>((_resolve, reject) => {
		giveUp = reject;
	});
	givenUp.catch(() => {});

	// Rejected before `fn` hears of it, so that whatever `fn` then does cannot win the race
	const onAbort = (): void => {
		giveUp(abortReason(signal!));
		controller.abort(signal!.reason);
	};
	signal?.addEventListener('abort', onAbort, { once: true });
	const timer = timed
		? startTimer(() => {
				giveUp(new RetryTimeoutError(timeoutMs));
				controller.abort();
			}, timeoutMs)
		: undefined;

	try {
		return await Promise.race([fn(controller.signal), givenUp]);
	} finally {
		timer?.cancel();
		signal?.removeEventListener('abort', onAbort);
	}
}

/**
 * Execute an async function with configurable exponential backoff retry logic.
 *
 * By default, retries every error thrown by `fn` (no selectivity) up to `maxRetries` times,
 * with exponential backoff plus ±20% jitter between attempts. To retry only specific
 * ("transient") errors — timeouts, rate limits, network failures, 5xx responses, etc. — and
 * re-throw everything else immediately, supply a custom `onError` in `config` that inspects
 * the error and returns `false` for non-retryable cases.
 *
 * `config.fallback` returns a value instead of throwing once retries are exhausted;
 * `config.timeoutMs` bounds each individual attempt; `config.jitterFactor` adjusts (or disables)
 * backoff jitter. Without them, retries are exhausted by throwing, attempts have no timeout and
 * jitter is ±20%.
 *
 * Runs `fn` at most `maxRetries + 1` times. `onError` is not consulted after the final attempt.
 * Defaults: 3 retries, 1000 ms initial delay, 30000 ms maximum delay, multiplier 2, exponential
 * strategy, jitter 0.2.
 *
 * @param fn - Async function to execute. Receives an `AbortSignal` that aborts once `config.timeoutMs` elapses or
 * `config.signal` aborts, if set.
 * @param config - Optional retry configuration. Defaults from `DEFAULT_RETRY_CONFIG` are merged.
 * @returns The resolved value of `fn` on success, or the resolved `config.fallback` if retries are exhausted and `fallback` is set
 * @throws The last error thrown by `fn` (normalized with `ToError`) if all retry attempts are exhausted and no `fallback` is configured
 * @throws {RetryTimeoutError} When the last attempt exceeded `config.timeoutMs`
 * @throws Any error from `fn` immediately (the raw thrown value, not normalized), without retrying, when `onError` returns `false`
 * @throws Any error thrown or rejected by `onError` itself
 * @throws The reason of `config.signal` once it aborts
 * @throws `Error` when `maxRetries`, a delay or `timeoutMs` is negative or `NaN`, `jitterFactor` is not
 * from 0 to 1, or the multiplier of an exponential curve is below 1 (no attempt runs)
 *
 * @example
 * ```typescript
 * const result = await WithRetry(() => fetch('https://api.example.com/data'), {
 *   maxRetries: 5,
 *   initialDelay: 500,
 * });
 * ```
 *
 * @example
 * ```typescript
 * // Per-attempt timeout, jitter-free backoff, and a fallback on exhaustion
 * const result = await WithRetry(
 *   (signal) => fetch('https://api.example.com/data', { signal }),
 *   { timeoutMs: 2000, jitterFactor: 0, fallback: () => ({ cached: true }) }
 * );
 * ```
 */
export async function WithRetry<T>(fn: (signal: AbortSignal) => Promise<T>, config: IRetryConfig<T> = {}): Promise<T> {
	const defaultOnError = async (_error: unknown, resolvedConfig: TResolvedRetryConfig<T>, attempt: number): Promise<boolean> => {
		return attempt < resolvedConfig.maxRetries;
	};

	const mergedConfig: TResolvedRetryConfig<T> = {
		maxRetries: config.maxRetries ?? DEFAULT_RETRY_CONFIG.maxRetries,
		initialDelay: config.initialDelay ?? DEFAULT_RETRY_CONFIG.initialDelay,
		maxDelay: config.maxDelay ?? DEFAULT_RETRY_CONFIG.maxDelay,
		backoffMultiplier: config.backoffMultiplier ?? DEFAULT_RETRY_CONFIG.backoffMultiplier,
		backoffStrategy: config.backoffStrategy ?? DEFAULT_RETRY_CONFIG.backoffStrategy,
		jitterFactor: config.jitterFactor ?? DEFAULT_RETRY_CONFIG.jitterFactor,
		onError: config.onError ?? defaultOnError,
		timeoutMs: config.timeoutMs,
		signal: config.signal,
		fallback: config.fallback,
	};
	const { maxRetries, initialDelay, maxDelay, backoffMultiplier, backoffStrategy, jitterFactor, onError, timeoutMs, signal, fallback } =
		mergedConfig;

	assertCount(maxRetries, 'WithRetry maxRetries');
	assertBackoff(mergedConfig, 'WithRetry');
	if (timeoutMs !== undefined) assertDelay(timeoutMs, 'WithRetry timeoutMs');

	let lastError: Error | undefined;

	for (let attempt = 0; attempt <= maxRetries; attempt++) {
		if (signal?.aborted) throw abortReason(signal);
		try {
			return await RunAttempt(fn, timeoutMs, signal);
		} catch (error) {
			if (signal?.aborted) throw abortReason(signal);
			lastError = ToError(error);

			// Don't retry on last attempt
			if (attempt === maxRetries) break;

			// Check if error is retryable
			if ((await onError(error, mergedConfig, attempt)) === false) throw error;

			// Calculate delay and wait
			const delay = ComputeBackoffDelay(attempt, { initialDelay, maxDelay, backoffMultiplier, backoffStrategy, jitterFactor });

			// Ends early only through the signal
			await Sleep(delay || 0, signal).catch(() => {
				throw abortReason(signal!);
			});
		}
	}

	if (fallback !== undefined) {
		return IsFallbackFactory(fallback) ? await fallback() : fallback;
	}

	throw lastError ?? new Error('Max retries exceeded');
}
