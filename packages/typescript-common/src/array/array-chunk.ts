import { assertCount } from '../internal/assert-count.js';

/**
 * Chunks an array into smaller arrays of a specified size.
 *
 * @template T - The type of array elements
 * @param array - The array to split
 * @param size - Size of each chunk (last chunk may be smaller)
 * @returns Array of arrays, each of the specified size. Returns `[]` if `array` is `null`, `undefined`, or `size` is 0. An infinite `size` yields one chunk.
 * @throws {Error} If `size` is negative, fractional or `NaN`
 *
 * @example
 * ```typescript
 * ArrayChunk([1, 2, 3, 4, 5], 2); // [[1, 2], [3, 4], [5]]
 * ArrayChunk(['a', 'b', 'c'], 2); // [['a', 'b'], ['c']]
 * ```
 */
export function ArrayChunk<T>(array: readonly T[], size: number): T[][] {
	if (array == null) {
		return [];
	}
	assertCount(size, 'ArrayChunk size');
	if (size === 0) {
		return [];
	}
	if (size === Infinity) {
		return array.length === 0 ? [] : [array.slice()];
	}
	const result: T[][] = [];
	for (let i = 0; i < array.length; i += size) {
		result.push(array.slice(i, i + size));
	}
	return result;
}
