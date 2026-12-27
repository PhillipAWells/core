/**
 * Flattens a nested array to a specified depth (default: all levels).
 *
 * @template T - The leaf element type
 * @param array - The nested array to flatten
 * @param depth - How many levels deep to flatten (default: `Number.MAX_SAFE_INTEGER`)
 * @returns Flattened array of `T`. Returns `[]` if `array` is `null` or `undefined`.
 *
 * @example
 * ```typescript
 * ArrayFlatten([1, [2, [3, [4]]]]); // [1, 2, 3, 4]
 * ArrayFlatten([1, [2, [3]]], 1);   // [1, 2, [3]]
 * ```
 */
export function ArrayFlatten<T = unknown>(array: readonly unknown[], depth?: number): T[] {
	if (array === null || array === undefined) return [];
	return array.flat(depth ?? Number.MAX_SAFE_INTEGER) as T[];
}
