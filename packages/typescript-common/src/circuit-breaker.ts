import type { TErrorMetadata } from './error/base-error.js';

import { BaseError } from './error/base-error.js';
import { assertCount } from './internal/assert-count.js';
import { assertDelay } from './internal/timing.js';

/**
 * Circuit breaker state: `'closed'` (calls flow), `'open'` (calls rejected), `'halfOpen'` (probing).
 */
export type TCircuitState = 'closed' | 'open' | 'halfOpen';

/**
 * Options for {@link CircuitBreaker}.
 */
export interface ICircuitBreakerOptions {
	/**
	 * Consecutive failures in the closed state that open the circuit.
	 * @default 5
	 */
	failureThreshold?: number;

	/**
	 * Milliseconds the circuit stays open before moving to half-open.
	 * @default 30000
	 */
	resetTimeoutMs?: number;

	/**
	 * Successes in the half-open state required to close the circuit.
	 * @default 1
	 */
	successThreshold?: number;
}

/**
 * Thrown by {@link CircuitBreaker.Execute} when the circuit is open.
 */
export class CircuitOpenError extends BaseError<TErrorMetadata> {
	/**
	 * Creates the error with the message `'Circuit breaker is open'` and `Code` `'CIRCUIT_OPEN'`.
	 */
	constructor() {
		super('Circuit breaker is open', { code: 'CIRCUIT_OPEN' });
	}
}

/**
 * Closed / open / half-open circuit breaker. Time is read through `Date.now`.
 *
 * - Closed: failures are counted; `failureThreshold` consecutive failures open the circuit. A success resets the count.
 * - Open: calls are rejected until `resetTimeoutMs` has elapsed, then the circuit is half-open.
 * - Half-open: `successThreshold` successes close the circuit; any failure reopens it.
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
	private state: TCircuitState = 'closed';
	private failures = 0;
	private successes = 0;
	private openedAt = 0;
	/** Counts openings and resets, to tell which calls are out of date. */
	private generation = 0;

	/**
	 * @param options - Thresholds and reset timeout; see {@link ICircuitBreakerOptions} for defaults
	 * @throws {Error} If a threshold is not a non-negative integer or `Infinity`, or the timeout is negative or `NaN`
	 */
	constructor(options: ICircuitBreakerOptions = {}) {
		this.failureThreshold = options.failureThreshold ?? 5;
		this.resetTimeoutMs = options.resetTimeoutMs ?? 30000;
		this.successThreshold = options.successThreshold ?? 1;
		// A threshold of 0 behaves as 1; NaN would never be reached
		assertCount(this.failureThreshold, 'CircuitBreaker failureThreshold');
		assertCount(this.successThreshold, 'CircuitBreaker successThreshold');
		assertDelay(this.resetTimeoutMs, 'CircuitBreaker resetTimeoutMs');
	}

	/**
	 * Current state. Reading it transitions `open` to `halfOpen` once `resetTimeoutMs` has elapsed.
	 */
	public get State(): TCircuitState {
		if (this.state === 'open' && Date.now() - this.openedAt >= this.resetTimeoutMs) {
			this.state = 'halfOpen';
			this.successes = 0;
		}
		return this.state;
	}

	/**
	 * Whether a call may proceed now (`true` unless the circuit is open).
	 */
	public get CanExecute(): boolean {
		return this.State !== 'open';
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
	 * rejection calls `RecordFailure` and is rethrown unchanged. Half-open does not limit the number
	 * of concurrent probe calls. The outcome of a call that started before the circuit last opened or
	 * was reset is not recorded.
	 *
	 * @param fn - The guarded operation
	 * @returns The resolved value of `fn`
	 * @throws {CircuitOpenError} Rejects with this, without calling `fn`, if the circuit is open
	 * @throws Any error from `fn`, after recording the failure
	 */
	public async Execute<T>(fn: () => Promise<T>): Promise<T> {
		if (!this.CanExecute) {
			throw new CircuitOpenError();
		}
		const { generation } = this;
		try {
			const result = await fn();
			if (generation === this.generation) this.RecordSuccess();
			return result;
		} catch (error) {
			if (generation === this.generation) this.RecordFailure();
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
		this.openedAt = 0;
	}

	private Open(): void {
		this.generation++;
		this.state = 'open';
		this.openedAt = Date.now();
		this.failures = 0;
		this.successes = 0;
	}
}
