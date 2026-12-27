import { splitWords } from '../internal/split-words.js';

/** Lower-cases a word and upper-cases its first character. */
function titleWord(word: string): string {
	const first = String.fromCodePoint(word.codePointAt(0)!);
	// Lower-cased as a whole, so that a final Greek sigma is seen as final
	return first.toUpperCase() + word.toLowerCase().slice(first.toLowerCase().length);
}

function wordsOf(value: string): string[] {
	return typeof value === 'string' ? splitWords(value) : [];
}

/**
 * Converts a string to camelCase.
 *
 * The case conversions share one way of finding words, that of the Rust `heck` crate. Anything but an
 * alphabetic character, digit or combining mark separates words and is dropped. A word also ends
 * before a capital that follows a lower-case letter, and the last capital of a run starts the next
 * word when a lower-case letter follows it. Digits stay with the word before them. Unlike `heck`, a
 * combining mark stays with its letter, so decomposed text splits like composed text.
 *
 * @param value - The input string
 * @returns The converted string, or `''` if `value` is not a string
 *
 * @example
 * ```typescript
 * CamelCase('Hello-World'); // 'helloWorld'
 * CamelCase('HELLO_WORLD'); // 'helloWorld'
 * CamelCase('HTTPServer'); // 'httpServer'
 * ```
 */
export function CamelCase(value: string): string {
	return wordsOf(value)
		.map((word, index) => (index === 0 ? word.toLowerCase() : titleWord(word)))
		.join('');
}

/**
 * Capitalizes the first letter of a string.
 *
 * @param value - The input string
 * @returns The capitalized string
 *
 * @example
 * ```typescript
 * Capitalize('hello'); // 'Hello'
 * Capitalize('hello world'); // 'Hello world'
 * ```
 */
export function Capitalize(value: string): string {
	if (typeof value !== 'string') return '';
	return value.charAt(0).toUpperCase() + value.slice(1);
}

/**
 * Converts a string to kebab-case.
 *
 * Words are split as described in {@link CamelCase}.
 *
 * @param value - The input string
 * @returns The converted string, or `''` if `value` is not a string
 *
 * @example
 * ```typescript
 * KebabCase('HelloWorld'); // 'hello-world'
 * KebabCase('HTTPServer'); // 'http-server'
 * ```
 */
export function KebabCase(value: string): string {
	return wordsOf(value)
		.map((word) => word.toLowerCase())
		.join('-');
}

/**
 * Converts a string to PascalCase.
 *
 * Words are split as described in {@link CamelCase}.
 *
 * @param value - The input string
 * @returns The converted string, or `''` if `value` is not a string
 *
 * @example
 * ```typescript
 * PascalCase('hello-world'); // 'HelloWorld'
 * PascalCase('HTTP_server'); // 'HttpServer'
 * ```
 */
export function PascalCase(value: string): string {
	return wordsOf(value).map(titleWord).join('');
}

/**
 * Converts a string to snake_case.
 *
 * Words are split as described in {@link CamelCase}.
 *
 * @param value - The input string
 * @returns The converted string, or `''` if `value` is not a string
 *
 * @example
 * ```typescript
 * SnakeCase('HelloWorld'); // 'hello_world'
 * SnakeCase('parseHTML5Page'); // 'parse_html5_page'
 * ```
 */
export function SnakeCase(value: string): string {
	return wordsOf(value)
		.map((word) => word.toLowerCase())
		.join('_');
}

/**
 * Converts a string to SCREAMING_SNAKE_CASE.
 *
 * Words are split as described in {@link CamelCase}.
 *
 * @param value - The input string
 * @returns The converted string, or `''` if `value` is not a string
 *
 * @example
 * ```typescript
 * ScreamingSnakeCase('HelloWorld'); // 'HELLO_WORLD'
 * ScreamingSnakeCase('hello-world'); // 'HELLO_WORLD'
 * ```
 */
export function ScreamingSnakeCase(value: string): string {
	return wordsOf(value)
		.map((word) => word.toUpperCase())
		.join('_');
}
