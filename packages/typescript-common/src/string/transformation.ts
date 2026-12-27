/** Regex to remove characters that are not word characters, whitespace, or hyphens. */
const SLUGIFY_NORMALIZE_REGEX = /[^\w\s-]/gu;
/** Regex to replace whitespace, underscores, and multiple hyphens with a single hyphen. */
const SLUGIFY_SEPARATOR_REGEX = /[\s_-]+/gu;
/** Regex to trim leading and trailing hyphens. */
const SLUGIFY_TRIM_REGEX = /^-|-$/gu;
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
 * Converts a string to a URL-friendly slug: lower-cases, drops every character that is not an
 * ASCII word character, whitespace or hyphen (accented and other non-ASCII letters are removed,
 * not transliterated), then joins the words with the separator.
 *
 * @param input - The input string
 * @param separator - String placed between words (default `'-'`). Any run of whitespace, hyphens or
 * underscores becomes one separator; leading and trailing runs are dropped. An empty string joins
 * words directly. A non-string value falls back to `'-'`. The separator is inserted literally.
 * @returns The URL-friendly slug, or `''` if `input` is not a string
 *
 * @example
 * ```typescript
 * Slugify('Hello World!'); // 'hello-world'
 * Slugify('The Quick Brown Fox'); // 'the-quick-brown-fox'
 * Slugify('CamelCaseText'); // 'camelcasetext'
 * Slugify('Hello World', '_'); // 'hello_world'
 * Slugify('Hello World', ''); // 'helloworld'
 * ```
 */
export function Slugify(input: string, separator = '-'): string {
	if (typeof input !== 'string') return '';
	const joiner = typeof separator === 'string' ? separator : '-';
	return (
		input
			.toLowerCase()
			.replace(SLUGIFY_NORMALIZE_REGEX, '')
			// Collapsed first, so that there is at most one separator to trim at each end
			.replace(SLUGIFY_SEPARATOR_REGEX, '-')
			.replace(SLUGIFY_TRIM_REGEX, '')
			.replaceAll('-', () => joiner)
	);
}
