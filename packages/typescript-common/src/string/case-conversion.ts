const CAMEL_CASE_PATTERN_1 = /(?:^\w|[A-Z]|\b\w)/gu;
const CAMEL_CASE_PATTERN_2 = /[-_\s]+(?<char>.)?/gu;
/**
 * Converts a string to camelCase.
 *
 * @param value - The input string
 * @returns The camelCased string
 *
 * @example
 * ```typescript
 * CamelCase('Hello-World'); // 'helloWorld'
 * CamelCase('hello_world'); // 'helloWorld'
 * ```
 */
export function CamelCase(value: string): string {
	if (typeof value !== 'string') return '';
	return value
		.replace(CAMEL_CASE_PATTERN_1, (word, index) => {
			return index === 0 ? word.toLowerCase() : word.toUpperCase();
		})
		.replace(CAMEL_CASE_PATTERN_2, (_, c) => {
			return c ? c.toUpperCase() : '';
		});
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
const KEBAB_CASE_PATTERN_1 = /(?<lower>[a-z])(?<upper>[A-Z])/gu;
const KEBAB_CASE_PATTERN_2 = /[\s_]+/gu;
/**
 * Converts a string to kebab-case.
 *
 * @param value - The input string
 * @returns The kebab-cased string
 *
 * @example
 * ```typescript
 * KebabCase('HelloWorld'); // 'hello-world'
 * KebabCase('hello_world'); // 'hello-world'
 * ```
 */
export function KebabCase(value: string): string {
	if (typeof value !== 'string') return '';
	return value.replace(KEBAB_CASE_PATTERN_1, '$1-$2').replace(KEBAB_CASE_PATTERN_2, '-').toLowerCase();
}
const PASCAL_CASE_PATTERN_1 = /(?:^\w|[A-Z]|\b\w)/gu;
const PASCAL_CASE_PATTERN_2 = /[-_\s]+(?<char>.)?/gu;
/**
 * Converts a string to PascalCase.
 *
 * @param value - The input string
 * @returns The PascalCased string
 *
 * @example
 * ```typescript
 * PascalCase('hello-world'); // 'HelloWorld'
 * PascalCase('hello_world'); // 'HelloWorld'
 * ```
 */
export function PascalCase(value: string): string {
	if (typeof value !== 'string') return '';
	return value
		.replace(PASCAL_CASE_PATTERN_1, (word) => {
			return word.toUpperCase();
		})
		.replace(PASCAL_CASE_PATTERN_2, (_, c) => {
			return c ? c.toUpperCase() : '';
		});
}
const SNAKE_CASE_PATTERN_1 = /(?<lower>[a-z])(?<upper>[A-Z])/gu;
const SNAKE_CASE_PATTERN_2 = /[\s-]+/gu;
/**
 * Converts a string to snake_case.
 *
 * @param value - The input string
 * @returns The snake_cased string
 *
 * @example
 * ```typescript
 * SnakeCase('HelloWorld'); // 'hello_world'
 * SnakeCase('hello-world'); // 'hello_world'
 * ```
 */
export function SnakeCase(value: string): string {
	if (typeof value !== 'string') return '';
	return value.replace(SNAKE_CASE_PATTERN_1, '$1_$2').replace(SNAKE_CASE_PATTERN_2, '_').toLowerCase();
}
/**
 * Converts a string to SCREAMING_SNAKE_CASE.
 *
 * @param value - The input string
 * @returns The SCREAMING_SNAKE_CASED string
 *
 * @example
 * ```typescript
 * ScreamingSnakeCase('HelloWorld'); // 'HELLO_WORLD'
 * ScreamingSnakeCase('hello-world'); // 'HELLO_WORLD'
 * ```
 */
export function ScreamingSnakeCase(value: string): string {
	return SnakeCase(value).toUpperCase();
}
