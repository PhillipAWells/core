import { describe, it, expect } from 'vitest';

import { ObjectEquals } from '../src/index.js';

describe('ObjectEquals Date/RegExp versus other kinds', () => {
	it('returns false for a Date or RegExp compared with a non-matching type', () => {
		expect(ObjectEquals(new Date(), {})).toBe(false);
		expect(ObjectEquals({}, new Date())).toBe(false);
		expect(ObjectEquals(/a/, {})).toBe(false);
		expect(ObjectEquals({}, /a/)).toBe(false);
		expect(ObjectEquals(new Date(0), /a/)).toBe(false);
		expect(ObjectEquals(/a/, new Date(0))).toBe(false);
	});

	it('still compares same-kind Date and RegExp values', () => {
		expect(ObjectEquals(new Date(0), new Date(0))).toBe(true);
		expect(ObjectEquals(new Date(0), new Date(1))).toBe(false);
		expect(ObjectEquals(/a/g, /a/g)).toBe(true);
		expect(ObjectEquals(/a/g, /a/i)).toBe(false);
	});
});
