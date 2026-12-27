/**
 * String validator function type.
 *
 * A validator function that tests if a string meets certain criteria.
 *
 * @param value - The string to validate
 * @returns true if the string passes validation, false otherwise
 *
 * @example
 * ```typescript
 * const isLong: TStringValidator = (s) => s.length > 10;
 * isLong('hello'); // false
 * isLong('hello world'); // true
 * ```
 */
export type TStringValidator = (value: string) => boolean;
/**
 * String formatter function type with optional parameters.
 *
 * A formatter function that transforms a string with optional formatting parameters.
 *
 * @param value - The string to format
 * @param params - Optional formatting parameters
 * @returns The formatted string
 *
 * @example
 * ```typescript
 * const uppercase: TStringFormatter = (s) => s.toUpperCase();
 * uppercase('hello'); // 'HELLO'
 * ```
 */
export type TStringFormatter = (value: string, ...params: unknown[]) => string;
/**
 * String transformer function type.
 *
 * A transformer function that converts input to a transformed string output.
 *
 * @param input - The input string
 * @returns The transformed string
 *
 * @example
 * ```typescript
 * const reverse: TStringTransformer = (s) => Array.from(s).reverse().join('');
 * reverse('hello'); // 'olleh'
 * ```
 */
export type TStringTransformer = (input: string) => string;
/**
 * Case converter function type.
 *
 * A function that converts a string to a specific case format (camelCase, PascalCase, etc.).
 *
 * @param value - The string to convert
 * @returns The string in the target case format
 *
 * @example
 * ```typescript
 * const toCamel: TCaseConverter = (s) => s.replace(/-(.)/g, (_, c) => c.toUpperCase());
 * toCamel('hello-world'); // 'helloWorld'
 * ```
 */
export type TCaseConverter = (value: string) => string;
/**
 * String predicate function type.
 *
 * A predicate function that tests if a string meets a specific condition.
 *
 * @param value - The string to test
 * @returns true if the string passes the predicate, false otherwise
 *
 * @example
 * ```typescript
 * const isEmail: TStringPredicate = (s) => s.includes('@');
 * isEmail('user@example.com'); // true
 * isEmail('invalid'); // false
 * ```
 */
export type TStringPredicate = (value: string) => boolean;
/**
 * Format parameter value types.
 *
 * Supported types for placeholder values in string formatting operations.
 *
 * @example
 * ```typescript
 * const values: TFormatValue[] = [42, 'hello', true, null, undefined];
 * ```
 */
export type TFormatValue = string | number | boolean | null | undefined;
/**
 * Format parameters as key-value pairs.
 *
 * Object structure for named placeholder substitution in string formatting.
 *
 * @example
 * ```typescript
 * const params: TFormatParams = { name: 'World', count: 42 };
 * ```
 */
export type TFormatParams = Record<string, TFormatValue>;
/**
 * Format parameters as positional array.
 *
 * Array structure for positional placeholder substitution in string formatting.
 *
 * @example
 * ```typescript
 * const args: TFormatArgs = ['World', 42, true];
 * ```
 */
export type TFormatArgs = TFormatValue[];
