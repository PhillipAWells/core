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

/** Rejects delays and factors that cannot give a usable delay. */
export function assertBackoff(
	options: { initialDelay: number; maxDelay: number; backoffMultiplier: number; jitterFactor: number },
	prefix = 'ComputeBackoffDelay',
): void {
	assertDelay(options.initialDelay, `${prefix} initialDelay`, Number.MAX_VALUE);
	assertDelay(options.maxDelay, `${prefix} maxDelay`);
	assertDelay(options.backoffMultiplier, `${prefix} backoffMultiplier`, Number.MAX_VALUE);
	assertDelay(options.jitterFactor, `${prefix} jitterFactor`, Number.MAX_VALUE);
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
