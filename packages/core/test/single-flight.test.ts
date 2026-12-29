import { describe, it, expect, vi } from 'vitest';

import { KeyedInFlightCache } from '../src/index.js';

describe('KeyedInFlightCache', () => {
	it('returns the same promise for concurrent calls with the same key', () => {
		const cache = new KeyedInFlightCache<string, number>();
		const factory = vi.fn(() => new Promise<number>((resolve) => setTimeout(() => resolve(1), 10)));

		const first = cache.Run('a', factory);
		const second = cache.Run('a', factory);

		expect(first).toBe(second);
		expect(factory).toHaveBeenCalledTimes(1);
	});

	it('resolves both callers to the same value', async () => {
		const cache = new KeyedInFlightCache<string, number>();
		const factory = () => Promise.resolve(42);

		const [a, b] = await Promise.all([cache.Run('a', factory), cache.Run('a', factory)]);

		expect(a).toBe(42);
		expect(b).toBe(42);
	});

	it('starts a new call once the previous one has settled', async () => {
		const cache = new KeyedInFlightCache<string, number>();
		const factory = vi.fn(async () => 1);

		await cache.Run('a', factory);
		await cache.Run('a', factory);

		expect(factory).toHaveBeenCalledTimes(2);
	});

	it('starts a new call after a rejected call has settled', async () => {
		const cache = new KeyedInFlightCache<string, number>();
		const factory = vi.fn(async () => {
			throw new Error('fail');
		});

		await expect(cache.Run('a', factory)).rejects.toThrow('fail');
		await expect(cache.Run('a', factory)).rejects.toThrow('fail');

		expect(factory).toHaveBeenCalledTimes(2);
	});

	it('returns a rejected promise rather than throwing synchronously when factory throws synchronously', () => {
		const cache = new KeyedInFlightCache<string, number>();
		const factory = (): Promise<number> => {
			throw new Error('sync fail');
		};

		let result: Promise<number> | undefined;
		expect(() => {
			result = cache.Run('a', factory);
		}).not.toThrow();

		return expect(result).rejects.toThrow('sync fail');
	});

	it('clears the in-flight entry after a synchronous throw settles the returned promise', async () => {
		const cache = new KeyedInFlightCache<string, number>();
		const factory = vi.fn((): Promise<number> => {
			throw new Error('sync fail');
		});

		await expect(cache.Run('a', factory)).rejects.toThrow('sync fail');
		expect(cache.IsInFlight('a')).toBe(false);

		await expect(cache.Run('a', factory)).rejects.toThrow('sync fail');
		expect(factory).toHaveBeenCalledTimes(2);
	});

	it('does not deduplicate calls for different keys', () => {
		const cache = new KeyedInFlightCache<string, number>();
		const factoryA = vi.fn(
			() =>
				new Promise<number>(() => {
					/* never settles */
				}),
		);
		const factoryB = vi.fn(
			() =>
				new Promise<number>(() => {
					/* never settles */
				}),
		);

		void cache.Run('a', factoryA);
		void cache.Run('b', factoryB);

		expect(factoryA).toHaveBeenCalledTimes(1);
		expect(factoryB).toHaveBeenCalledTimes(1);
	});

	it('propagates rejection to every concurrent caller', async () => {
		const cache = new KeyedInFlightCache<string, number>();
		const factory = () => Promise.reject(new Error('boom'));

		const first = cache.Run('a', factory);
		const second = cache.Run('a', factory);

		await expect(first).rejects.toThrow('boom');
		await expect(second).rejects.toThrow('boom');
	});

	describe('persistSuccess option', () => {
		it('defaults to false, preserving the original clear-on-every-settlement behavior', async () => {
			const cache = new KeyedInFlightCache<string, number>();
			const factory = vi.fn(async () => 1);

			await cache.Run('a', factory);
			await cache.Run('a', factory);

			expect(factory).toHaveBeenCalledTimes(2);
		});

		it('caches a successful result forever, never calling factory again for the same key', async () => {
			const cache = new KeyedInFlightCache<string, number>({ persistSuccess: true });
			const factory = vi.fn(async () => 1);

			const first = await cache.Run('a', factory);
			const second = await cache.Run('a', factory);
			const third = await cache.Run('a', factory);

			expect(first).toBe(1);
			expect(second).toBe(1);
			expect(third).toBe(1);
			expect(factory).toHaveBeenCalledTimes(1);
		});

		it('still deduplicates concurrent in-flight calls before the first settles', async () => {
			const cache = new KeyedInFlightCache<string, number>({ persistSuccess: true });
			const factory = vi.fn(() => new Promise<number>((resolve) => setTimeout(() => resolve(1), 10)));

			const [a, b] = await Promise.all([cache.Run('a', factory), cache.Run('a', factory)]);

			expect(a).toBe(1);
			expect(b).toBe(1);
			expect(factory).toHaveBeenCalledTimes(1);
		});

		it('still clears the cache after a rejection, allowing a fresh retry', async () => {
			const cache = new KeyedInFlightCache<string, number>({ persistSuccess: true });
			const factory = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce(42);

			await expect(cache.Run('a', factory)).rejects.toThrow('fail');
			expect(cache.IsInFlight('a')).toBe(false);

			const result = await cache.Run('a', factory);
			expect(result).toBe(42);
			expect(factory).toHaveBeenCalledTimes(2);

			// The now-successful result is itself persisted going forward.
			const cached = await cache.Run('a', factory);
			expect(cached).toBe(42);
			expect(factory).toHaveBeenCalledTimes(2);
		});

		it('IsInFlight remains true for a key whose successful result is permanently cached', async () => {
			const cache = new KeyedInFlightCache<string, number>({ persistSuccess: true });
			await cache.Run('a', async () => 1);

			expect(cache.IsInFlight('a')).toBe(true);
		});

		it('does not affect deduplication/independence across different keys', async () => {
			const cache = new KeyedInFlightCache<string, number>({ persistSuccess: true });
			const factoryA = vi.fn(async () => 1);
			const factoryB = vi.fn(async () => 2);

			await cache.Run('a', factoryA);
			await cache.Run('b', factoryB);
			await cache.Run('a', factoryA);
			await cache.Run('b', factoryB);

			expect(factoryA).toHaveBeenCalledTimes(1);
			expect(factoryB).toHaveBeenCalledTimes(1);
		});
	});

	describe('Delete', () => {
		it('evicts a persisted successful result, forcing the next Run() to call factory again', async () => {
			const cache = new KeyedInFlightCache<string, number>({ persistSuccess: true });
			const factory = vi.fn(async () => 1);

			await cache.Run('a', factory);
			cache.Delete('a');
			await cache.Run('a', factory);

			expect(factory).toHaveBeenCalledTimes(2);
		});

		it('is a safe no-op for a key with no cached entry', () => {
			const cache = new KeyedInFlightCache<string, number>();
			expect(() => cache.Delete('never-called')).not.toThrow();
		});

		it('works on a default (non-persistSuccess) cache too', async () => {
			const cache = new KeyedInFlightCache<string, number>();
			let resolvePromise: (value: number) => void = () => {
				/* assigned below */
			};
			const promise = cache.Run(
				'a',
				() =>
					new Promise<number>((resolve) => {
						resolvePromise = resolve;
					}),
			);

			expect(cache.IsInFlight('a')).toBe(true);
			cache.Delete('a');
			expect(cache.IsInFlight('a')).toBe(false);

			resolvePromise(1);
			await promise;
		});
	});

	describe('IsInFlight', () => {
		it('returns false when no call is in flight for the key', () => {
			const cache = new KeyedInFlightCache<string, number>();
			expect(cache.IsInFlight('a')).toBe(false);
		});

		it('returns true while a call is in flight, false after it settles', async () => {
			const cache = new KeyedInFlightCache<string, number>();
			let resolvePromise: (value: number) => void = () => {
				/* assigned below */
			};
			const promise = cache.Run(
				'a',
				() =>
					new Promise<number>((resolve) => {
						resolvePromise = resolve;
					}),
			);

			expect(cache.IsInFlight('a')).toBe(true);

			resolvePromise(1);
			await promise;

			expect(cache.IsInFlight('a')).toBe(false);
		});
	});
});

describe('KeyedInFlightCache stale settlement', () => {
	function deferred(): { promise: Promise<number>; resolve: (value: number) => void; reject: (error: Error) => void } {
		let resolve!: (value: number) => void;
		let reject!: (error: Error) => void;
		const promise = new Promise<number>((res, rej) => {
			resolve = res;
			reject = rej;
		});
		return { promise, resolve, reject };
	}

	it('an older call settling after Delete() does not drop the newer entry', async () => {
		const cache = new KeyedInFlightCache<string, number>();
		const slowA = deferred();
		const slowB = deferred();

		const runA = cache.Run('k', () => slowA.promise);
		cache.Delete('k');
		const runB = cache.Run('k', () => slowB.promise);

		slowA.resolve(1);
		await runA;

		expect(cache.IsInFlight('k')).toBe(true);
		const factory = vi.fn(async () => 3);
		expect(cache.Run('k', factory)).toBe(runB);
		expect(factory).not.toHaveBeenCalled();

		slowB.resolve(2);
		await expect(runB).resolves.toBe(2);
		expect(cache.IsInFlight('k')).toBe(false);
	});

	it('with persistSuccess an older failure after Delete() does not drop the newer entry', async () => {
		const cache = new KeyedInFlightCache<string, number>({ persistSuccess: true });
		const slowA = deferred();

		const runA = cache.Run('k', () => slowA.promise);
		cache.Delete('k');
		const runB = cache.Run('k', async () => 2);
		await runB;

		slowA.reject(new Error('old failure'));
		await expect(runA).rejects.toThrow('old failure');

		expect(cache.IsInFlight('k')).toBe(true);
		expect(cache.Run('k', async () => 9)).toBe(runB);
	});
});
