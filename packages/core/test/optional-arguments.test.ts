import { describe, expect, it, vi } from 'vitest';
import { ArrayShuffle, ArraySortBy, GetErrorMessage, ObjectFlatten, ObjectSortKeys, Once } from '../src/index.js';

const none = null as unknown as undefined;

describe('arguments that 3.x ignored', () => {
	it('accepts null in place of an options object', () => {
		expect(GetErrorMessage(new Error('a', { cause: 'b' }), none)).toBe('a (caused by: b)');
		expect(ObjectFlatten({ a: { b: 1 } }, '.', none)).toEqual({ 'a.b': 1 });
		expect(Object.keys(ObjectSortKeys({ b: 1, a: 2 }, none))).toEqual(['a', 'b']);
		expect(Once(() => 1, none)()).toBe(1);
	});

	it('shuffles in place only for true', () => {
		const items = [1, 2, 3];
		expect(ArrayShuffle(items, Math.random, 'yes' as unknown as boolean)).not.toBe(items);
		expect(ArrayShuffle(items, Math.random, true)).toBe(items);
	});
});

describe('ArraySortBy', () => {
	it('puts undefined items last without asking for their key', () => {
		const key = vi.fn((item: number) => -item);
		expect(ArraySortBy([undefined as unknown as number, 1, 2], key)).toEqual([2, 1, undefined]);
		expect(key).toHaveBeenCalledTimes(2);
		expect(ArraySortBy([1], none as never)).toEqual([1]);
	});
});
