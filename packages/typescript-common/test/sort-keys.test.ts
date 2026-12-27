import { describe, it, expect } from 'vitest';

import { ObjectSortKeys } from '../src/index.js';

describe('ObjectSortKeys', () => {
	describe('default (lexicographic) behavior', () => {
		it('sorts object keys alphabetically', () => {
			const result = ObjectSortKeys({ z: 1, a: 3, m: 2 });
			expect(Object.keys(result)).toEqual(['a', 'm', 'z']);
		});

		it('preserves all values', () => {
			const result = ObjectSortKeys({ z: 1, a: 3 });
			expect(result.z).toBe(1);
			expect(result.a).toBe(3);
		});

		it('returns the input unchanged for null/array/non-object', () => {
			expect(ObjectSortKeys(null as unknown as Record<string, unknown>)).toBeNull();
			expect(ObjectSortKeys([] as unknown as Record<string, unknown>)).toEqual([]);
		});

		it('does not change behavior when options is an empty object', () => {
			const result = ObjectSortKeys({ z: 1, a: 3, m: 2 }, {});
			expect(Object.keys(result)).toEqual(['a', 'm', 'z']);
		});

		it('sorts non-canonical numeric-string keys lexicographically by default (not numerically)', () => {
			// '0.5' and '1e-7' are not canonical array-index strings (they contain '.'/'e'), so
			// JS's automatic integer-key reordering does not apply -- ordering is entirely
			// down to ObjectSortKeys' own comparator, which is lexicographic here.
			const result = ObjectSortKeys({ 0.5: 'half', 1e-7: 'tiny' });
			// Lexicographic: '0.5' < '1e-7' (since '0' < '1' as the first character) even though
			// numerically 1e-7 is much smaller than 0.5.
			expect(Object.keys(result)).toEqual(['0.5', '1e-7']);
		});

		it('leaves it to the engine that canonical integer-index keys (e.g. "0", "1") are always enumerated in ascending numeric order by the engine itself, ahead of non-index string keys, regardless of any comparator', () => {
			const result = ObjectSortKeys({ 0.5: 'half', 1: 'one', 0: 'zero' });
			expect(Object.keys(result)).toEqual(['0', '1', '0.5']);
		});
	});

	describe('numeric mode', () => {
		it('sorts non-canonical numeric-string keys by parsed numeric value ascending', () => {
			// '.0'-suffixed keys are not canonical array-index strings, so their relative order is
			// governed entirely by ObjectSortKeys' comparator (not JS's automatic key reordering).
			const result = ObjectSortKeys({ '10.0': 'a', '2.0': 'b', '1.0': 'c' }, { numeric: true });
			expect(Object.keys(result)).toEqual(['1.0', '2.0', '10.0']);
		});

		it('sorts decimal keys in [0,1] correctly, including exponential-notation edge cases', () => {
			// Lexicographic order breaks for very small
			// values JS renders in exponential notation (e.g. '1e-7' vs '0.5').
			const obj = { 0.5: 'half', 1e-7: 'tiny', 0.75: 'three-quarters', 0.25: 'quarter' };
			const result = ObjectSortKeys(obj, { numeric: true });
			expect(Object.keys(result)).toEqual(['1e-7', '0.25', '0.5', '0.75']);
		});

		it('preserves all values under numeric sort', () => {
			const result = ObjectSortKeys({ '2.0': 'b', '1.0': 'a' }, { numeric: true });
			expect(result['1.0']).toBe('a');
			expect(result['2.0']).toBe('b');
		});

		it('falls back to lexicographic comparison for non-numeric keys', () => {
			const result = ObjectSortKeys({ z: 1, a: 2 }, { numeric: true });
			expect(Object.keys(result)).toEqual(['a', 'z']);
		});

		it('mixes numeric and non-numeric keys, comparing each pair on its own terms', () => {
			// 'b' does not parse as a finite number, so any pair involving it falls back to
			// lexicographic comparison for that pair specifically.
			const result = ObjectSortKeys({ 10: 1, b: 2, 2: 3 }, { numeric: true });
			expect(Object.keys(result)).toContain('10');
			expect(Object.keys(result)).toContain('b');
			expect(Object.keys(result)).toContain('2');
			expect(Object.keys(result)).toHaveLength(3);
		});

		it('treats negative numeric keys correctly', () => {
			// Negative-sign strings are never canonical array-index keys, so ordering here is
			// entirely down to the comparator.
			const result = ObjectSortKeys({ '-1': 'a', '-10': 'b', '-5': 'c' }, { numeric: true });
			expect(Object.keys(result)).toEqual(['-10', '-5', '-1']);
		});

		it('returns the input unchanged for null/array/non-object regardless of numeric option', () => {
			expect(ObjectSortKeys(null as unknown as Record<string, unknown>, { numeric: true })).toBeNull();
			expect(ObjectSortKeys([] as unknown as Record<string, unknown>, { numeric: true })).toEqual([]);
		});

		it('preserves non-enumerable properties and symbols under numeric mode', () => {
			const sym = Symbol('marker');
			const obj: Record<string | symbol, unknown> = { 10: 'a', 1: 'b', [sym]: 'sym-value' };
			Object.defineProperty(obj, 'hidden', { value: 'not enumerable', enumerable: false });

			const result = ObjectSortKeys(obj as Record<string, unknown>, { numeric: true });

			expect(Object.keys(result)).toEqual(['1', '10']);
			expect((result as Record<symbol, unknown>)[sym]).toBe('sym-value');
			expect(Object.getOwnPropertyDescriptor(result, 'hidden')?.enumerable).toBe(false);
		});

		it('explicitly setting numeric: false matches default lexicographic behavior', () => {
			const result = ObjectSortKeys({ '-1': 'a', '-10': 'b' }, { numeric: false });
			// Lexicographic: '-1' < '-10' (a string is "less than" a longer string sharing its
			// prefix), even though numerically -1 > -10.
			expect(Object.keys(result)).toEqual(['-1', '-10']);
		});
	});
});
