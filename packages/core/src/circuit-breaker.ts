import type { TErrorMetadata } from './error/base-error.js';

import { BaseError } from './error/base-error.js';
import { assertPositiveCount } from './internal/assert-count.js';
import { assertDelay, monotonicNow } from './internal/timing.js';

/**
 * Circuit breaker state: `'closed'` (calls flow), `'open'` (calls rejected), `'halfOpen'` (probing).
 */
export type TCircuitState = 'closed' | 'open' | 'halfOpen';

/**
 * Options for {@link CircuitBreaker}.
 */
export interface ICircuitBreakerOptions {
	/**
	 * Consecutive failures in the closed state that open the circuit. At least 1.
	 * @default 5
	 */
	failureThreshold?: number;

	/**
	 * Milliseconds the circuit stays open before moving to half-open.
	 * @default 30000
	 */
	resetTimeoutMs?: number;

	/**
	 * Successes in the half-open state required to close the circuit. At least 1.
	 * @default 1
	 */
	successThreshold?: number;

	/**
	 * Most probes {@link CircuitBreaker.Execute} runs at once while half-open; further calls are
	 * rejected until a probe finishes. At least 1; `Infinity` means no limit.
	 * @default 1
	 */
	maxHalfOpenProbes?: number;
}

/**
 * Thrown by {@link CircuitBreaker.Execute} when the circuit is open, or half-open with every probe slot
 * taken.
 */
export class CircuitOpenError extends BaseError<TErrorMetadata> {
	/**
	 * Creates the error with the message `'Circuit breaker is open'` and `Code` `'CIRCUIT_OPEN'`.
	 */
	constructor() {
		super('Circuit breaker is open', { code: 'CIRCUIT_OPEN' });
	}
}

/** Why `signal` aborted. Some older engines do not record a reason. */
function abortReason(signal: AbortSignal): unknown {
	return signal.reason ?? new Error('Aborted');
}

/** Settles as `fn()` does, unless `signal` aborts first. */
async function unlessAborted<T>(fn: () => Promise<T>, signal: AbortSignal): Promise<T> {
	let onAbort!: () => void;
	const aborted = new Promise<never>((_resolve, reject) => {
		onAbort = (): void => reject(abortReason(signal));
	});
	aborted.catch(() => {});
	// Listening before `fn` runs, and first in the race, so that what `fn` does on abort cannot win
	signal.addEventListener('abort', onAbort, { once: true });
	try {
		return await Promise.race([aborted, fn()]);
	} finally {
		signal.removeEventListener('abort', onAbort);
	}
}

/**
 * Closed / open / half-open circuit breaker. Time is read from
 * `performance.now`, so changes of the system clock have no effect, or from `Date.now` where that is missing.
 *
 * - Closed: failures are counted; `failureThreshold` consecutive failures open the circuit. A success resets the count.
 * - Open: calls are rejected until `resetTimeoutMs` has elapsed, then the circuit is half-open.
 * - Half-open: `successThreshold` successes close the circuit; any failure reopens it. `Execute` runs
 *   at most `maxHalfOpenProbes` calls at once.
 *
 * @example
 * ```typescript
 * const breaker = new CircuitBreaker({ failureThreshold: 3, resetTimeoutMs: 10_000 });
 * const result = await breaker.Execute(() => callService());
 * ```
 */
export class CircuitBreaker {
	private readonly failureThreshold: number;
	private readonly resetTimeoutMs: number;
	private readonly successThreshold: number;
	private readonly maxHalfOpenProbes: number;
	/** Half-open calls of `Execute` that have not finished. */
	private probes = 0;
	private state: TCircuitState = 'closed';
	private failures = 0;
	private successes = 0;
	private openedAt = 0;
	/** Counts openings and resets, to tell which calls are out of date. */
	private generation = 0;

	/**
	 * @param options - Thresholds and reset timeout; see {@link ICircuitBreakerOptions} for defaults
	 * @throws {Error} If a threshold is not a positive integer, `maxHalfOpenProbes` is neither a positive
	 * integer nor `Infinity`, or the timeout is negative or `NaN`
	 */
	constructor(options: ICircuitBreakerOptions = {}) {
		this.failureThreshold = options.failureThreshold ?? 5;
		this.resetTimeoutMs = options.resetTimeoutMs ?? 30000;
		this.successThreshold = options.successThreshold ?? 1;
		this.maxHalfOpenProbes = options.maxHalfOpenProbes ?? 1;
		assertPositiveCount(this.failureThreshold, 'CircuitBreaker failureThreshold');
		assertPositiveCount(this.successThreshold, 'CircuitBreaker successThreshold');
		if (this.maxHalfOpenProbes !== Infinity) {
			assertPositiveCount(this.maxHalfOpenProbes, 'CircuitBreaker maxHalfOpenProbes');
		}
		assertDelay(this.resetTimeoutMs, 'CircuitBreaker resetTimeoutMs');
	}

	/**
	 * Current state. Reading it transitions `open` to `halfOpen` once `resetTimeoutMs` has elapsed.
	 */
	public get State(): TCircuitState {
		if (this.state === 'open' && monotonicNow() - this.openedAt >= this.resetTimeoutMs) {
			this.state = 'halfOpen';
			this.successes = 0;
			this.probes = 0;
		}
		return this.state;
	}

	/**
	 * Whether a call may proceed now: `true` unless the circuit is open, or half-open with every probe
	 * slot taken.
	 */
	public get CanExecute(): boolean {
		const state = this.State;
		return state === 'closed' || (state === 'halfOpen' && this.probes < this.maxHalfOpenProbes);
	}

	/**
	 * Records a successful call: resets the failure count when closed; counts toward closing when half-open.
	 */
	public RecordSuccess(): void {
		if (this.State === 'halfOpen') {
			this.successes++;
			if (this.successes >= this.successThreshold) {
				this.Reset();
			}
			return;
		}
		this.failures = 0;
	}

	/**
	 * Records a failed call: reopens when half-open; counts toward opening when closed.
	 */
	public RecordFailure(): void {
		const state = this.State;
		if (state === 'halfOpen') {
			this.Open();
			return;
		}
		if (state === 'closed') {
			this.failures++;
			if (this.failures >= this.failureThreshold) {
				this.Open();
			}
		}
	}

	/**
	 * Runs `fn` through the breaker, recording its outcome: a resolution calls `RecordSuccess`, a
	 * rejection or synchronous throw calls `RecordFailure` and is rethrown unchanged. While half-open,
	 * at most `maxHalfOpenProbes` calls run at once. The outcome of a call that started before the
	 * circuit last opened or was reset is not recorded.
	 *
	 * A probe holds its slot until `fn` settles. Pass `signal` to give a call up sooner, for example
	 * when `fn` may never settle: once it aborts, the call rejects with the signal's `reason`, frees its
	 * slot and records nothing, whatever `fn` does afterwards. `signal` is not passed to `fn`. To count
	 * a timeout as a failure, make `fn` itself reject instead.
	 *
	 * @param fn - The guarded operation
	 * @param signal - Gives the call up without recording an outcome
	 * @returns The resolved value of `fn`
	 * @throws {CircuitOpenError} Rejects with this, without calling `fn`, if `CanExecute` is `false`
	 * @throws The reason of `signal` if it aborts before `fn` settles; `fn` is not called if it already has
	 * @throws Any error from `fn`, after recording the failure
	 */
	public async Execute<T>(fn: () => Promise<T>, signal?: AbortSignal): Promise<T> {
		if (signal?.aborted) {
			throw abortReason(signal);
		}
		if (!this.CanExecute) {
			throw new CircuitOpenError();
		}
		const { generation } = this;
		const probe = this.state === 'halfOpen';
		if (probe) this.probes++;

		// An opening or reset since admission has already cleared the slot
		const finish = (record?: () => void): void => {
			if (generation !== this.generation) return;
			if (probe) this.probes--;
			record?.();
		};

		try {
			const result = await (signal ? unlessAborted(fn, signal) : fn());
			finish(() => this.RecordSuccess());
			return result;
		} catch (error) {
			if (signal?.aborted) {
				finish();
				throw abortReason(signal);
			}
			finish(() => this.RecordFailure());
			throw error;
		}
	}

	/**
	 * Forces the circuit closed and clears all counters.
	 */
	public Reset(): void {
		this.generation++;
		this.state = 'closed';
		this.failures = 0;
		this.successes = 0;
		this.probes = 0;
		this.openedAt = 0;
	}

	private Open(): void {
		this.generation++;
		this.state = 'open';
		this.openedAt = monotonicNow();
		this.failures = 0;
		this.successes = 0;
		this.probes = 0;
	}
}
