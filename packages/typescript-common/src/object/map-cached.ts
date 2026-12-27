import { MapObject } from './map.js';
import { ObjectHash } from './hash.js';
import { LRUCache } from '../lru-cache.js';
import { DEFAULT_CACHED_OBJECT_MAX_SIZE } from './types.js';
import type { TPropertyMapper, ICachedObjectMapOptions } from './types.js';
/**
 * Creates a cached version of {@link MapObject} for improved performance
 * when mapping the same objects repeatedly.
 *
 * Results are cached by hashing the object. Cache entries are evicted via LRUCache
 * with a fixed capacity limit when the maximum size is reached.
 *
 * @template T - The object type being mapped
 * @param options - Configuration options for cache behaviour
 * @returns A cached map function with parameters:
 *   - `cursor` - The object to be mapped
 *   - `mapper` - Function to map each property value
 *   - `mapperKey` - Optional stable string identifier for the mapper. When omitted,
 *     `Function.toString()` is used as the cache key, which may cause cache collisions
 *     for closures with identical source text but different captured variables.
 *     Always provide an explicit `mapperKey` when the mapper captures mutable state.
 *
 * @warning When `mapperKey` is not provided, the function uses `Function.toString()` as
 * the cache key. This approach is expensive for large functions and causes cache collisions
 * for closures with identical source code but different captured values. Always supply an
 * explicit `mapperKey` to avoid unexpected cache behavior.
 *
 * @example
 * ```typescript
 * const cachedMap = MapObjectCached<User>();
 * const display = await cachedMap(user, (key, value) => String(value));
 * ```
 */
export function MapObjectCached<T extends object>(
	options: ICachedObjectMapOptions = {},
): (cursor: T, mapper: TPropertyMapper<T>, mapperKey?: string) => Record<keyof T, unknown> {
	const { maxCacheSize = DEFAULT_CACHED_OBJECT_MAX_SIZE } = options;
	const cache = new LRUCache<string, Record<keyof T, unknown>>(maxCacheSize);
	return (cursor, mapper, mapperKey) => {
		// Validate inputs
		if (!cursor || typeof cursor !== 'object') {
			return {} as Record<keyof T, unknown>;
		}
		// Use the explicitly provided mapperKey when available.
		// NOTE: When mapperKey is not provided, uses Function.toString() as cache key.
		// This is expensive for large functions and causes cache collisions for closures
		// with identical source code but different captured values.
		// Always provide explicit mapperKey for correct behavior.
		const resolvedMapperKey = mapperKey ?? mapper.toString();
		// Generate a full hash as the cache key for the object being mapped
		let objectKey: string;
		try {
			objectKey = ObjectHash(cursor);
		} catch (e) {
			// Only catch circular reference errors; re-throw all other errors
			if (e instanceof Error && e.message.includes('circular')) {
				// If object has circular references, skip caching and compute directly
				return MapObject(cursor, mapper);
			}
			throw e;
		}
		// Composite cache key: mapperKey:objectKey
		const compositeKey = `${resolvedMapperKey}:${objectKey}`;
		// Check if we have a cached result
		if (cache.has(compositeKey)) {
			// has() guard guarantees presence — use type assertion instead of ! (ESLint: no-non-null-assertion)
			return cache.get(compositeKey)!;
		}
		// Calculate the result
		const result = MapObject(cursor, mapper);
		// Cache the result
		cache.set(compositeKey, result);
		return result;
	};
}
