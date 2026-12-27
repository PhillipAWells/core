/**
 * Performs a deep comparison between two values to determine if they are equivalent.
 * Handles primitives, objects, arrays, dates, regular expressions, and special values like NaN.
 *
 * @param a - First value to compare
 * @param b - Second value to compare
 * @returns True if the values are equivalent, false otherwise
 *
 * @example
 * ```typescript
 * // Primitive values
 * ObjectEquals(42, 42); // true
 * ObjectEquals('hello', 'hello'); // true
 * ObjectEquals(true, false); // false
 *
 * // Objects
 * ObjectEquals({ a: 1, b: 2 }, { a: 1, b: 2 }); // true
 * ObjectEquals({ a: 1, b: 2 }, { a: 1, b: 3 }); // false
 *
 * // Nested objects
 * const obj1 = { user: { name: 'John', age: 30 }, active: true };
 * const obj2 = { user: { name: 'John', age: 30 }, active: true };
 * ObjectEquals(obj1, obj2); // true
 *
 * // Arrays
 * ObjectEquals([1, 2, 3], [1, 2, 3]); // true
 * ObjectEquals([1, [2, 3]], [1, [2, 3]]); // true
 *
 * // Date objects
 * const date1 = new Date('2023-01-01');
 * const date2 = new Date('2023-01-01');
 * ObjectEquals(date1, date2); // true
 *
 * // Regular expressions
 * ObjectEquals(/abc/g, /abc/g); // true
 * ObjectEquals(/abc/g, /abc/i); // false
 *
 * // Special cases
 * ObjectEquals(NaN, NaN); // true (unlike === comparison)
 * ObjectEquals(null, undefined); // false
 * ```
 */
export function ObjectEquals(a: unknown, b: unknown): boolean {
	// If the values are strictly equal, return true
	if (a === b) return true;
	// Handle NaN special case - NaN should equal NaN for assertion purposes
	if (typeof a === 'number' && typeof b === 'number' && isNaN(a) && isNaN(b)) {
		return true;
	}
	// Null/undefined guards — all subsequent branches assume non-null objects.
	if (a === null || b === null || a === undefined || b === undefined) return false;
	if (typeof a !== typeof b) return false;
	if (typeof a !== 'object') return false;
	const aObj = a as Record<PropertyKey, unknown>;
	const bObj = b as Record<PropertyKey, unknown>;
	// Handle Date objects
	if (a instanceof Date && b instanceof Date) {
		return a.getTime() === b.getTime();
	}
	// Handle RegExp objects
	if (a instanceof RegExp && b instanceof RegExp) {
		return a.toString() === b.toString();
	}
	// Handle arrays
	if (Array.isArray(a) && Array.isArray(b)) {
		if (a.length !== b.length) return false;
		// Compare each element in the arrays
		for (let i = 0; i < a.length; i++) {
			if (!ObjectEquals(a[i], b[i])) return false;
		}
		return true;
	}
	// If one is array and the other isn't, they're not equal
	if (Array.isArray(a) !== Array.isArray(b)) return false;
	// Compare object properties
	const keysA = Object.keys(aObj);
	const keysB = Object.keys(bObj);
	if (keysA.length !== keysB.length) return false;
	// Also compare symbol properties
	const symbolsA = Object.getOwnPropertySymbols(aObj);
	const symbolsB = Object.getOwnPropertySymbols(bObj);
	if (symbolsA.length !== symbolsB.length) return false;
	for (const key of keysA) {
		if (!Object.hasOwn(bObj, key)) return false;
		if (!ObjectEquals(aObj[key], bObj[key])) return false;
	}
	const symbolsBSet = new Set(symbolsB);
	for (const symbol of symbolsA) {
		if (!symbolsBSet.has(symbol)) return false;
		if (!ObjectEquals(aObj[symbol], bObj[symbol])) return false;
	}
	return true;
}
