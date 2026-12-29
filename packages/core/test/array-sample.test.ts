import { describe, expect, it } from 'vitest';

import { ArraySample } from '../src/index.js';

describe('ArraySample', () => {
	describe('single-element overload', () => {
		it('returns an element from the array', () => {
			const arr = [1, 2, 3, 4, 5];
			const result = ArraySample(arr);
			expect(arr).toContain(result);
		});

		it('returns undefined for an empty array', () => {
			expect(ArraySample([])).toBeUndefined();
		});

		it('returns undefined for a null array', () => {
			expect(ArraySample(null as unknown as number[])).toBeUndefined();
		});

		it('returns undefined for an undefined array', () => {
			expect(ArraySample(undefined as unknown as number[])).toBeUndefined();
		});

		it('returns the only element for a single-element array', () => {
			expect(ArraySample([42])).toBe(42);
		});

		it('accepts an injectable RNG function and uses it deterministically', () => {
			const arr = ['a', 'b', 'c', 'd'];

			// rng() * arr.length -> floor(0 * 4) = 0
			expect(ArraySample(arr, () => 0)).toBe('a');

			// rng() * arr.length -> floor(0.99 * 4) = 3
			expect(ArraySample(arr, () => 0.99)).toBe('d');
		});

		it('calls the injected RNG exactly once for single-element sampling', () => {
			let calls = 0;
			const rng = () => {
				calls += 1;
				return 0.5;
			};

			ArraySample([1, 2, 3, 4], rng);
			expect(calls).toBe(1);
		});

		it('does not call the injected RNG when the array is empty', () => {
			let calls = 0;
			const rng = () => {
				calls += 1;
				return 0.5;
			};

			expect(ArraySample([], rng)).toBeUndefined();
			expect(calls).toBe(0);
		});

		it('defaults to Math.random when no RNG is provided', () => {
			const arr = [1, 2, 3];
			const result = ArraySample(arr);
			expect(arr).toContain(result);
		});
	});

	describe('n-element overload (unaffected by the single-element RNG addition)', () => {
		it('returns n elements', () => {
			const arr = [1, 2, 3, 4, 5];
			const result = ArraySample(arr, 3);
			expect(result).toHaveLength(3);
			result.forEach((v) => expect(arr).toContain(v));
		});

		it('returns no more than array length', () => {
			expect(ArraySample([1, 2], 10)).toHaveLength(2);
		});

		it('returns no duplicates when sampling n', () => {
			const result = ArraySample([1, 2, 3, 4, 5], 5);
			expect(new Set(result).size).toBe(5);
		});

		it('returns an empty array when n is 0', () => {
			expect(ArraySample([1, 2, 3], 0)).toEqual([]);
		});

		it('returns an empty array for an empty array input', () => {
			expect(ArraySample([], 3)).toEqual([]);
		});

		it('accepts a custom RNG as the third argument, deterministically', () => {
			const result = ArraySample([1, 2, 3], 2, () => 0.5);
			expect(result).toHaveLength(2);
		});

		it('produces a deterministic, reproducible result for a fixed RNG sequence', () => {
			const sequence = [0.1, 0.2, 0.3];
			let i = 0;
			const rng = () => sequence[i++] as number;

			const rng2 = (() => {
				let j = 0;
				return () => sequence[j++] as number;
			})();

			const first = ArraySample([1, 2, 3], 3, rng);
			const second = ArraySample([1, 2, 3], 3, rng2);
			expect(first).toEqual(second);
		});
	});

	describe('overload disambiguation', () => {
		it('treats a function second argument as the RNG for single-element sampling, not as n', () => {
			const arr = [1, 2, 3];
			const result = ArraySample(arr, () => 0);
			// Must be a single element (not an array) — proves it took the single-element branch.
			expect(Array.isArray(result)).toBe(false);
			expect(result).toBe(1);
		});

		it('treats a number second argument as n, not as an RNG', () => {
			const result = ArraySample([1, 2, 3, 4, 5], 2);
			expect(Array.isArray(result)).toBe(true);
			expect(result).toHaveLength(2);
		});
	});
});

describe('ArraySample edge cases', () => {
	it('returns [] for n = 0', () => {
		expect(ArraySample([1, 2, 3], 0)).toEqual([]);
	});

	it.each([-1, -100, Number.NaN])('rejects n = %s', (n) => {
		expect(() => ArraySample([1, 2, 3], n)).toThrow('ArraySample n');
	});

	it('returns all elements when n exceeds the length', () => {
		expect([...ArraySample([1, 2, 3], 10)].sort()).toEqual([1, 2, 3]);
	});

	it('never yields undefined when the RNG returns exactly 1', () => {
		expect(ArraySample([1, 2, 3], () => 1)).toBe(3);
		const result = ArraySample([1, 2, 3], 2, () => 1);
		expect(result).toHaveLength(2);
		expect(result.every((item) => [1, 2, 3].includes(item))).toBe(true);
	});
});
