import { CreateCodedErrorClass } from './error/base-error.js';

/**
 * Enumeration of `LRUCache` construction error codes.
 *
 * - `INVALID_MAX_SIZE` — The `maxSize` constructor argument was less than 1 or `NaN`.
 */
export const LRU_CACHE_ERROR_CODES = {
	INVALID_MAX_SIZE: 'INVALID_MAX_SIZE',
	INVALID_TTL: 'INVALID_TTL',
} as const;

/**
 * Concrete `BaseError` subclass for failures raised by the {@link LRUCache} constructor.
 *
 * @example
 * ```typescript
 * throw new LRUCacheError('LRUCache maxSize must be at least 1', {
 *   code: LRUCacheError.Code.INVALID_MAX_SIZE
 * });
 * ```
 */
export class LRUCacheError extends CreateCodedErrorClass(LRU_CACHE_ERROR_CODES, LRU_CACHE_ERROR_CODES.INVALID_MAX_SIZE) {}

/**
 * Options accepted by the {@link LRUCache} constructor.
 *
 * @typeParam K - Key type
 * @typeParam V - Value type
 */
export interface ILRUCacheOptions<K, V> {
	/**
	 * Default time-to-live in milliseconds applied to every entry that doesn't specify its own via
	 * `set(key, value, ttlMs)`. Omit (or pass `undefined` to `set`) for entries that never expire.
	 */
	ttlMs?: number;
	/**
	 * Invoked whenever the cache itself removes an entry — via LRU capacity eviction or TTL
	 * expiry — but never for an explicit caller-initiated `delete()`/`clear()`, since the caller
	 * already knows about those. Useful for teardown hooks (e.g. closing a
	 * connection tied to the evicted value); the callback itself is synchronous — kick off any
	 * async work and let it run independently, rather than blocking the eviction on it.
	 */
	onEvict?: (key: K, value: V) => void;
}

function assertTtl(ttlMs: number | undefined): void {
	if (ttlMs === undefined || (typeof ttlMs === 'number' && ttlMs >= 0)) return;
	throw new LRUCacheError(`LRUCache ttlMs must be a non-negative number, received ${String(ttlMs)}`, {
		code: LRUCacheError.Code.INVALID_TTL,
	});
}

/**
 * Generic Least Recently Used (LRU) Cache implementation.
 *
 * An `LRUCache` maintains a fixed-size cache of key-value pairs.
 * When capacity is reached, the least recently used (oldest) entry is evicted.
 * Both `get()` and `set()` operations update the recency order.
 *
 * Entries may optionally carry a TTL (set per-entry via `set(key, value, ttlMs)`, or a default for
 * the whole cache via the constructor's `ttlMs` option); an expired entry is treated as a miss and
 * lazily removed on the next `get()`/`has()` that touches it. No background timer runs, so until
 * touched an expired entry still counts toward `size`, can be the key returned by
 * `peekOldestKey()`, and can be chosen for capacity eviction; `entries()` skips expired entries
 * without removing them. An optional `onEvict` callback is invoked whenever the cache itself
 * removes an entry (LRU capacity eviction, TTL expiry, or `set()` over an expired entry), after the
 * cache has been updated. Members are lowercase to mirror `Map`.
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
 *
 * @example
 * ```typescript
 * // TTL + eviction hook
 * const cache = new LRUCache<string, Connection>(100, {
 *   ttlMs: 60_000,
 *   onEvict: (key, connection) => { void connection.close(); }
 * });
 * cache.set('conn-1', connection); // expires after 60s, or sooner on capacity eviction
 * ```
 */
export class LRUCache<K, V> {
	private readonly _map = new Map<K, V>();

	private readonly _expiresAt = new Map<K, number>();

	private readonly _maxSize: number;

	private readonly _defaultTtlMs: number | undefined;

	private readonly _onEvict: ((key: K, value: V) => void) | undefined;

	/**
	 * Creates a new `LRUCache` instance.
	 *
	 * @param maxSize - Maximum number of entries to cache before evicting the least recently used; `Infinity` means unbounded
	 * @param options - Optional default TTL and eviction callback
	 * @throws {LRUCacheError} `INVALID_MAX_SIZE` if maxSize is less than 1, `NaN` or not a whole number
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, string>(100);
	 * ```
	 */
	constructor(maxSize: number, options: ILRUCacheOptions<K, V> = {}) {
		// `!(maxSize >= 1)` rather than `maxSize < 1` so NaN is rejected (every comparison with NaN is false).
		if (!(maxSize >= 1)) {
			throw new LRUCacheError('LRUCache maxSize must be at least 1');
		}
		if (maxSize !== Infinity && !Number.isInteger(maxSize)) {
			throw new LRUCacheError(`LRUCache maxSize must be a non-negative integer, received ${String(maxSize)}`);
		}
		assertTtl(options.ttlMs);
		this._maxSize = maxSize;
		this._defaultTtlMs = options.ttlMs;
		this._onEvict = options.onEvict;
	}

	/**
	 * Removes `key` if its TTL has elapsed, notifying {@link ILRUCacheOptions.onEvict} if configured.
	 *
	 * @param key - The key to check for TTL expiry
	 * @returns `true` if `key` was expired and removed, `false` if it is absent or not yet expired
	 */
	private expireIfNeeded(key: K): boolean {
		const expiresAt = this._expiresAt.get(key);
		if (expiresAt === undefined || Date.now() < expiresAt) {
			return false;
		}

		const hasEntry = this._map.has(key);
		const value = this._map.get(key);
		this._map.delete(key);
		this._expiresAt.delete(key);
		if (hasEntry) {
			this._onEvict?.(key, value as V);
		}
		return true;
	}

	/**
	 * Removes the least recently used (oldest) entry, without notifying.
	 *
	 * @returns The removed entry, or `undefined` if the cache is empty
	 */
	private removeOldest(): [K, V] | undefined {
		const iterResult = this._map.entries().next();
		if (iterResult.done) {
			return undefined;
		}

		const [oldestKey] = iterResult.value;
		this._map.delete(oldestKey);
		this._expiresAt.delete(oldestKey);
		return iterResult.value;
	}

	/**
	 * The current number of stored entries, including expired entries that have not yet been
	 * removed by a `get()`/`has()` or by capacity eviction.
	 */
	public get size(): number {
		return this._map.size;
	}

	/**
	 * Retrieves a value from the cache by key.
	 *
	 * Accessing a value marks it as recently used, moving it to the end of the
	 * eviction order.
	 *
	 * @param key - The key to look up
	 * @returns The cached value, or `undefined` if not found or expired (an expired entry is removed
	 * and reported to `onEvict`)
	 *
	 * @remarks
	 * Each cache hit triggers an internal Map delete and re-insert operation to maintain
	 * LRU order. This is O(1) amortized, but introduces per-access overhead.
	 * For read-heavy workloads, consider a timestamp-based LRU approach to reduce
	 * per-access cost, though it adds space overhead for timestamp storage.
	 *
	 * A cached value of `undefined` is indistinguishable from a cache miss: if `V` includes
	 * `undefined` and a caller stores it explicitly via {@link set}, `get()` returns `undefined`
	 * for that key and refreshes its recency as for any other hit; use {@link has} to tell them apart.
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(2);
	 * cache.set('a', 1);
	 * console.log(cache.get('a')); // 1
	 * console.log(cache.get('b')); // undefined
	 * ```
	 */
	public get(key: K): V | undefined {
		if (this.expireIfNeeded(key)) {
			return undefined;
		}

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
	 * Returns whether a non-expired key exists in the cache. Does not change recency order; an
	 * expired entry is removed (and reported to `onEvict`) and yields `false`.
	 *
	 * @param key - The key to check
	 * @returns `true` if the key is present and not expired (including when its stored value is
	 * `undefined`), `false` otherwise
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(2);
	 * cache.set('a', 1);
	 * console.log(cache.has('a')); // true
	 * console.log(cache.has('b')); // false
	 * ```
	 */
	public has(key: K): boolean {
		if (this.expireIfNeeded(key)) {
			return false;
		}
		return this._map.has(key);
	}

	/**
	 * Sets a value in the cache.
	 *
	 * If the key already exists, its value is updated and it is marked as
	 * recently used. If the cache is at capacity and a new key is added,
	 * the least recently used (first) entry is evicted (invoking
	 * {@link ILRUCacheOptions.onEvict} if configured).
	 *
	 * @param key - The key to cache
	 * @param value - The value to associate with the key
	 * @param ttlMs - Per-entry TTL in milliseconds, overriding the cache's default `ttlMs` option
	 *   for this entry only. Pass `undefined` (or omit) to fall back to the cache's default; there
	 *   is no way to force a single entry to never expire when a cache-level default TTL is set. A
	 *   TTL of `0` or less makes the entry expire on its next access. Overwriting an existing key
	 *   resets its expiry to the new TTL (or clears it when none applies).
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(2);
	 * cache.set('a', 1);
	 * cache.set('b', 2);
	 * cache.set('c', 3); // Evicts 'a' since cache is full
	 * ```
	 *
	 * @example
	 * ```typescript
	 * // Per-entry TTL override
	 * const cache = new LRUCache<string, number>(10, { ttlMs: 60_000 });
	 * cache.set('short-lived', 1, 1_000); // expires after 1s instead of the 60s default
	 * ```
	 */
	public set(key: K, value: V, ttlMs?: number): void {
		assertTtl(ttlMs);
		// The cache is brought up to date before `onEvict` runs, so that the callback may use it or throw
		let removed: [K, V] | undefined;
		// If key already exists, delete it (will re-add at end)
		if (this._map.has(key)) {
			const expiresAt = this._expiresAt.get(key);
			if (expiresAt !== undefined && Date.now() >= expiresAt) removed = [key, this._map.get(key) as V];
			this._map.delete(key);
		} else if (this._map.size >= this._maxSize) {
			// If at capacity and adding a new key, evict the oldest (first) entry
			removed = this.removeOldest();
		}

		// Add at the end (mark as recently used)
		this._map.set(key, value);

		const effectiveTtlMs = ttlMs ?? this._defaultTtlMs;
		if (effectiveTtlMs === undefined) {
			this._expiresAt.delete(key);
		} else {
			this._expiresAt.set(key, Date.now() + effectiveTtlMs);
		}

		if (removed) this._onEvict?.(...removed);
	}

	/**
	 * Clears all entries from the cache. Does not invoke {@link ILRUCacheOptions.onEvict} — this is
	 * an explicit caller-initiated action, not the cache deciding to remove something on its own.
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(10);
	 * cache.set('a', 1);
	 * cache.clear();
	 * console.log(cache.size); // 0
	 * ```
	 */
	public clear(): void {
		this._map.clear();
		this._expiresAt.clear();
	}

	/**
	 * Removes a specific key from the cache. Does not invoke {@link ILRUCacheOptions.onEvict} —
	 * this is an explicit caller-initiated action, not the cache deciding to remove something on
	 * its own.
	 *
	 * @param key - The key to delete
	 * @returns `true` if the key was stored and removed, `false` if the key was not found (an
	 * expired entry that has not yet been purged still counts as stored)
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(10);
	 * cache.set('a', 1);
	 * console.log(cache.delete('a')); // true
	 * console.log(cache.delete('a')); // false — already removed
	 * ```
	 */
	public delete(key: K): boolean {
		this._expiresAt.delete(key);
		return this._map.delete(key);
	}

	/**
	 * Returns the key of the least recently used (oldest) entry without evicting it or affecting
	 * recency order. Expiry is not checked, so the key may belong to an expired entry.
	 *
	 * @returns The oldest entry's key, or `undefined` if the cache is empty
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(2);
	 * cache.set('a', 1);
	 * cache.set('b', 2);
	 * console.log(cache.peekOldestKey()); // 'a'
	 * console.log(cache.size); // 2 — nothing was evicted
	 * ```
	 */
	public peekOldestKey(): K | undefined {
		const iterResult = this._map.keys().next();
		return iterResult.done ? undefined : iterResult.value;
	}

	/**
	 * Iterates all non-expired entries in recency order (oldest first), without evicting anything
	 * or affecting recency order.
	 *
	 * @returns A lazy generator of `[key, value]` pairs; expiry is evaluated against the time of the
	 * first `next()` call, and expired entries are skipped but not removed
	 *
	 * @example
	 * ```typescript
	 * const cache = new LRUCache<string, number>(10);
	 * cache.set('a', 1);
	 * cache.set('b', 2);
	 * console.log([...cache.entries()]); // [['a', 1], ['b', 2]]
	 * ```
	 */
	public *entries(): IterableIterator<[K, V]> {
		const now = Date.now();
		for (const [key, value] of this._map.entries()) {
			const expiresAt = this._expiresAt.get(key);
			if (expiresAt !== undefined && now >= expiresAt) {
				continue;
			}
			yield [key, value];
		}
	}
}
