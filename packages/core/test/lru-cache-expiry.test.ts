import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

import { LRUCache, LRUCacheError } from '../src/index.js';

describe('LRUCache', () => {
	it('should create an empty cache', () => {
		const cache = new LRUCache<string, number>(10);
		expect(cache.size).toBe(0);
	});

	it('should store and retrieve values', () => {
		const cache = new LRUCache<string, number>(10);
		cache.set('a', 1);
		expect(cache.get('a')).toBe(1);
	});

	it('should return undefined for missing keys', () => {
		const cache = new LRUCache<string, number>(10);
		expect(cache.get('missing')).toBeUndefined();
	});

	it('should evict least recently used entry when at capacity', () => {
		const cache = new LRUCache<string, number>(2);
		cache.set('a', 1);
		cache.set('b', 2);
		cache.set('c', 3); // Should evict 'a'

		expect(cache.get('a')).toBeUndefined();
		expect(cache.get('b')).toBe(2);
		expect(cache.get('c')).toBe(3);
	});

	it('should mark recently accessed entries as active', () => {
		const cache = new LRUCache<string, number>(2);
		cache.set('a', 1);
		cache.set('b', 2);
		cache.get('a'); // Access 'a' to mark as recently used
		cache.set('c', 3); // Should evict 'b' (least recently used)

		expect(cache.get('a')).toBe(1);
		expect(cache.get('b')).toBeUndefined();
		expect(cache.get('c')).toBe(3);
	});

	it('should update value for existing key without changing size', () => {
		const cache = new LRUCache<string, number>(2);
		cache.set('a', 1);
		cache.set('b', 2);
		cache.set('a', 10); // Update existing key

		expect(cache.size).toBe(2);
		expect(cache.get('a')).toBe(10);
	});

	it('should mark updated entries as recently used', () => {
		const cache = new LRUCache<string, number>(2);
		cache.set('a', 1);
		cache.set('b', 2);
		cache.set('a', 10); // Update 'a' to mark it as recently used
		cache.set('c', 3); // Should evict 'b'

		expect(cache.get('a')).toBe(10);
		expect(cache.get('b')).toBeUndefined();
		expect(cache.get('c')).toBe(3);
	});

	it('should support clear operation', () => {
		const cache = new LRUCache<string, number>(10);
		cache.set('a', 1);
		cache.set('b', 2);
		cache.clear();

		expect(cache.size).toBe(0);
		expect(cache.get('a')).toBeUndefined();
		expect(cache.get('b')).toBeUndefined();
	});

	it('should work with different key and value types', () => {
		const cache = new LRUCache<number, string>(5);
		cache.set(1, 'one');
		cache.set(2, 'two');

		expect(cache.get(1)).toBe('one');
		expect(cache.get(2)).toBe('two');
	});

	it('should throw error for invalid maxSize', () => {
		expect(() => new LRUCache<string, number>(0)).toThrow('LRUCache maxSize must be at least 1');
		expect(() => new LRUCache<string, number>(-1)).toThrow('LRUCache maxSize must be at least 1');
	});

	it('should throw an LRUCacheError with INVALID_MAX_SIZE code for invalid maxSize', () => {
		let thrown: unknown;
		try {
			new LRUCache<string, number>(0);
		} catch (error) {
			thrown = error;
		}

		expect(thrown).toBeInstanceOf(LRUCacheError);
		expect((thrown as LRUCacheError).Code).toBe(LRUCacheError.Code.INVALID_MAX_SIZE);
	});

	it.each([0, -1, Number.NaN, -Infinity, 0.5])('should throw INVALID_MAX_SIZE for maxSize %s', (maxSize) => {
		let thrown: unknown;
		try {
			new LRUCache<string, number>(maxSize);
		} catch (error) {
			thrown = error;
		}

		expect(thrown).toBeInstanceOf(LRUCacheError);
		expect((thrown as LRUCacheError).Code).toBe(LRUCacheError.Code.INVALID_MAX_SIZE);
	});

	it('should accept Infinity as an unbounded cache', () => {
		const cache = new LRUCache<number, number>(Infinity);
		for (let i = 0; i < 1000; i++) {
			cache.set(i, i);
		}

		expect(cache.size).toBe(1000);
		expect(cache.get(0)).toBe(0);
	});

	it('rejects a fractional maxSize', () => {
		expect(() => new LRUCache<string, number>(1.5)).toThrow(LRUCacheError);
	});

	it('should handle single-entry cache', () => {
		const cache = new LRUCache<string, number>(1);
		cache.set('a', 1);
		expect(cache.get('a')).toBe(1);

		cache.set('b', 2); // Should evict 'a'
		expect(cache.get('a')).toBeUndefined();
		expect(cache.get('b')).toBe(2);
	});

	it('should maintain correct size after operations', () => {
		const cache = new LRUCache<string, number>(3);
		cache.set('a', 1);
		expect(cache.size).toBe(1);

		cache.set('b', 2);
		expect(cache.size).toBe(2);

		cache.set('c', 3);
		expect(cache.size).toBe(3);

		cache.set('d', 4); // Evict 'a'
		expect(cache.size).toBe(3);

		cache.clear();
		expect(cache.size).toBe(0);
	});

	it('delete() returns true when key exists', () => {
		const cache = new LRUCache<string, number>(3);
		cache.set('a', 1);
		expect(cache.delete('a')).toBe(true);
	});

	it('delete() returns false when key does not exist', () => {
		const cache = new LRUCache<string, number>(3);
		expect(cache.delete('missing')).toBe(false);
	});

	it('delete() removes the entry from cache', () => {
		const cache = new LRUCache<string, number>(3);
		cache.set('a', 1);
		cache.delete('a');
		expect(cache.get('a')).toBeUndefined();
		expect(cache.size).toBe(0);
	});

	it('evicts exactly one entry at capacity boundary', () => {
		const cache = new LRUCache<string, number>(2);
		// Fill cache to capacity
		cache.set('a', 1);
		expect(cache.size).toBe(1);
		cache.set('b', 2);
		expect(cache.size).toBe(2);

		// Add third entry to trigger eviction
		cache.set('c', 3);

		// Verify: cache still has capacity of 2, 'a' was evicted, 'b' and 'c' remain
		expect(cache.size).toBe(2);
		expect(cache.get('a')).toBeUndefined();
		expect(cache.get('b')).toBe(2);
		expect(cache.get('c')).toBe(3);
	});

	describe('onEvict', () => {
		it('is invoked with the key/value evicted on capacity overflow', () => {
			const evicted: Array<[string, number]> = [];
			const cache = new LRUCache<string, number>(2, { onEvict: (key, value) => evicted.push([key, value]) });
			cache.set('a', 1);
			cache.set('b', 2);
			cache.set('c', 3); // Evicts 'a'

			expect(evicted).toEqual([['a', 1]]);
		});

		it('is not invoked for explicit delete()', () => {
			const evicted: Array<[string, number]> = [];
			const cache = new LRUCache<string, number>(2, { onEvict: (key, value) => evicted.push([key, value]) });
			cache.set('a', 1);
			cache.delete('a');

			expect(evicted).toEqual([]);
		});

		it('is not invoked for clear()', () => {
			const evicted: Array<[string, number]> = [];
			const cache = new LRUCache<string, number>(2, { onEvict: (key, value) => evicted.push([key, value]) });
			cache.set('a', 1);
			cache.clear();

			expect(evicted).toEqual([]);
		});
	});

	describe('TTL', () => {
		beforeEach(() => {
			vi.useFakeTimers();
		});

		afterEach(() => {
			vi.useRealTimers();
		});

		it('treats an entry as a miss once its default TTL has elapsed', () => {
			const cache = new LRUCache<string, number>(10, { ttlMs: 1000 });
			cache.set('a', 1);

			vi.advanceTimersByTime(999);
			expect(cache.get('a')).toBe(1);

			vi.advanceTimersByTime(1);
			expect(cache.get('a')).toBeUndefined();
		});

		it('has() also reports false once TTL has elapsed', () => {
			const cache = new LRUCache<string, number>(10, { ttlMs: 1000 });
			cache.set('a', 1);

			vi.advanceTimersByTime(1000);
			expect(cache.has('a')).toBe(false);
		});

		it('supports a per-entry TTL override', () => {
			const cache = new LRUCache<string, number>(10, { ttlMs: 10_000 });
			cache.set('short', 1, 100);
			cache.set('long', 2);

			vi.advanceTimersByTime(100);
			expect(cache.get('short')).toBeUndefined();
			expect(cache.get('long')).toBe(2);
		});

		it('invokes onEvict when a TTL-expired entry is lazily removed', () => {
			const evicted: Array<[string, number]> = [];
			const cache = new LRUCache<string, number>(10, {
				ttlMs: 1000,
				onEvict: (key, value) => evicted.push([key, value]),
			});
			cache.set('a', 1);

			vi.advanceTimersByTime(1000);
			expect(cache.get('a')).toBeUndefined();
			expect(evicted).toEqual([['a', 1]]);
		});

		it('entries never expire when no ttlMs is configured', () => {
			const cache = new LRUCache<string, number>(10);
			cache.set('a', 1);

			vi.advanceTimersByTime(1_000_000);
			expect(cache.get('a')).toBe(1);
		});
	});

	describe('peekOldestKey', () => {
		it('returns undefined for an empty cache', () => {
			const cache = new LRUCache<string, number>(10);
			expect(cache.peekOldestKey()).toBeUndefined();
		});

		it('returns the oldest key without evicting it', () => {
			const cache = new LRUCache<string, number>(10);
			cache.set('a', 1);
			cache.set('b', 2);

			expect(cache.peekOldestKey()).toBe('a');
			expect(cache.size).toBe(2);
			expect(cache.get('a')).toBe(1);
		});
	});

	describe('entries', () => {
		it('yields all entries in recency order', () => {
			const cache = new LRUCache<string, number>(10);
			cache.set('a', 1);
			cache.set('b', 2);
			cache.set('c', 3);

			expect([...cache.entries()]).toEqual([
				['a', 1],
				['b', 2],
				['c', 3],
			]);
		});

		it('does not affect recency order or size', () => {
			const cache = new LRUCache<string, number>(2);
			cache.set('a', 1);
			cache.set('b', 2);

			void [...cache.entries()];
			cache.set('c', 3); // Should still evict 'a', unaffected by iteration

			expect(cache.get('a')).toBeUndefined();
			expect(cache.get('b')).toBe(2);
			expect(cache.get('c')).toBe(3);
		});

		it('excludes expired entries', () => {
			vi.useFakeTimers();
			const cache = new LRUCache<string, number>(10, { ttlMs: 1000 });
			cache.set('a', 1);
			cache.set('b', 2, undefined);

			vi.advanceTimersByTime(1000);
			expect([...cache.entries()]).toEqual([]);
			vi.useRealTimers();
		});
	});
});

describe('LRUCache TTL expiry of undefined values', () => {
	it('invokes onEvict for an explicitly stored undefined value expiring on get()', () => {
		vi.useFakeTimers();
		try {
			const evicted: Array<[string, number | undefined]> = [];
			const cache = new LRUCache<string, number | undefined>(10, {
				ttlMs: 1000,
				onEvict: (key, value) => evicted.push([key, value]),
			});
			cache.set('a', undefined);

			vi.advanceTimersByTime(1000);
			expect(cache.get('a')).toBeUndefined();
			expect(evicted).toEqual([['a', undefined]]);
			expect(cache.size).toBe(0);
		} finally {
			vi.useRealTimers();
		}
	});
});
