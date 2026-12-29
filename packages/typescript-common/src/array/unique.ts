/**
 * Returns a new array with duplicate values removed.
 *
 * Returns empty array if input is null, undefined, or empty.
 *
 * @template T - The type of array elements
 * @param array - The input array
 * @returns A new array containing only unique values (preserves first occurrence order). Returns `[]` if `array` is `null`, `undefined`, or empty.
 *
 * @remarks Uses reference equality for objects. Two distinct objects with
 * identical property values are **not** considered equal and will both be kept.
 *
 * @example
 * ```typescript
 * Unique([1, 2, 2, 3, 1]); // [1, 2, 3]
 * Unique(['a', 'b', 'a']); // ['a', 'b']
 * ```
 */
export function Unique<T>(array: readonly T[]): T[] {
	// Consistent null-check: early return for null/undefined/empty arrays
	if (!array || array.length === 0) {
		return [];
	}
	return [...new Set(array)];
}
