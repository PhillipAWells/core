import { defineValue } from '../internal/define-value.js';
/**
 * Flattens a nested object into a single-level object, joining nested keys
 * with `separator` (default: `'.'`).
 *
 * Array values, `Date` instances, and `null` are treated as leaf values and
 * are not traversed.
 *
 * @param obj - The object to flatten
 * @param separator - The string used to join key segments (default: `'.'`)
 * @returns A new flat object with all nested keys joined by the separator
 *
 * @example
 * ```typescript
 * ObjectFlatten({ a: { b: { c: 1 }, d: 2 } });
 * // { 'a.b.c': 1, 'a.d': 2 }
 *
 * ObjectFlatten({ a: { b: 1 } }, '/');
 * // { 'a/b': 1 }
 * ```
 */
export function ObjectFlatten(obj: Record<string, unknown>, separator: string = '.'): Record<string, unknown> {
	return flattenRecursive(obj, separator, '');
}
/**
 * @internal Recursion helper; not part of the public API.
 * @param prefix - Accumulated key prefix from parent recursion level
 */
function flattenRecursive(obj: Record<string, unknown>, separator: string, prefix: string): Record<string, unknown> {
	const result: Record<string, unknown> = {};
	for (const key of Object.keys(obj)) {
		const value = obj[key];
		const newKey = prefix ? `${prefix}${separator}${key}` : key;
		// Arrays and built-ins such as Date, Map, Set and RegExp are kept as values
		if (value !== null && typeof value === 'object' && Object.prototype.toString.call(value) === '[object Object]') {
			for (const [flatKey, flatValue] of Object.entries(flattenRecursive(value as Record<string, unknown>, separator, newKey))) {
				defineValue(result, flatKey, flatValue);
			}
		} else {
			defineValue(result, newKey, value);
		}
	}
	return result;
}
