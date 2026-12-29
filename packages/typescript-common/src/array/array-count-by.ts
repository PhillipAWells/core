import { defineValue } from '../internal/define-value.js';
import type { TTransform } from './types.js';

/**
 * Counts how many elements fall into each group defined by `keyFn`.
 *
 * Returns empty object if array is null, undefined, or empty.
 *
 * @template T - The type of array elements
 * @template K - The key type (string, number, or symbol)
 * @param array - The array to count
 * @param keyFn - Function that assigns each element to a group key
 * @returns A record where keys are group identifiers and values are occurrence counts. Returns `{}` if `array` is `null`, `undefined`, or an empty array.
 *
 * @example
 * ```typescript
 * ArrayCountBy(['one', 'two', 'three'], (s) => s.length);
 * // { 3: 2, 5: 1 }
 *
 * ArrayCountBy(users, (u) => u.role);
 * // { admin: 3, member: 12, guest: 1 }
 * ```
 */
export function ArrayCountBy<T, K extends string | number | symbol>(array: readonly T[], keyFn: TTransform<T, K>): Record<K, number> {
	// Consistent null-check: early return for null/undefined arrays
	if (array === null || array === undefined) return {} as Record<K, number>;
	const result = {} as Record<K, number>;
	for (const item of array) {
		const key = keyFn(item);
		// Own properties only, so that keys such as `constructor` and `__proto__` are ordinary keys.
		if (Object.prototype.hasOwnProperty.call(result, key)) {
			result[key]++;
		} else {
			defineValue(result, key, 1);
		}
	}
	return result;
}
