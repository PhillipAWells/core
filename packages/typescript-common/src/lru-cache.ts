import { assertCount } from './internal/assert-count.js';

/**
 * Generic Least Recently Used (LRU) Cache implementation.
 *
 * An `LRUCache` maintains a fixed-size cache of key-value pairs.
 * When capacity is reached, the least recently used (oldest) entry is evicted.
 * Both `get()` and `set()` operations update the recency order.
 *
 * @typeParam K - Key type
 * @typeParam V - Value type
 *
 * @warning Do not cache sensitive objects (API keys, tokens, passwords, PII).
 * Cache entries remain in memory until evicted or cleared. If cache is inspected
 * (via debugger, memory dump, or compromised process), sensitive values will be exposed.
 * For sensitive data, prefer ephemeral processing without caching, or implement
 * automatic expiration and secure clearing (e.g., overwrite before eviction).
 *
 * @example
 * ```typescript
 * const cache = new LRUCache<string, number>(2);
 * cache.set('a', 1);
 * cache.set('b', 2);
 * cache.set('c', 3); // Evicts 'a' since capacity is 2
 * console.log(cache.get('a')); // undefined
 * console.log(cache.get('b')); // 2
 * ```
 */
export class LRUCache<K, V> {
	private readonly _map = new Map<K, V>();
	private readonly _maxSize: number;
	/**
	 * Creates a new `LRUCache` instance.
	 *
	 * @param maxSize - Maximum number of entries to cache before evicting the least recently used
	 * @throws {Error} If maxSize is less than 1, fractional or `NaN`
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, string>(100);
	 * ```
	 */
	constructor(maxSize: number) {
		if (maxSize < 1) {
			throw new Error('LRUCache maxSize must be at least 1');
		}
		assertCount(maxSize, 'LRUCache maxSize');
		this._maxSize = maxSize;
	}
	/**
	 * The current number of cached entries.
	 */
	get size(): number {
		return this._map.size;
	}
	/**
	 * Retrieves a value from the cache by key.
	 *
	 * Accessing a value marks it as recently used, moving it to the end of the
	 * eviction order.
	 *
	 * @param key - The key to look up
	 * @returns The cached value, or `undefined` if not found
	 *
	 * @remarks
	 * Each cache hit triggers an internal Map delete and re-insert operation to maintain
	 * LRU order. This is O(1) amortized, but introduces per-access overhead.
	 * For read-heavy workloads, consider a timestamp-based LRU approach to reduce
	 * per-access cost, though it adds space overhead for timestamp storage.
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(2);
	 * cache.set('a', 1);
	 * console.log(cache.get('a')); // 1
	 * console.log(cache.get('b')); // undefined
	 * ```
	 */
	get(key: K): V | undefined {
		if (!this._map.has(key)) {
			return undefined;
		}
		const value = this._map.get(key) as V;
		// LRU maintenance: re-insert at map tail on every read hit.
		// This is O(1) but involves Map.delete + Map.set per call.
		// For read-heavy workloads, consider a timestamp-based LRU alternative.
		this._map.delete(key);
		this._map.set(key, value);
		return value;
	}
	/**
	 * Returns whether a key exists in the cache.
	 *
	 * @param key - The key to check
	 * @returns `true` if the key is present, `false` otherwise
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(2);
	 * cache.set('a', 1);
	 * console.log(cache.has('a')); // true
	 * console.log(cache.has('b')); // false
	 * ```
	 */
	has(key: K): boolean {
		return this._map.has(key);
	}
	/**
	 * Sets a value in the cache.
	 *
	 * If the key already exists, its value is updated and it is marked as
	 * recently used. If the cache is at capacity and a new key is added,
	 * the least recently used (first) entry is evicted.
	 *
	 * @param key - The key to cache
	 * @param value - The value to associate with the key
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(2);
	 * cache.set('a', 1);
	 * cache.set('b', 2);
	 * cache.set('c', 3); // Evicts 'a' since cache is full
	 * ```
	 */
	set(key: K, value: V): void {
		// If key already exists, delete it (will re-add at end)
		if (this._map.has(key)) {
			this._map.delete(key);
		} else if (this._map.size >= this._maxSize) {
			// If at capacity and adding a new key, evict the oldest (first) entry
			const oldest = this._map.keys().next();
			if (!oldest.done) {
				this._map.delete(oldest.value);
			}
		}
		// Add at the end (mark as recently used)
		this._map.set(key, value);
	}
	/**
	 * Clears all entries from the cache.
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(10);
	 * cache.set('a', 1);
	 * cache.clear();
	 * console.log(cache.size); // 0
	 * ```
	 */
	clear(): void {
		this._map.clear();
	}
	/**
	 * Removes a specific key from the cache.
	 *
	 * @param key - The key to delete
	 * @returns `true` if the key existed and was removed, `false` if the key was not found
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(10);
	 * cache.set('a', 1);
	 * console.log(cache.delete('a')); // true
	 * console.log(cache.delete('a')); // false — already removed
	 * ```
	 */
	delete(key: K): boolean {
		return this._map.delete(key);
	}
}
