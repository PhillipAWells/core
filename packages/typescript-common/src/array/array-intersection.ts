import { ObjectEquals } from '../object/equals.js';
import type { TArrayComparisonOptions } from './types.js';
/**
 * Returns the intersection of two arrays (elements present in both)
 * Optimized O(n+m) complexity using Set-based approach.
 * Supports custom comparators for advanced comparison logic, deep equality checking, or key extraction.
 *
 * @template T - The type of array elements
 * @param array1 - First array
 * @param array2 - Second array
 * @param options - Optional configuration. Choose one strategy: `comparator`, `useDeepEqual`, or `keyFn`.
 * @param options.comparator - Custom function to determine if elements are equal (optional)
 * @param options.useDeepEqual - Use deep equality for comparison (optional)
 * @param options.keyFn - Optional function to extract a primitive key for O(n+m) Set-based lookup. When provided, enables efficient comparison by mapping each item to a key that can be stored in a Set. Example: `{ keyFn: item => item.id }` for objects with a unique id field.
 * @returns Array containing elements present in both arrays. Returns `[]` if either `array1` or `array2` is `null`, `undefined`, or an empty array.
 *
 * @remarks
 * Complexity varies by strategy: reference equality and `keyFn` paths are O(n+m) using Set/Map backing,
 * while `comparator` and `useDeepEqual` paths are O(n·m) by nature (arbitrary comparators cannot be hashed).
 * For large arrays, prefer `keyFn` over custom comparators for better performance.
 *
 * @example
 * ```typescript
 * // Basic intersection with primitives
 * ArrayIntersection([1, 2, 3], [2, 3, 4]); // [2, 3]
 *
 * // Deep equality comparison with objects
 * const arr1 = [{ id: 1, name: 'Alice' }, { id: 2, name: 'Bob' }];
 * const arr2 = [{ id: 2, name: 'Bob' }, { id: 3, name: 'Charlie' }];
 * ArrayIntersection(arr1, arr2, { useDeepEqual: true });
 * // [{ id: 2, name: 'Bob' }]
 *
 * // Custom comparator
 * ArrayIntersection(arr1, arr2, {
 *   comparator: (a, b) => a.id === b.id
 * });
 * // [{ id: 2, name: 'Bob' }]
 *
 * // Key function for O(n+m) lookup
 * ArrayIntersection(arr1, arr2, {
 *   keyFn: item => item.id
 * });
 * // [{ id: 2, name: 'Bob' }]
 * ```
 *
 * @complexity O(n+m) where n and m are array lengths (O(n*m) with custom comparator or deep equality)
 */
export function ArrayIntersection<T>(array1: readonly T[], array2: readonly T[], options?: TArrayComparisonOptions<T>): T[] {
	if (!array1 || !array2) {
		return [];
	}
	// Type narrowing: determine which strategy to use
	if (!options) {
		// No options: use reference equality (===)
		const set2 = new Set(array2);
		return array1.filter((item) => set2.has(item));
	}
	if ('keyFn' in options && options.keyFn !== undefined) {
		// Use key function for O(n+m) Set-based lookup
		const keyFn = options.keyFn;
		const set2 = new Set(array2.map(keyFn));
		return array1.filter((item) => set2.has(keyFn(item)));
	}
	if ('comparator' in options && options.comparator !== undefined) {
		// Use custom comparator
		// Optimize by checking smaller array to reduce comparisons from n*m to min(n,m)*max(n,m)
		const [smaller, larger] = array1.length <= array2.length ? [array1, array2] : [array2, array1];
		return smaller.filter((item) => larger.some((otherItem) => options.comparator(item, otherItem)));
	}
	if (options.useDeepEqual) {
		// Use deep equality
		// Optimize by checking smaller array
		// PERFORMANCE NOTE: This nested .some() call is O(n*m) where n and m are array lengths.
		// For large arrays using deep equality, this can be 100-1000x slower than necessary.
		const [smaller, larger] = array1.length <= array2.length ? [array1, array2] : [array2, array1];
		return smaller.filter((item) => larger.some((otherItem) => ObjectEquals(item, otherItem)));
	}
	// Fallback (should not reach here with proper type narrowing)
	const set2 = new Set(array2);
	return array1.filter((item) => set2.has(item));
}
