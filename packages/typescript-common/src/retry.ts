/**
 * Default retry configuration
 */
import { assertCount } from './internal/assert-count.js';

const DEFAULT_RETRY_CONFIG: Readonly<Required<IRetryConfig>> = Object.freeze({
	maxRetries: 3,
	initialDelay: 1000,
	maxDelay: 30000,
	backoffMultiplier: 2,
	onError: async (_error: unknown, config: Required<IRetryConfig>, attempt: number) => {
		return attempt < config.maxRetries;
	},
});
/** `setTimeout` treats a longer delay as 1 ms. */
const MAX_TIMER_DELAY = 2 ** 31 - 1;

function assertDelay(value: number, name: string, limit: number): void {
	if (typeof value === 'number' && value >= 0 && value <= limit) return;
	throw new Error(`WithRetry ${name} must be a non-negative number, received ${String(value)}`);
}

/**
 * Retry configuration options
 */
export interface IRetryConfig {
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
	 * Maximum delay in milliseconds between retries, jitter included. `Infinity` means no limit.
	 * @default 30000
	 */
	maxDelay?: number;
	/**
	 * Backoff multiplier for exponential backoff
	 * @default 2
	 */
	backoffMultiplier?: number;
	/**
	 * Optional callback invoked after each failed attempt.
	 *
	 * @param error - The error thrown by the last attempt.
	 * @param config - The resolved retry configuration (with defaults applied).
	 * @param attempt - The current attempt number (0-based).
	 * @returns A promise resolving to `true` to continue retrying, or `false` to stop.
	 */
	onError?: (error: unknown, config: Required<IRetryConfig>, attempt: number) => boolean | Promise<boolean>;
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
 * @param fn - Async function to execute
 * @param config - Optional retry configuration. Defaults from `DEFAULT_RETRY_CONFIG` are merged.
 * @returns The resolved value of `fn` on success
 * @throws The last error thrown by `fn` if all retry attempts are exhausted
 * @throws {Error} Rejects without calling `fn` if `maxRetries` or a delay setting is invalid
 * @throws Any error from `fn` immediately, without retrying, when a custom `onError` returns `false`
 *
 * @example
 * ```typescript
 * const result = await WithRetry(() => fetch('https://api.example.com/data'), {
 *   maxRetries: 5,
 *   initialDelay: 500,
 * });
 * ```
 */
export async function WithRetry<T>(fn: () => Promise<T>, config: IRetryConfig = {}): Promise<T> {
	const mergedConfig: Required<IRetryConfig> = { ...DEFAULT_RETRY_CONFIG, ...config };
	const { maxRetries, initialDelay, maxDelay, backoffMultiplier, onError } = mergedConfig;
	assertCount(maxRetries, 'WithRetry maxRetries');
	assertDelay(initialDelay, 'initialDelay', Number.MAX_VALUE);
	assertDelay(maxDelay, 'maxDelay', Infinity);
	assertDelay(backoffMultiplier, 'backoffMultiplier', Number.MAX_VALUE);
	let lastError: Error | undefined;
	for (let attempt = 0; attempt <= maxRetries; attempt++) {
		try {
			return await fn();
		} catch (error) {
			lastError = error instanceof Error ? error : new Error(String(error));
			// Don't retry on last attempt
			if (attempt === maxRetries) break;
			// Check if error is retryable
			if (onError && (await onError(error, mergedConfig, attempt)) === false) throw error;
			// Calculate delay and wait
			// 0 stays 0 even when the multiplier overflows to Infinity
			const exponentialDelay = initialDelay === 0 ? 0 : initialDelay * Math.pow(backoffMultiplier, attempt);
			const delayWithCap = Math.min(exponentialDelay, maxDelay, MAX_TIMER_DELAY);
			// Add jitter (±20%)
			const jitter = delayWithCap * 0.2 * (Math.random() * 2 - 1);
			const delay = Math.min(Math.max(0, Math.floor(delayWithCap + jitter)), maxDelay, MAX_TIMER_DELAY);
			await new Promise((resolve) => setTimeout(resolve, delay));
		}
	}
	throw lastError ?? new Error('Max retries exceeded');
}
