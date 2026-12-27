/**
 * Configuration options for {@link Once}.
 */
export interface IOnceOptions {
	/**
	 * When `true`, a failed attempt does NOT get cached: a synchronous throw is not remembered, and
	 * a rejected `Promise` returned by `fn` clears the memoized state once it settles, so a later
	 * call re-invokes `fn` fresh instead of replaying the same failure forever. A **successful**
	 * result (sync or the resolved value of a `Promise`) is still cached indefinitely, same as the
	 * default behavior.
	 *
	 * When `false` (the default), the first failure — sync throw or async rejection — is cached the
	 * same way a success would be: a sync throw is rethrown, and the rejected `Promise` is
	 * re-returned, on every subsequent call.
	 * @default false
	 */
	retryOnError?: boolean;
}

/**
 * Returns `true` if `value` is thenable (has a callable `.then`), `false` otherwise.
 *
 * @param value - The value to check
 * @internal
 */
function IsPromiseLike(value: unknown): value is PromiseLike<unknown> {
	return (
		(typeof value === 'object' || typeof value === 'function') && value !== null && typeof (value as { then?: unknown }).then === 'function'
	);
}

/**
 * Wraps `fn` so it can only be called **once**.
 * Subsequent calls return the cached result of the first invocation.
 *
 * @template T - The wrapped function type
 * @param fn - The function to restrict
 * @param options - Optional configuration. `retryOnError` opts into NOT caching a failed attempt
 *   (sync throw, or async rejection when `fn` returns a `Promise`; a thenable is then returned as a
 *   `Promise`, so that its `then` runs once) so a later call retries `fn`
 *   fresh; omitting it caches failures forever too.
 * @returns A wrapped function that executes `fn` at most once (per the caching rules above); the
 *   first successful call forwards its `this` and arguments to `fn`, and later calls ignore
 *   their arguments
 * @throws When the wrapped function throws synchronously and `options.retryOnError` is not set,
 *   the error is cached and re-thrown on all subsequent calls. With `options.retryOnError: true`,
 *   the error is thrown for this call only and NOT cached — the next call retries `fn`.
 *
 * @example
 * ```typescript
 * const init = Once(() => expensiveSetup());
 * init(); // runs expensiveSetup()
 * init(); // no-op — returns cached result
 * ```
 *
 * @example
 * ```typescript
 * // Async singleton that retries fresh after a failed attempt, but stays memoized forever
 * // once it succeeds:
 * const getConnection = Once(() => connectToDatabase(), { retryOnError: true });
 * await getConnection(); // rejects if connectToDatabase() rejects
 * await getConnection(); // retries connectToDatabase() fresh, since the prior attempt failed
 * ```
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function Once<T extends (...args: any[]) => any>(fn: T, options: IOnceOptions = {}): T {
	const retryOnError = options?.retryOnError ?? false;
	let called = false;
	let result: ReturnType<T>;
	let error: unknown;
	let hasError = false;

	return function once(this: unknown, ...args: Parameters<T>): ReturnType<T> {
		if (hasError) {
			throw error;
		}
		if (!called) {
			try {
				const value = fn.apply(this, args) as ReturnType<T>;

				if (retryOnError && IsPromiseLike(value)) {
					// Single-flight while pending; on rejection, clear the memoized state so the
					// next call retries fresh. The promise returned to THIS caller still rejects
					// normally — only the cached state is cleared.
					called = true;
					// Adopted once: each use of `then` on a lazy thenable runs its work again
					const adopted = Promise.resolve(value);
					result = adopted as ReturnType<T>;
					void adopted.catch(() => {
						called = false;
					});
					return result;
				}

				result = value;
				called = true;
			} catch (e) {
				if (retryOnError) {
					throw e;
				}
				error = e;
				hasError = true;
				throw e;
			}
		}
		return result;
	} as T;
}
