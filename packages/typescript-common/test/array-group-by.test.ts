import { describe, it, expect } from 'vitest';

import { ArrayGroupBy } from '../src/index.js';

describe('ArrayGroupBy prototype-key safety', () => {
	it.each(['__proto__', 'constructor', 'toString', 'hasOwnProperty'])('groups by %s as an own property', (key) => {
		const before = Object.keys(Object.prototype);
		const result = ArrayGroupBy([1, 2, 3], (n) => (n === 2 ? 'other' : key));

		expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
		expect(Object.prototype.hasOwnProperty.call(result, key)).toBe(true);
		expect(Object.getOwnPropertyDescriptor(result, key)?.value as number[]).toEqual([1, 3]);
		expect(Object.getOwnPropertyDescriptor(result, 'other')?.value).toEqual([2]);
		expect(Object.keys(Object.prototype)).toEqual(before);
		expect(({} as Record<string, unknown>).polluted).toBeUndefined();
	});

	it('still groups numeric and symbol keys', () => {
		const sym = Symbol('s');
		const result = ArrayGroupBy(['a', 'bb', 'cc'], (s) => (s === 'a' ? sym : s.length));
		expect(result[2]).toEqual(['bb', 'cc']);
		expect(result[sym]).toEqual(['a']);
	});
});
