/** `setTimeout` treats a longer delay as 1 ms. */
export const MAX_TIMER_DELAY = 2 ** 31 - 1;

/**
 * Rejects a delay or factor that is not a number from 0 to `limit`.
 *
 * @throws {Error} If `value` is out of range
 */
export function assertDelay(value: number, name: string, limit: number = Infinity): void {
	if (typeof value === 'number' && value >= 0 && value <= limit) return;
	throw new Error(`${name} must be a non-negative number, received ${String(value)}`);
}

/**
 * Rejects delays and factors that cannot give a usable delay: a negative or `NaN` value, a jitter
 * factor above 1, and a multiplier below 1 or infinite. The `'linear'` strategy ignores the
 * multiplier, so any value of it passes.
 *
 * @throws {Error} If an option is out of range
 */
export function assertBackoff(
	options: {
		initialDelay: number;
		maxDelay: number;
		backoffMultiplier: number;
		backoffStrategy?: 'exponential' | 'linear';
		jitterFactor: number;
	},
	prefix = 'ComputeBackoffDelay',
): void {
	assertDelay(options.initialDelay, `${prefix} initialDelay`, Number.MAX_VALUE);
	assertDelay(options.maxDelay, `${prefix} maxDelay`);
	if (options.backoffStrategy !== 'linear') {
		assertDelay(options.backoffMultiplier, `${prefix} backoffMultiplier`, Number.MAX_VALUE);
		if (options.backoffMultiplier < 1) {
			throw new Error(`${prefix} backoffMultiplier must be at least 1, received ${options.backoffMultiplier}`);
		}
	}
	const { jitterFactor } = options;
	if (typeof jitterFactor !== 'number' || !(jitterFactor >= 0 && jitterFactor <= 1)) {
		throw new Error(`${prefix} jitterFactor must be a number from 0 to 1, received ${String(jitterFactor)}`);
	}
}

/**
 * Milliseconds from an arbitrary start that changes of the system clock do not affect. Falls back to
 * `Date.now` in a runtime without `performance`.
 */
export function monotonicNow(): number {
	const { performance } = globalThis as { performance?: { now?: () => number } };
	return typeof performance?.now === 'function' ? performance.now() : Date.now();
}

/** A pending call made by {@link startTimer}. */
export interface ITimer {
	/** The handle of the step now pending. */
	readonly handle: ReturnType<typeof setTimeout>;
	cancel(): void;
}

/**
 * Calls `callback` after `ms` milliseconds. A delay longer than one timer holds is waited out in steps,
 * so the call is never early; with `Infinity` it is never made. `onStep` sees the handle of each step.
 */
export function startTimer(callback: () => void, ms: number): ITimer {
	let remaining = ms;
	let handle: ReturnType<typeof setTimeout>;
	const step = (): void => {
		const long = remaining > MAX_TIMER_DELAY;
		handle = setTimeout(
			() => {
				if (!long) return callback();
				remaining -= MAX_TIMER_DELAY;
				step();
			},
			long ? MAX_TIMER_DELAY : remaining,
		);
	};
	step();
	return {
		get handle() {
			return handle;
		},
		cancel: () => clearTimeout(handle),
	};
}
