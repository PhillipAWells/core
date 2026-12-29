import { describe, it, expect } from 'vitest';

import { ObjectMerge } from '../src/index.js';

// General ObjectMerge behaviour (top-level merge, array concatenation, prototype-pollution
// filtering, Date/RegExp replacement, etc.) is covered in `object.spec.ts`. This file covers
// only the target-only nested-value independence fix.

describe('ObjectMerge - target-only nested value independence', () => {
	it('does not alias a target-only nested object onto the merged result', () => {
		const target = { a: 1, b: { x: 1 } };
		const source = { c: 2 } as Partial<typeof target>;

		const merged = ObjectMerge(target, source);

		expect(merged.b).not.toBe(target.b);
		expect(merged.b).toEqual({ x: 1 });
	});

	it('does not mutate the original target when mutating a nested object on the merged result', () => {
		const target = { a: 1, b: { x: 1 } };
		const source = { c: 2 } as Partial<typeof target>;

		const merged = ObjectMerge(target, source);
		merged.b.x = 999;

		expect(target.b.x).toBe(1);
	});

	it('does not alias a target-only nested array onto the merged result', () => {
		const target = { a: 1, list: [{ x: 1 }] };
		const source = { c: 2 } as Partial<typeof target>;

		const merged = ObjectMerge(target, source);
		merged.list.push({ x: 2 });
		const [mergedFirst] = merged.list;
		if (mergedFirst) mergedFirst.x = 999;

		expect(target.list).toHaveLength(1);
		const [targetFirst] = target.list;
		expect(targetFirst?.x).toBe(1);
	});

	it('does not alias a target-only nested value at any recursion depth', () => {
		const target = { user: { name: 'Alice', address: { city: 'X' } } };
		const source = { user: { name: 'Bob' } } as Partial<typeof target>;

		const merged = ObjectMerge(target, source);
		merged.user.address.city = 'Y';

		expect(target.user.address.city).toBe('X');
	});

	it('still produces independent results for keys merged from both target and source', () => {
		const target = { user: { name: 'Alice', age: 30 } };
		const source = { user: { age: 31 } } as Partial<typeof target>;

		const merged = ObjectMerge(target, source);

		expect(merged.user).not.toBe(target.user);
		expect(merged.user).not.toBe(source.user);
		expect(merged.user).toEqual({ name: 'Alice', age: 31 });
	});

	it('filters dangerous keys from nested source-only values cloned via cloneMergeTargetValue', () => {
		const target = {};
		const source = JSON.parse('{"a":{"__proto__":{"polluted":true}}}') as Partial<typeof target>;

		ObjectMerge(target, source);

		expect(({} as Record<string, unknown>).polluted).toBeUndefined();
		expect((Object.prototype as Record<string, unknown>).polluted).toBeUndefined();
	});
});
