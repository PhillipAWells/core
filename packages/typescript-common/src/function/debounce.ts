import { startTimer, type ITimer } from '../internal/timing.js';
import type { TAnyFunction } from './types.js';

/**
 * Creates a debounced version of `fn` that delays execution until after `ms`
 * milliseconds have elapsed since the last invocation.
 *
 * The returned function also exposes a `.cancel()` method to discard any
 * pending invocation.
 *
 * @remarks
 * Debounce differs from throttle in that it **delays execution** until silence.
 * Each call resets the timer; the function executes only after `ms` milliseconds
 * of inactivity. Throttle, by contrast, limits calls to **at most once per `ms` milliseconds**
 * regardless of how frequently calls are made.
 *
 * @template T - The wrapped function type
 * @param fn - The function to debounce
 * @param ms - Delay in milliseconds
 * @returns A debounced function with a `.cancel()` method
 *
 * @example
 * ```typescript
 * const save = Debounce((value: string) => api.save(value), 300);
 * input.addEventListener('input', (e) => save(e.target.value));
 *
 * // Cancel a pending call:
 * save.cancel();
 * ```
 */
export function Debounce<T extends TAnyFunction>(
	fn: T,
	ms: number,
): ((...args: Parameters<T>) => void) & {
	cancel: () => void;
} {
	let timer: ITimer | undefined;
	function debounced(...args: Parameters<T>): void {
		timer?.cancel();
		timer = startTimer(() => {
			timer = undefined;
			fn(...args);
		}, ms);
	}
	debounced.cancel = () => {
		timer?.cancel();
		timer = undefined;
	};
	return debounced;
}
