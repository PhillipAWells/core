import type { TPredicate } from './types.js';

/**
 * Checks if an array contains at least one element that passes a predicate test.
 *
 * Uses `array.some()` to check if any element satisfies the predicate condition.
 * Returns false if the array is null, undefined, or empty.
 *
 * @template T - The type of array elements
 * @param array - The array to check
 * @param predicate - A function that tests each element; returns `true` to signal a match
 * @returns `true` if at least one element passes the test, `false` if no element passes, the array is `null`, `undefined`, or empty
 *
 * @example
 * ```typescript
 * ArrayContains([1, 2, 3], (n) => n > 2);   // true
 * ArrayContains([1, 2, 3], (n) => n > 10);  // false
 * ```
 */
export function ArrayContains<T>(array: readonly T[], predicate: TPredicate<T>): boolean {
	// Predicate functions use array.some() / array.every() for consistency
	if (array === null || array === undefined || array.length === 0) {
		return false;
	}
	return array.some(predicate);
}
