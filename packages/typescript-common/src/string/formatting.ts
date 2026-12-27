import { assertCount } from '../internal/assert-count.js';
import type { TFormatParams, TFormatArgs } from './types.js';

// Unicode flag (u) ensures consistent behavior with multi-byte characters (emoji, combining marks).
const INDEX_PLACEHOLDER_REGEX = /\{(\d+)\}/gu;
const KEY_PLACEHOLDER_REGEX = /\{(\w+)\}/gu;
/** Regex to match HTML characters that require escaping. */
const REGEXP_ESCAPE_REGEX = /[.*+?^${}()|[\]\\]/gu;
const HTML_ESCAPE_REGEX = /[&<>"']/gu;
/** Regex to normalize carriage returns and CR+LF sequences to newlines. */
const CARRIAGE_RETURN_REGEX = /\r\n|\r/gu;
/** Regex to match HTML tags. */
/** Regex to split strings on whitespace for word counting. */
const WHITESPACE_SPLIT_REGEX = /\s+/u;
const HTML_ESCAPE_MAP: Record<string, string> = {
	'&': '&amp;',
	'<': '&lt;',
	'>': '&gt;',
	'"': '&quot;',
	"'": '&#039;',
};
/**
 * Escapes a string for safe use in HTML by replacing special characters with
 * their HTML entity equivalents.
 *
 * @param str - The input string
 * @returns The HTML-escaped string
 *
 * @example
 * ```typescript
 * EscapeHTML('<b>Hello & "World"</b>');
 * // '&lt;b&gt;Hello &amp; &quot;World&quot;&lt;/b&gt;'
 * ```
 */
export function EscapeHTML(str: string): string {
	if (typeof str !== 'string') return '';
	return str.replace(HTML_ESCAPE_REGEX, (m) => HTML_ESCAPE_MAP[m] ?? m);
}
/**
 * Formats a string by replacing placeholders with values.
 * Supports both named placeholders {name} and positional {0}, {1}.
 *
 * @param template - The template string with placeholders
 * @param params - Either an object with named parameters or array of positional parameters
 * @returns The formatted string
 *
 * @example
 * ```typescript
 * // Named parameters
 * FormatString('Hello {name}!', { name: 'World' }); // 'Hello World!'
 *
 * // Positional parameters
 * FormatString('Hello {0}!', ['World']); // 'Hello World!'
 *
 * // Mixed types
 * FormatString('Count: {count}, Active: {active}', {
 *   count: 42,
 *   active: true
 * }); // 'Count: 42, Active: true'
 * ```
 */
export function FormatString(template: string, params: TFormatParams | TFormatArgs): string {
	if (template && typeof template === 'string') {
		if (params && (Array.isArray(params) || typeof params === 'object')) {
			if (Array.isArray(params)) {
				return template.replace(INDEX_PLACEHOLDER_REGEX, (match, index) => {
					const value = params[parseInt(index, 10)];
					return value !== undefined && value !== null ? String(value) : match;
				});
			}
			return template.replace(KEY_PLACEHOLDER_REGEX, (match, key) => {
				// Members inherited from Object.prototype (such as `constructor`) are not parameters.
				const value = Object.prototype.hasOwnProperty.call(params, key) ? params[key] : undefined;
				return value !== undefined && value !== null ? String(value) : match;
			});
		}
		return template;
	}
	return '';
}
/**
 * Truncates a string to a specified length, appending an ellipsis if truncated.
 *
 * @param str - The string to truncate
 * @param maxLength - The maximum length before truncation
 * @param ellipsis - The string to append when truncated (default: '...')
 * @returns The truncated string
 * @throws {Error} If `maxLength` is negative, fractional or `NaN`
 *
 * @example
 * ```typescript
 * TruncateString('Hello World', 5); // 'Hello...'
 * TruncateString('Hello World', 5, '!'); // 'Hello!'
 * ```
 */
export function TruncateString(str: string, maxLength: number, ellipsis: string = '...'): string {
	if (typeof str !== 'string') return '';
	assertCount(maxLength, 'TruncateString maxLength');
	if (maxLength === 0) return '';
	if (str.length <= maxLength) {
		return str;
	}
	return str.slice(0, maxLength) + ellipsis;
}
/**
 * Pads a string to a specified length.
 *
 * @param str - The input string
 * @param length - The target length
 * @param char - The text to pad with, repeated and cut to fit (default: ' ')
 * @param padEnd - If true, pads the end; otherwise, pads the start (default: true)
 * @returns The padded string, never longer than `length` unless `str` already is
 * @throws {Error} If `length` is negative, fractional or `NaN`
 *
 * @example
 * ```typescript
 * PadString('hello', 10); // 'hello     '
 * PadString('hello', 10, '*'); // 'hello*****'
 * PadString('hello', 10, '*', false); // '*****hello'
 * ```
 */
export function PadString(str: string, length: number, char: string = ' ', padEnd: boolean = true): string {
	if (typeof str !== 'string') return str ?? '';
	assertCount(length, 'PadString length');
	return padEnd ? str.padEnd(length, char) : str.padStart(length, char);
}
/**
 * Removes all HTML tags from a string.
 *
 * @param str - The input string
 * @returns The string with all HTML tags stripped
 *
 * @example
 * ```typescript
 * StripHTML('<p>Hello <strong>World</strong></p>'); // 'Hello World'
 * ```
 */
export function StripHTML(str: string): string {
	if (typeof str !== 'string') return '';
	// A scan, because a regular expression takes quadratic time on many unclosed tags
	let result = '';
	let from = 0;
	for (let open = str.indexOf('<'); open !== -1; open = str.indexOf('<', from)) {
		const close = str.indexOf('>', open + 1);
		if (close === -1) break;
		result += str.slice(from, open);
		from = close + 1;
	}
	return result + str.slice(from);
}
/**
 * Returns the plural form of a word based on a count.
 *
 * @param word - The singular word
 * @param count - The count to test against
 * @param plural - Optional custom plural form (defaults to `word + 's'`)
 * @returns The singular word when `count === 1`, otherwise the plural
 *
 * @example
 * ```typescript
 * Pluralize('cat', 1);          // 'cat'
 * Pluralize('cat', 3);          // 'cats'
 * Pluralize('child', 2, 'children'); // 'children'
 * ```
 */
export function Pluralize(word: string, count: number, plural?: string): string {
	if (typeof word !== 'string') return '';
	if (word === '') return word;
	return count === 1 ? word : (plural ?? `${word}s`);
}
/**
 * Counts the number of words in a string.
 * Words are separated by one or more whitespace characters.
 *
 * @param str - The input string
 * @returns The number of words
 *
 * @example
 * ```typescript
 * WordCount('hello world'); // 2
 * WordCount('  foo  bar  baz  '); // 3
 * ```
 */
export function WordCount(str: string): number {
	if (typeof str !== 'string') return 0;
	if (str.trim() === '') return 0;
	return str.trim().split(WHITESPACE_SPLIT_REGEX).filter(Boolean).length;
}
/**
 * Counts the number of non-overlapping occurrences of `substr` in `str`.
 *
 * @param str - The string to search in
 * @param substr - The substring to count
 * @returns The number of occurrences; 0 if either argument is empty or not a string
 *
 * @example
 * ```typescript
 * CountOccurrences('hello world hello', 'hello'); // 2
 * CountOccurrences('aaa', 'aa'); // 1  (non-overlapping)
 * ```
 */
export function CountOccurrences(str: string, substr: string): number {
	if (typeof str !== 'string' || typeof substr !== 'string' || !str || !substr) return 0;
	let count = 0;
	let pos = 0;
	while ((pos = str.indexOf(substr, pos)) !== -1) {
		count++;
		pos += substr.length;
	}
	return count;
}
/**
 * Escapes newline characters in a string, replacing all newline sequences
 * with their escaped equivalents for safe use in logging and single-line display.
 *
 * Handles all three newline conventions in order:
 * - Windows CRLF (`\r\n`) → `\\n`
 * - Old Mac CR (`\r`) → `\\n`
 * - Unix LF (`\n`) → `\\n`
 *
 * @param s - The input string
 * @returns The string with all `\r\n` and `\r` sequences replaced by `\n`. Returns an empty string (`''`) if the input is an empty string.
 *
 * @example
 * ```typescript
 * EscapeNewlines('hello\nworld');      // 'hello\\nworld'
 * EscapeNewlines('line1\r\nline2');    // 'line1\\nline2'
 * EscapeNewlines('CR\ronly');          // 'CR\\nonly'
 * EscapeNewlines('no newlines here'); // 'no newlines here'
 * ```
 */
export function EscapeNewlines(s: string): string {
	if (typeof s !== 'string') return '';
	return s.replace(CARRIAGE_RETURN_REGEX, '\n').replace(/\n/gu, '\\n');
}

/**
 * Escapes all regex metacharacters in a string so it can be safely embedded as a
 * literal substring inside a `new RegExp(...)` construction, without any of its
 * characters being interpreted as regex syntax.
 *
 * Escapes: `. * + ? ^ $ { } ( ) | [ ] \`. The hyphen is not escaped, so the result is not safe to
 * embed inside a character class.
 *
 * @param str - The input string
 * @returns The string with all regex metacharacters escaped, or `''` if `str` is not a string
 *
 * @example
 * ```typescript
 * EscapeRegExp('a.b*c'); // 'a\\.b\\*c'
 * new RegExp(`^${EscapeRegExp(userInput)}`);
 * ```
 */
export function EscapeRegExp(str: string): string {
	if (typeof str !== 'string') return '';
	return str.replace(REGEXP_ESCAPE_REGEX, '\\$&');
}
