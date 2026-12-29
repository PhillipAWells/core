import { describe, it, expect } from 'vitest';

import { ArrayCountBy } from '../src/index.js';

describe('ArrayCountBy prototype-key safety', () => {
	it.each(['__proto__', 'constructor', 'toString', 'hasOwnProperty'])('counts %s as an own property', (key) => {
		const before = Object.keys(Object.prototype);
		const result = ArrayCountBy([1, 2, 3], (n) => (n === 2 ? 'other' : key));

		expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
		expect(Object.prototype.hasOwnProperty.call(result, key)).toBe(true);
		expect(Object.getOwnPropertyDescriptor(result, key)?.value).toBe(2);
		expect(Object.getOwnPropertyDescriptor(result, 'other')?.value).toBe(1);
		expect(Object.keys(Object.prototype)).toEqual(before);
	});

	it('still counts numeric and symbol keys', () => {
		const sym = Symbol('s');
		const result = ArrayCountBy(['a', 'bb', 'cc'], (s) => (s === 'a' ? sym : s.length));
		expect(result[2]).toBe(2);
		expect(result[sym]).toBe(1);
	});
});
