import { assertDelay, startTimer } from '../internal/timing.js';

/**
 * Normalizes an `AbortSignal.reason` value into an `Error` for rejecting an aborted {@link Sleep}.
 *
 * @param reason - The signal's `reason` value (may be `undefined`, an `Error`, or anything else)
 * @returns `reason` as-is if it is already an `Error`, otherwise a generic abort `Error`
 * @internal
 */
function ToSleepAbortError(reason: unknown): Error {
	return reason instanceof Error ? reason : new Error('Sleep aborted');
}

/**
 * Returns a `Promise` that resolves after `ms` milliseconds, optionally cancellable early via an
 * `AbortSignal`.
 *
 * @param ms - Number of milliseconds to wait
 * @param signal - Optional `AbortSignal`; if it aborts before `ms` elapses, the returned promise
 *   rejects immediately instead of waiting out the full duration. Rejects with `signal.reason` if
 *   it is an `Error`, otherwise with `Error('Sleep aborted')`. Without `signal` the promise
 *   always resolves after `ms`. A second argument that is not a signal is ignored, such as the
 *   index that `Array.prototype.map` passes.
 * @returns A `Promise` that resolves (with `void`) after the delay, or rejects early if aborted
 * @throws Rejects (the function is `async`, so it never throws synchronously) if `signal` is
 *   already aborted when called, or aborts before `ms` elapses
 *
 * @example
 * ```typescript
 * await Sleep(500); // pause for 500 ms
 *
 * // Retry with back-off:
 * for (let i = 0; i < 3; i++) {
 *   try { return await fetchData(); }
 *   catch { await Sleep(100 * 2 ** i); }
 * }
 *
 * // Cancellable sleep:
 * const controller = new AbortController();
 * const sleeping = Sleep(10_000, controller.signal);
 * controller.abort(); // sleeping rejects immediately instead of waiting 10s
 * ```
 *
 * A delay longer than one timer holds (2^31 - 1 ms) is waited out in steps, so the sleep never ends
 * early. With `Infinity` it ends only when `signal` aborts.
 *
 * @throws {Error} If `ms` is negative, `NaN` or not a number (the promise rejects)
 */
export async function Sleep(ms: number, signal?: AbortSignal): Promise<void> {
	assertDelay(ms, 'Sleep ms');
	// Anything else is ignored, so that Sleep can be passed to `Array.prototype.map`
	const abortSignal = typeof signal?.addEventListener === 'function' ? signal : undefined;
	if (abortSignal?.aborted) {
		throw ToSleepAbortError(abortSignal.reason);
	}

	await new Promise<void>((resolve, reject) => {
		const timer = startTimer(() => {
			abortSignal?.removeEventListener('abort', onAbort);
			resolve();
		}, ms);

		function onAbort(): void {
			timer.cancel();
			reject(ToSleepAbortError(abortSignal?.reason));
		}

		abortSignal?.addEventListener('abort', onAbort, { once: true });
	});
}
