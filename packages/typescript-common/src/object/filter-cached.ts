import { ObjectFilter } from './filter.js';
import { ObjectHash } from './hash.js';
import { LRUCache } from '../lru-cache.js';
import { DEFAULT_CACHED_OBJECT_MAX_SIZE } from './types.js';
import type { ICachedObjectFilterOptions, TCachedObjectFilterFunction } from './types.js';
/**
 * Creates a cached version of {@link ObjectFilter} for improved performance
 * when filtering the same objects repeatedly.
 *
 * Results are cached by hashing the filter and object together. When the cache
 * exceeds `maxCacheSize`, the least recently used entries are evicted via LRUCache
 * with a fixed capacity limit.
 *
 * @template T - The object type being filtered
 * @param options - Configuration for both the cache and the underlying filter
 * @returns A cached filter function `(cursor, filter) => Promise<boolean>` that returns
 * `true` if the object matches the filter criteria, or `false` if it does not. An empty
 * filter argument (no properties) matches all objects.
 * @warning Filter objects with function-valued properties are not safely cacheable because
 * {@link ObjectHash} cannot deterministically hash function references. Two different function
 * instances with identical behavior will hash to different values, bypassing the cache and
 * potentially causing unexpected behavior. Avoid passing filters with methods or callbacks.
 * @example
 * ```typescript
 * const cachedFilter = ObjectFilterCached<User>({ maxCacheSize: 500 });
 * const isAdmin = await cachedFilter(user, { role: 'admin' });
 * ```
 */
export function ObjectFilterCached<T extends object>(options: ICachedObjectFilterOptions = {}): TCachedObjectFilterFunction<T> {
	const {
		maxCacheSize = DEFAULT_CACHED_OBJECT_MAX_SIZE,
		useDeepEqual = false,
		caseInsensitiveStrings = false,
		validatePaths = true,
	} = options;
	const cache = new LRUCache<string, boolean>(maxCacheSize);
	return (cursor, filter) => {
		// Validate inputs
		if (!cursor || typeof cursor !== 'object') {
			return false;
		}
		if (!filter || typeof filter !== 'object') {
			return true; // Empty filter matches everything
		}
		// Generate a full hash as the cache key for this filter
		const filterKey = ObjectHash(filter);
		// Generate a full hash as the cache key for the object being filtered
		let objectKey: string;
		try {
			objectKey = ObjectHash(cursor);
		} catch (e) {
			// Only catch circular reference errors; re-throw all other errors
			if (e instanceof Error && e.message.includes('circular')) {
				// If object has circular references, skip caching and compute directly
				const filterOptions = {
					useDeepEqual,
					caseInsensitiveStrings,
					validatePaths,
				};
				return ObjectFilter(cursor, filter, filterOptions);
			}
			throw e;
		}
		// Composite cache key: filterKey:objectKey
		const compositeKey = `${filterKey}:${objectKey}`;
		// Check if we have a cached result
		if (cache.has(compositeKey)) {
			// has() guard guarantees presence — use type assertion instead of ! (ESLint: no-non-null-assertion)
			return cache.get(compositeKey)!;
		}
		// Calculate the result
		const filterOptions = {
			useDeepEqual,
			caseInsensitiveStrings,
			validatePaths,
		};
		const result = ObjectFilter(cursor, filter, filterOptions);
		// Cache the result
		cache.set(compositeKey, result);
		return result;
	};
}
