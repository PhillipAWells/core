import { ObjectEquals } from '../object/equals.js';
import type { TArrayComparisonOptions } from './types.js';
/**
 * Returns elements present in the first array but not in the second (set difference).
 * Optimised O(n+m) using a Set when no custom comparator is provided.
 * Supports custom comparators for advanced comparison logic, deep equality checking, or key extraction.
 *
 * @template T - The type of array elements
 * @param array1 - The source array
 * @param array2 - Elements to exclude
 * @param options - Optional configuration. Choose one strategy: `comparator`, `useDeepEqual`, or `keyFn`.
 * @param options.comparator - Custom function to determine if elements are equal (optional)
 * @param options.useDeepEqual - Use deep equality for comparison (optional)
 * @param options.keyFn - Optional function to extract a primitive key for O(n+m) Set-based lookup. When provided, enables efficient comparison by mapping each item to a key that can be stored in a Set. Example: `{ keyFn: item => item.id }` for objects with a unique id field.
 * @returns Array of elements in `array1` that are not in `array2`. Returns `[]` if `array1` is `null`, `undefined`, or an empty array.
 *
 * @remarks
 * Complexity varies by strategy: reference equality and `keyFn` paths are O(n+m) using Set/Map backing,
 * while `comparator` and `useDeepEqual` paths are O(n·m) by nature (arbitrary comparators cannot be hashed).
 * For large arrays, prefer `keyFn` over custom comparators for better performance.
 *
 * @example
 * ```typescript
 * // Basic difference with primitives
 * ArrayDifference([1, 2, 3, 4], [2, 4]); // [1, 3]
 *
 * // Deep equality comparison with objects
 * const arr1 = [{ id: 1, name: 'Alice' }, { id: 2, name: 'Bob' }];
 * const arr2 = [{ id: 2, name: 'Bob' }, { id: 3, name: 'Charlie' }];
 * ArrayDifference(arr1, arr2, { useDeepEqual: true });
 * // [{ id: 1, name: 'Alice' }]
 *
 * // Custom comparator
 * ArrayDifference(arr1, arr2, {
 *   comparator: (a, b) => a.id === b.id
 * });
 * // [{ id: 1, name: 'Alice' }]
 *
 * // Key function for O(n+m) lookup
 * ArrayDifference(arr1, arr2, {
 *   keyFn: item => item.id
 * });
 * // [{ id: 1, name: 'Alice' }]
 * ```
 *
 * @complexity O(n+m) for primitive values, O(n+m) with keyFn, O(n*m) when a comparator or deep equality is provided
 */
export function ArrayDifference<T>(array1: readonly T[], array2: readonly T[], options?: TArrayComparisonOptions<T>): T[] {
	if (!array1) return [];
	if (!array2 || array2.length === 0) return [...array1];
	// Type narrowing: determine which strategy to use
	if (!options) {
		// No options: use reference equality (===)
		const set2 = new Set(array2);
		return array1.filter((item) => !set2.has(item));
	}
	if ('keyFn' in options && options.keyFn !== undefined) {
		// Use key function for O(n+m) Set-based lookup
		const keyFn = options.keyFn;
		const set2 = new Set(array2.map(keyFn));
		return array1.filter((item) => !set2.has(keyFn(item)));
	}
	if ('comparator' in options && options.comparator !== undefined) {
		// Use custom comparator
		// Note: For difference operation, we can't optimize by checking smaller array first
		// because we must always filter array1 to preserve output order.
		return array1.filter((item) => !array2.some((other) => options.comparator(item, other)));
	}
	if (options.useDeepEqual) {
		// Use deep equality
		// Note: For difference operation, we can't optimize by checking smaller array first
		// because we must always filter array1 to preserve output order.
		return array1.filter((item) => !array2.some((other) => ObjectEquals(item, other)));
	}
	// Fallback (should not reach here with proper type narrowing)
	const set2 = new Set(array2);
	return array1.filter((item) => !set2.has(item));
}
