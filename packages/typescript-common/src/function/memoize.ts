import { describeValue } from '../internal/cache-key.js';
import { LRUCache } from '../lru-cache.js';
/**
 * Memoizes a function using an LRU cache.
 *
 * Returns a memoized version of `fn` that caches results by serialising its
 * arguments with `JSON.stringify` (or a custom `keyFn`).
 *
 * Only suitable for **pure functions** with serialisable arguments.
 * Uses an LRU (Least Recently Used) eviction policy: when the cache reaches
 * `maxCacheSize`, the entry that was accessed least recently is evicted.
 *
 * @template T - The function type to memoize
 * @param fn - The function to memoize
 * @param keyFn - Optional custom cache key function; defaults to JSON.stringify(args)
 * @param maxCacheSize - Maximum number of entries in the cache; defaults to 1000
 * @returns Memoized version of the function
 *
 * @remarks
 * **Custom keyFn strongly recommended.** When `keyFn` is omitted, the default behavior
 * uses `JSON.stringify(args)` as the cache key. This fallback is:
 * - **O(n) performance** — serializing arguments scales linearly with their complexity
 * - **Key-unstable** — different object shapes with identical values produce different keys,
 *   causing cache misses (e.g., `{ a: 1, b: 2 }` vs `{ b: 2, a: 1 }`)
 * For better performance and cache stability, always supply an explicit `keyFn`
 * that extracts a primitive key (e.g., `(id) => \`user:\${id}\`` for ID-based lookups).
 *
 * @warning Do not memoize functions with sensitive parameters (passwords, tokens, API keys).
 * The cache stores return values keyed by serialized arguments, which could expose sensitive
 * data if the cache is inspected or if the keyFn inadvertently includes sensitive data
 * in the cache key. For functions handling sensitive data, consider:
 * - Not memoizing at all
 * - Using a custom keyFn that excludes sensitive parameters
 * - Implementing manual cache invalidation after processing sensitive data
 *
 * @example
 * ```typescript
 * const expensiveCalc = Memoize((n: number) => n * n);
 * expensiveCalc(4); // computed
 * expensiveCalc(4); // cached → same value returned immediately
 *
 * // Custom key function:
 * const getUser = Memoize(fetchUser, (id) => `user:${id}`);
 *
 * // With custom cache size:
 * const cached = Memoize(fn, undefined, 500);
 *
 * const add = (a: number, b: number) => a + b;
 * const cachedAdd = Memoize(add);
 * console.log(cachedAdd(1, 2)); // Computes: 3
 * console.log(cachedAdd(1, 2)); // Returns cached result: 3
 * ```
 */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function Memoize<T extends (...args: any[]) => any>(
	fn: T,
	keyFn?: (...args: Parameters<T>) => string,
	maxCacheSize: number = 1000,
): T {
	const cache = new LRUCache<string, ReturnType<T>>(maxCacheSize);
	return function memoized(...args: Parameters<T>): ReturnType<T> {
		// Arguments that cannot be described faithfully (class instances, cycles) fall back to JSON
		const key = keyFn ? keyFn(...args) : (describeValue(args) ?? `json:${JSON.stringify(args)}`);
		if (cache.has(key)) {
			// PERFORMANCE NOTE: LRUCache.get() calls Map.delete() + Map.set() on every cache hit.
			// For read-heavy workloads, tracking access timestamps would be faster than
			// the delete/reinsert pattern. This is correct for LRU semantics but can be slow
			// for hot cache entries accessed thousands of times per second.
			return cache.get(key)!;
		}
		// SAFETY: TypeScript cannot infer the return type of a generic spread-args call; runtime correctness guaranteed by the memoized function type T
		const result = fn(...args);
		cache.set(key, result);
		return result;
		// SAFETY: The returned function has the same signature as T by construction; runtime behavior matches type contract
	} as T;
}
