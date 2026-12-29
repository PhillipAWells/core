/** Regex to detect strings containing only whitespace. */
const BLANK_STRING_REGEX = /^\s*$/u;
/**
 * Checks if a string is empty or contains only whitespace.
 *
 * @param value - The string to check
 * @returns `true` if the string is empty or contains only whitespace
 *
 * @example
 * ```typescript
 * IsBlankString(''); // true
 * IsBlankString('   '); // true
 * IsBlankString('hello'); // false
 * ```
 */
export function IsBlankString(value: string): boolean {
	return typeof value !== 'string' || BLANK_STRING_REGEX.test(value);
}
/**
 * Compiled regex pattern for hexadecimal validation.
 * Cached for optimal performance with repeated calls.
 */
const HEX_PATTERN = /^(?<prefix>#|0x)?(?<hex>[0-9a-f]+)$/iu;
/**
 * Checks if a string is a valid hexadecimal value.
 *
 * @param value - The input string
 * @returns `true` if the string is a valid hexadecimal value
 *
 * @example
 * ```typescript
 * IsHexString('#ff00ff'); // true
 * IsHexString('0xDEADBEEF'); // true
 * IsHexString('ff00ff'); // true
 * IsHexString('xyz'); // false
 * ```
 */
export function IsHexString(value: string): boolean {
	return typeof value === 'string' && HEX_PATTERN.test(value);
}
