/**
 * Compares two strings with optional case-insensitive matching.
 *
 * @param a - The first string to compare
 * @param b - The second string to compare
 * @param caseInsensitive - Whether to perform case-insensitive comparison (default: false)
 * @returns True if the strings match according to the comparison mode
 *
 * @example
 * ```typescript
 * StringEquals('Hello', 'Hello'); // true
 * StringEquals('Hello', 'hello'); // false
 * StringEquals('Hello', 'hello', true); // true
 * ```
 *
 * @see {@link IsBlankString}
 * @see {@link Capitalize}
 */
export function StringEquals(a: string, b: string, caseInsensitive: boolean = false): boolean {
	// Non-strings have no case: they are compared as they are.
	if (caseInsensitive && typeof a === 'string' && typeof b === 'string') {
		// Note: toLowerCase() allocates a new string per call.
		// For performance-critical loops (>1000 calls/sec), consider:
		// a.localeCompare(b, undefined, { sensitivity: 'accent' }) which avoids allocations.
		return a.toLowerCase() === b.toLowerCase();
	}
	return a === b;
}
