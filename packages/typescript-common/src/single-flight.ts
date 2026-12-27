/**
 * Configuration options for {@link KeyedInFlightCache}.
 */
export interface IKeyedInFlightCacheOptions {
	/**
	 * When `true`, a successfully-settled promise for a key remains cached indefinitely — a later
	 * `Run()` call for that key returns the same resolved promise without invoking `factory` again,
	 * like a permanent memoization keyed by `key`. A rejected attempt still clears immediately
	 * regardless of this option, so the next call for that key retries fresh.
	 *
	 * When `false` (the default), every settlement — success or failure — clears the entry, so the
	 * cache only deduplicates concurrent calls.
	 * @default false
	 */
	persistSuccess?: boolean;
}

/**
 * Deduplicates concurrent async calls that share the same key.
 *
 * A `KeyedInFlightCache` is a minimal "single-flight" primitive: given a key, if a call for that key is already in flight, a
 * second caller for the same key is handed the same in-progress `Promise` instead of starting a
 * duplicate call. By default, the in-flight entry is cleared as soon as the promise settles
 * (fulfilled or rejected), so the next call for that key always starts fresh — pass
 * `{ persistSuccess: true }` to instead keep a **successful** result cached indefinitely (like a
 * permanent memoization keyed by `key`), while a failed attempt still clears immediately for retry.
 *
 * Beyond `persistSuccess`, this is deliberately minimal — no TTL, no per-key cancellation. Packages
 * needing those extra semantics (e.g. consumers that need TTLs or per-key cancellation) build them on
 * top of this primitive rather than this class growing to cover every variant.
 *
 * @typeParam K - Key type
 * @typeParam V - Resolved value type
 *
 * @example
 * ```typescript
 * const inFlight = new KeyedInFlightCache<string, IUser>();
 *
 * // Two concurrent calls for the same key share one underlying fetch:
 * const [a, b] = await Promise.all([
 *   inFlight.Run('user-1', () => fetchUser('user-1')),
 *   inFlight.Run('user-1', () => fetchUser('user-1')),
 * ]);
 * console.log(a === b); // true — same resolved value, fetchUser called once
 * ```
 */
export class KeyedInFlightCache<K, V> {
	private readonly inFlight = new Map<K, Promise<V>>();
	private readonly persistSuccess: boolean;

	/**
	 * @param options - Optional configuration. `persistSuccess` opts into permanently caching a
	 *   successful result per key; omitting it clears the entry on every settlement.
	 */
	constructor(options: IKeyedInFlightCacheOptions = {}) {
		this.persistSuccess = options.persistSuccess ?? false;
	}

	/**
	 * Runs `factory` for `key`, or returns the already-in-flight (or, with `persistSuccess: true`,
	 * already-succeeded) promise for that key if one exists.
	 *
	 * @param key - The key identifying this logical call
	 * @param factory - Produces the promise to run when no call for `key` is already in flight
	 *   (or cached, under `persistSuccess`)
	 * @returns The (possibly shared) promise for `key`; resolves/rejects with whatever `factory`
	 *   produces. A synchronous throw from `factory` is converted into a rejected promise (never
	 *   thrown synchronously) and clears the entry like any other rejection. Callers that join an
	 *   existing entry never invoke their own `factory`.
	 *
	 * @example
	 * ```typescript
	 * const inFlight = new KeyedInFlightCache<string, number>();
	 * const value = await inFlight.Run('a', async () => 1);
	 * ```
	 *
	 * @example
	 * ```typescript
	 * // Success persists forever; only a failure clears the cache for a retry.
	 * const inFlight = new KeyedInFlightCache<string, IConnection>({ persistSuccess: true });
	 * const conn = await inFlight.Run('primary', () => connect());
	 * const same = await inFlight.Run('primary', () => connect()); // connect() not called again
	 * console.log(conn === same); // true
	 * ```
	 */
	public Run(key: K, factory: () => Promise<V>): Promise<V> {
		const existing = this.inFlight.get(key);
		if (existing !== undefined) {
			return existing;
		}

		let started: Promise<V>;
		try {
			started = factory();
		} catch (error: unknown) {
			started = Promise.reject(error);
		}

		// An older call's settlement must not drop a newer entry for the same key (after `Delete()`).
		const clear = (): void => {
			if (this.inFlight.get(key) === promise) {
				this.inFlight.delete(key);
			}
		};
		const promise: Promise<V> = this.persistSuccess
			? started.catch((error: unknown) => {
					// Only a failure clears the cache; a success is left in `inFlight` permanently.
					clear();
					throw error;
				})
			: started.finally(clear);

		this.inFlight.set(key, promise);
		return promise;
	}

	/**
	 * Returns whether a call for `key` is currently in flight, or — with `persistSuccess: true` —
	 * whether a successful result for `key` remains permanently cached.
	 *
	 * @param key - The key to check
	 * @returns `true` if a call for `key` is in flight (or, under `persistSuccess`, cached), `false` otherwise
	 *
	 * @example
	 * ```typescript
	 * const inFlight = new KeyedInFlightCache<string, number>();
	 * const promise = inFlight.Run('a', () => new Promise(resolve => setTimeout(() => resolve(1), 10)));
	 * console.log(inFlight.IsInFlight('a')); // true
	 * await promise;
	 * console.log(inFlight.IsInFlight('a')); // false
	 * ```
	 */
	public IsInFlight(key: K): boolean {
		return this.inFlight.has(key);
	}

	/**
	 * Manually evicts the entry for `key`, if any — whether it is still in flight or, under
	 * `persistSuccess: true`, a permanently-cached successful result. Useful for explicit
	 * invalidation (e.g. tearing down a cached connection) so the next `Run()` call for `key`
	 * starts fresh.
	 *
	 * @param key - The key to evict
	 *
	 * @example
	 * ```typescript
	 * const inFlight = new KeyedInFlightCache<string, IConnection>({ persistSuccess: true });
	 * await inFlight.Run('primary', () => connect());
	 * inFlight.Delete('primary'); // force the next Run('primary', ...) to reconnect
	 * ```
	 */
	public Delete(key: K): void {
		this.inFlight.delete(key);
	}
}
