import { describe, it, expect } from 'vitest';

import { ObjectUtilsError } from '../src/index.js';

import { ObjectFlatten } from '../src/index.js';

describe('ObjectFlatten', () => {
	describe('default behavior (unchanged)', () => {
		it('flattens nested objects with default separator', () => {
			expect(ObjectFlatten({ a: { b: { c: 1 }, d: 2 } })).toEqual({ 'a.b.c': 1, 'a.d': 2 });
		});

		it('flattens with a custom separator', () => {
			expect(ObjectFlatten({ a: { b: 1 } }, '/')).toEqual({ 'a/b': 1 });
		});

		it('treats arrays as leaf values', () => {
			expect(ObjectFlatten({ a: [1, 2, 3] })).toEqual({ a: [1, 2, 3] });
		});

		it('treats Date instances as leaf values', () => {
			const d = new Date();
			expect(ObjectFlatten({ a: { b: d } })).toEqual({ 'a.b': d });
		});

		it('passes through top-level primitives unchanged', () => {
			expect(ObjectFlatten({ a: 1, b: 2 })).toEqual({ a: 1, b: 2 });
		});

		it('flattens unlimited depth by default', () => {
			expect(ObjectFlatten({ a: { b: { c: { d: { e: 1 } } } } })).toEqual({ 'a.b.c.d.e': 1 });
		});

		it('silently overwrites on collision by default (unchanged prior behavior)', () => {
			const malicious = { a: { b: 1 }, 'a.b': 2 };
			const result = ObjectFlatten(malicious);
			expect(result['a.b']).toBe(2);
		});

		it('skips prototype-pollution-risk keys', () => {
			const malicious = JSON.parse('{"__proto__": {"polluted": true}, "safe": 1}');
			const result = ObjectFlatten(malicious);
			expect(result).toEqual({ safe: 1 });
		});

		it('does not change behavior when options is an empty object', () => {
			expect(ObjectFlatten({ a: { b: 1 } }, '.', {})).toEqual({ 'a.b': 1 });
		});
	});

	describe('maxDepth option', () => {
		it('keeps nested objects as-is once maxDepth is reached', () => {
			const result = ObjectFlatten({ a: { b: { c: 1 } } }, '.', { maxDepth: 1 });
			expect(result).toEqual({ 'a.b': { c: 1 } });
		});

		it('maxDepth: 0 performs no flattening at all', () => {
			const result = ObjectFlatten({ a: { b: 1 }, c: 2 }, '.', { maxDepth: 0 });
			expect(result).toEqual({ a: { b: 1 }, c: 2 });
		});

		it('matches the config-provider-json one-level-only shape with maxDepth: 1', () => {
			const parsed = { DATABASE: { HOST: 'localhost', PORT: 8080 }, TOP: 'value' };
			const result = ObjectFlatten(parsed, '_', { maxDepth: 1 });
			expect(result).toEqual({ DATABASE_HOST: 'localhost', DATABASE_PORT: 8080, TOP: 'value' });
		});

		it('maxDepth beyond the object depth behaves like unlimited depth', () => {
			const result = ObjectFlatten({ a: { b: { c: 1 } } }, '.', { maxDepth: 10 });
			expect(result).toEqual({ 'a.b.c': 1 });
		});

		it('still treats arrays/Dates as leaves regardless of maxDepth', () => {
			const d = new Date();
			const result = ObjectFlatten({ a: { arr: [1, 2], date: d } }, '.', { maxDepth: 1 });
			expect(result).toEqual({ 'a.arr': [1, 2], 'a.date': d });
		});
	});

	describe('onCollision option', () => {
		it('throws on collision when onCollision is "throw"', () => {
			const malicious = { a: { b: 1 }, 'a.b': 2 };
			expect(() => ObjectFlatten(malicious, '.', { onCollision: 'throw' })).toThrow(ObjectUtilsError);
			expect(() => ObjectFlatten(malicious, '.', { onCollision: 'throw' })).toThrow(/collision/i);
			try {
				ObjectFlatten(malicious, '.', { onCollision: 'throw' });
				expect.fail('Should have thrown');
			} catch (error) {
				expect(error).toBeInstanceOf(ObjectUtilsError);
				expect((error as ObjectUtilsError).code).toBe(ObjectUtilsError.Code.KEY_COLLISION);
			}
		});

		it('does not throw when there is no collision', () => {
			expect(() => ObjectFlatten({ a: { b: 1 }, c: 2 }, '.', { onCollision: 'throw' })).not.toThrow();
		});

		it('explicitly setting onCollision: "overwrite" matches default behavior', () => {
			const malicious = { a: { b: 1 }, 'a.b': 2 };
			const result = ObjectFlatten(malicious, '.', { onCollision: 'overwrite' });
			expect(result['a.b']).toBe(2);
		});

		it('detects a collision produced via maxDepth truncation plus a literal key', () => {
			// { a: { b: { c: 1 } } } truncated at maxDepth 1 produces key 'a.b' -> { c: 1 };
			// a literal top-level 'a.b' key collides with it.
			const malicious = { a: { b: { c: 1 } }, 'a.b': 'literal' };
			expect(() => ObjectFlatten(malicious, '.', { maxDepth: 1, onCollision: 'throw' })).toThrow(ObjectUtilsError);
			expect(() => ObjectFlatten(malicious, '.', { maxDepth: 1, onCollision: 'throw' })).toThrow(/collision/i);
		});
	});

	describe('combined options', () => {
		it('applies maxDepth and onCollision together without error when no collision occurs', () => {
			const result = ObjectFlatten({ a: { b: { c: 1 } }, d: 2 }, '.', { maxDepth: 1, onCollision: 'throw' });
			expect(result).toEqual({ 'a.b': { c: 1 }, d: 2 });
		});
	});
});
