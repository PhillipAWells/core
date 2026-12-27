/** Regex to remove characters that are not word characters, whitespace, or hyphens. */
const SLUGIFY_NORMALIZE_REGEX = /[^\w\s-]/gu;
/** Regex to replace whitespace, underscores, and multiple hyphens with a single hyphen. */
const SLUGIFY_SEPARATOR_REGEX = /[\s_-]+/gu;
/** Regex to trim leading and trailing hyphens. */
const SLUGIFY_TRIM_REGEX = /^-+|-+$/gu;
/**
 * Reverses a string.
 *
 * @param input - The input string
 * @returns The reversed string
 *
 * @example
 * ```typescript
 * ReverseString('hello'); // 'olleh'
 * ReverseString('12345'); // '54321'
 * ```
 */
export function ReverseString(input: string): string {
	if (typeof input !== 'string') return '';
	return Array.from(input).reverse().join('');
}
/**
 * Converts a string to a URL-friendly slug.
 *
 * @param input - The input string
 * @returns The URL-friendly slug
 *
 * @example
 * ```typescript
 * Slugify('Hello World!'); // 'hello-world'
 * Slugify('The Quick Brown Fox'); // 'the-quick-brown-fox'
 * Slugify('CamelCaseText'); // 'camelcasetext'
 * ```
 */
export function Slugify(input: string): string {
	if (typeof input !== 'string') return '';
	return input
		.toLowerCase()
		.trim()
		.replace(SLUGIFY_NORMALIZE_REGEX, '')
		.replace(SLUGIFY_SEPARATOR_REGEX, '-')
		.replace(SLUGIFY_TRIM_REGEX, '');
}
