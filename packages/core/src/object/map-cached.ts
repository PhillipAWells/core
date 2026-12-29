import { describeValue } from '../internal/cache-key.js';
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
 *   - `mapperKey` - Optional stable string identifier for the mapper. Mappers given the same
 *     key share cached results. When omitted, the mapper is identified by the function itself,
 *     so a new function instance is a cache miss.
 *
 * @remarks
 * A mapper that reads changing outside state gets stale results; give it an explicit
 * `mapperKey` that reflects that state. Objects containing cycles, class instances or accessors
 * are mapped without caching.
 *
 * @example
 * ```typescript
 * const cachedMap = MapObjectCached<User>();
 * const display = cachedMap(user, (key, value) => String(value));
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
		// An explicit mapperKey identifies the mapper; otherwise the function's identity does.
		const mapperDescription = mapperKey === undefined ? describeValue(mapper) : `key${describeValue(mapperKey)}`;
		const objectDescription = describeValue(cursor);

		// Cycles, class instances and accessors cannot be described: compute directly
		if (objectDescription === undefined) {
			return MapObject(cursor, mapper);
		}

		// Composite cache key: mapperKey:objectKey
		const compositeKey = `${mapperDescription}:${ObjectHash(objectDescription)}`;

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
