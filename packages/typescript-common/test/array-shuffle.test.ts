import { describe, expect, it } from 'vitest';

import { ArrayShuffle } from '../src/index.js';

describe('ArrayShuffle', () => {
	describe('default (non-mutating) behavior', () => {
		it('returns a new array with the same elements', () => {
			const original = [1, 2, 3, 4, 5];
			const shuffled = ArrayShuffle(original);
			expect(shuffled).toHaveLength(original.length);
			expect([...shuffled].sort()).toEqual([...original].sort());
		});

		it('does not mutate the original array', () => {
			const original = [1, 2, 3];
			const copy = [...original];
			ArrayShuffle(original);
			expect(original).toEqual(copy);
		});

		it('returns a different array reference than the input', () => {
			const original = [1, 2, 3];
			const shuffled = ArrayShuffle(original);
			expect(shuffled).not.toBe(original);
		});

		it('returns an empty array for null input', () => {
			expect(ArrayShuffle(null as unknown as unknown[])).toEqual([]);
		});

		it('returns an empty array for undefined input', () => {
			expect(ArrayShuffle(undefined as unknown as unknown[])).toEqual([]);
		});

		it('handles single-element arrays', () => {
			expect(ArrayShuffle([42])).toEqual([42]);
		});

		it('handles empty arrays', () => {
			expect(ArrayShuffle([])).toEqual([]);
		});

		it('accepts a custom RNG function deterministically', () => {
			const result = ArrayShuffle([1, 2, 3], () => 0);
			expect(result.sort()).toEqual([1, 2, 3]);
		});
	});

	describe('opt-in in-place mutation (mutate=true)', () => {
		it('mutates and returns the same array reference', () => {
			const original = [1, 2, 3, 4, 5];
			const result = ArrayShuffle(original, undefined, true);
			expect(result).toBe(original);
		});

		it('shuffles the elements in place using a deterministic RNG', () => {
			const original = [1, 2, 3, 4, 5];
			const before = [...original];
			ArrayShuffle(original, () => 0.99, true);
			// Contents preserved (same multiset), reference identical.
			expect([...original].sort()).toEqual(before.sort());
		});

		it('preserves all original elements after in-place shuffle', () => {
			const original = [1, 2, 3, 4, 5];
			ArrayShuffle(original, undefined, true);
			expect(original).toHaveLength(5);
			expect(new Set(original)).toEqual(new Set([1, 2, 3, 4, 5]));
		});

		it('returns an empty array for null input even when mutate=true', () => {
			expect(ArrayShuffle(null as unknown as unknown[], undefined, true)).toEqual([]);
		});

		it('handles single-element arrays in place', () => {
			const arr = [42];
			const result = ArrayShuffle(arr, undefined, true);
			expect(result).toBe(arr);
			expect(result).toEqual([42]);
		});

		it('handles empty arrays in place', () => {
			const arr: number[] = [];
			const result = ArrayShuffle(arr, undefined, true);
			expect(result).toBe(arr);
			expect(result).toEqual([]);
		});

		it('does not mutate the original when mutate is explicitly false', () => {
			const original = [1, 2, 3];
			const copy = [...original];
			const result = ArrayShuffle(original, undefined, false);
			expect(result).not.toBe(original);
			expect(original).toEqual(copy);
		});

		it('produces the same permutation in place as the equivalent non-mutating call for a fixed RNG', () => {
			const sequence = [0.1, 0.4, 0.9, 0.2];
			let i = 0;
			const rngA = () => sequence[i++] as number;

			let j = 0;
			const rngB = () => sequence[j++] as number;

			const source = [1, 2, 3, 4, 5];
			const nonMutated = ArrayShuffle(source, rngA);

			const mutateTarget = [1, 2, 3, 4, 5];
			ArrayShuffle(mutateTarget, rngB, true);

			expect(mutateTarget).toEqual(nonMutated);
		});
	});
});

describe('ArrayShuffle RNG returning exactly 1', () => {
	it('never writes undefined and keeps only the original elements', () => {
		const result = ArrayShuffle([1, 2, 3], () => 1);
		expect(result).not.toContain(undefined);
		expect([...result].sort()).toEqual([1, 2, 3]);
	});
});
