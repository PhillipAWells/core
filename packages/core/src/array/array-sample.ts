import { assertCount } from '../internal/assert-count.js';

/**
 * Returns a single random element from an array.
 *
 * @template T - The type of array elements
 * @param array - The array to sample from
 * @param random - Optional custom RNG function (returns number between 0 and 1). Defaults to `Math.random`.
 * @returns A random element, or `undefined` if the array is `null`, `undefined`, or empty
 *
 * @example
 * ```typescript
 * ArraySample([1, 2, 3, 4, 5]); // e.g. 3
 * ArraySample([1, 2, 3], undefined, () => 0.5); // deterministic with custom RNG
 * ```
 */
export function ArraySample<T>(array: readonly T[], random?: () => number): T | undefined;
/**
 * Returns `n` unique random elements from an array (without replacement).
 * If `n` exceeds the array length, all elements are returned in random order.
 *
 * @template T - The type of array elements
 * @param array - The array to sample from
 * @param n - How many elements to sample
 * @param random - Optional custom RNG function (returns number between 0 and 1). Defaults to `Math.random`.
 * @returns An array of `n` randomly selected elements. Returns `[]` if `array` is `null`, `undefined`, or empty.
 * @throws {Error} If `n` is negative, fractional or `NaN`
 *
 * @example
 * ```typescript
 * ArraySample([1, 2, 3, 4, 5], 3); // e.g. [4, 1, 3]
 * ArraySample([1, 2, 3], 2, () => 0.5); // deterministic with custom RNG
 * ```
 */
export function ArraySample<T>(array: readonly T[], n: number, random?: () => number): T[];
export function ArraySample<T>(array: readonly T[], nOrRandom?: number | (() => number), random?: () => number): T | T[] | undefined {
	const n = typeof nOrRandom === 'function' ? undefined : nOrRandom;
	const rng = (typeof nOrRandom === 'function' ? nOrRandom : random) ?? Math.random;
	if (n !== undefined) assertCount(n, 'ArraySample n');
	if (!array || array.length === 0) {
		return n !== undefined ? [] : undefined;
	}
	if (n === undefined) {
		return array[Math.min(Math.floor(rng() * array.length), array.length - 1)];
	}
	// Fisher-Yates partial shuffle for O(n) sampling
	const copy = [...array];
	const count = Math.min(n, copy.length);
	for (let i = 0; i < count; i++) {
		const j = Math.min(i + Math.floor(rng() * (copy.length - i)), copy.length - 1);
		const tmp = copy[j] as T;
		copy[j] = copy[i] as T;
		copy[i] = tmp;
	}
	return copy.slice(0, count);
}
