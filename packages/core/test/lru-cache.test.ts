import { describe, expect, it } from 'vitest';
import { LRUCache } from '../src/index.js';

describe('LRUCache', () => {
	it.each([0, -1])('rejects size %s', (size) => expect(() => new LRUCache(size)).toThrow(/at least 1/));
	it('evicts the least recently used entry', () => {
		const cache = new LRUCache<string, number>(2);
		cache.set('a', 1);
		cache.set('b', 2);
		expect(cache.get('a')).toBe(1);
		cache.set('c', 3);
		expect([cache.has('a'), cache.has('b'), cache.has('c'), cache.size]).toEqual([true, false, true, 2]);
	});
	it('refreshes on overwrite, deletes and clears', () => {
		const cache = new LRUCache<string, number>(2);
		cache.set('a', 1);
		cache.set('b', 2);
		cache.set('a', 3);
		cache.set('c', 4);
		expect(cache.get('a')).toBe(3);
		expect(cache.get('b')).toBeUndefined();
		expect(cache.delete('a')).toBe(true);
		expect(cache.delete('a')).toBe(false);
		cache.clear();
		expect(cache.size).toBe(0);
	});
});
