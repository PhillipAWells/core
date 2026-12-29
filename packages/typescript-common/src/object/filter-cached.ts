import { describeValue } from '../internal/cache-key.js';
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
 * @returns A cached filter function `(cursor, filter) => boolean` that returns
 * `true` if the object matches the filter criteria, or `false` if it does not. An empty
 * filter argument (no properties) matches all objects.
 * @remarks
 * Functions in the filter or object are told apart by identity, so a new function instance is a
 * cache miss. A function is assumed to return the same answer for the same value: one that reads
 * changing outside state gets stale results. Objects containing cycles, class instances or
 * accessors are filtered without caching.
 * @example
 * ```typescript
 * const cachedFilter = ObjectFilterCached<User>({ maxCacheSize: 500 });
 * const isAdmin = cachedFilter(user, { role: 'admin' });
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
		const filterOptions = {
			useDeepEqual,
			caseInsensitiveStrings,
			validatePaths,
		};
		// Describe both by content, telling functions apart by identity
		const filterDescription = describeValue(filter);
		const objectDescription = describeValue(cursor);
		// Cycles, class instances and accessors cannot be described: compute directly
		if (filterDescription === undefined || objectDescription === undefined) {
			return ObjectFilter(cursor, filter, filterOptions);
		}
		// Composite cache key: filterKey:objectKey
		const compositeKey = `${ObjectHash(filterDescription)}:${ObjectHash(objectDescription)}`;
		// Check if we have a cached result
		if (cache.has(compositeKey)) {
			// has() guard guarantees presence — use type assertion instead of ! (ESLint: no-non-null-assertion)
			return cache.get(compositeKey)!;
		}
		// Calculate the result
		const result = ObjectFilter(cursor, filter, filterOptions);
		// Cache the result
		cache.set(compositeKey, result);
		return result;
	};
}
