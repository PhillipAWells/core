import type { TAnyFunction } from './types.js';

/**
 * Creates a throttled version of `fn` that invokes at most once per `ms`
 * milliseconds, guaranteeing the final call in a burst is also executed.
 *
 * @remarks
 * Throttle differs from debounce in that it **rate-limits execution** to at most
 * once per `ms` milliseconds. The function executes immediately on the first call,
 * and subsequent calls are batched; the final pending call always executes. Debounce,
 * by contrast, **delays execution** until `ms` milliseconds of silence have elapsed
 * and resets the timer on each call.
 *
 * @template T - The wrapped function type
 * @param fn - The function to throttle
 * @param ms - Minimum interval in milliseconds between invocations
 * @returns A throttled function
 *
 * @example
 * ```typescript
 * const onScroll = Throttle(() => updatePosition(), 100);
 * window.addEventListener('scroll', onScroll);
 * ```
 */
export function Throttle<T extends TAnyFunction>(fn: T, ms: number): (...args: Parameters<T>) => void {
	let lastCall = 0;
	let timer: ReturnType<typeof setTimeout> | undefined;
	let latestArgs: Parameters<T>;
	return function throttled(...args: Parameters<T>): void {
		latestArgs = args;
		const now = Date.now();
		const remaining = ms - (now - lastCall);
		if (remaining <= 0) {
			clearTimeout(timer);
			timer = undefined;
			lastCall = now;
			fn(...latestArgs);
		} else {
			timer ??= setTimeout(() => {
				lastCall = Date.now();
				timer = undefined;
				fn(...latestArgs);
			}, remaining);
		}
	};
}
