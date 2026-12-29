/** Regex matching combining marks. */
const SLUGIFY_MARK_REGEX = /\p{M}/gu;
/** Latin letters without a Unicode decomposition, lower-case, with the ASCII text a slug uses for each. */
const SLUGIFY_LETTERS: Readonly<Record<string, string>> = {
	ß: 'ss',
	æ: 'ae',
	œ: 'oe',
	ø: 'o',
	đ: 'd',
	ð: 'd',
	ł: 'l',
	þ: 'th',
	ħ: 'h',
	ı: 'i',
};
/** Regex matching the letters of `SLUGIFY_LETTERS`. */
const SLUGIFY_LETTER_REGEX = /[ßæœøđðłþħı]/gu;
/** Regex matching dashes and the fraction slash, which separate words. */
const SLUGIFY_DASH_REGEX = /[\p{Pd}\u2044]/gu;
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
 * Converts a string to a URL-friendly slug: decomposes it (Unicode NFKD) and removes combining
 * marks, so that an accented letter keeps its base letter, turns every dash (such as `—` and `‐`)
 * and the fraction slash into a hyphen, lower-cases, replaces the Latin letters
 * that do not decompose (`ß` with `ss`, `æ` with `ae`, `œ` with `oe`, `ø` with `o`, `đ` and `ð`
 * with `d`, `ł` with `l`, `þ` with `th`, `ħ` with `h`, `ı` with `i`, in either case), drops every
 * character that is not an ASCII word character, whitespace or hyphen, then joins the words with the
 * separator.
 *
 * No locale rules apply (`ü` gives `u`). Other letters, including all non-Latin scripts, are
 * removed, so the result can be `''`.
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
 * Slugify('Café Münster'); // 'cafe-munster'
 * Slugify('Straße'); // 'strasse'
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
			// Marks go first, as `normalize` takes quadratic time to reorder a long run of them
			.replace(SLUGIFY_MARK_REGEX, '')
			.normalize('NFKD')
			.replace(SLUGIFY_MARK_REGEX, '')
			.replace(SLUGIFY_DASH_REGEX, '-')
			.toLowerCase()
			.replace(SLUGIFY_LETTER_REGEX, (letter) => SLUGIFY_LETTERS[letter]!)
			.replace(SLUGIFY_NORMALIZE_REGEX, '')
			// Collapsed first, so that there is at most one separator to trim at each end
			.replace(SLUGIFY_SEPARATOR_REGEX, '-')
			.replace(SLUGIFY_TRIM_REGEX, '')
			.replaceAll('-', () => joiner)
	);
}
