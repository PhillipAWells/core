import { SemVer } from 'semver';
import { z } from 'zod';
/**
 * Zod schema for MongoDB ObjectId validation.
 *
 * Validates 24-character hexadecimal strings that conform to MongoDB's ObjectId format.
 *
 * @returns {z.ZodType<string>} Zod schema that validates ObjectId format
 *
 * @example
 * const id = OBJECT_ID_SCHEMA.parse('507f1f77bcf86cd799439011');
 * // Type: string
 *
 * @example
 * const result = OBJECT_ID_SCHEMA.safeParse('invalid');
 * // { success: false, error: ZodError }
 */
// YYYY-MM-DD, optionally followed by a time and a UTC offset.
const ISO_DATE_REGEX =
	/^(?<day>(?:\d{4}|[+-]\d{6})-\d{2}-\d{2})(?:[Tt ](?:[01]\d|2[0-4]):[0-5]\d(?::[0-5]\d(?:\.\d+)?)?(?:[Zz]|[+-](?:[01]\d|2[0-3]):?[0-5]\d)?)?$/;

function parseIsoDate(text: string): Date | undefined {
	const day = ISO_DATE_REGEX.exec(text)?.groups?.['day'];
	if (day === undefined) return undefined;
	// Date rolls an impossible day such as 02-30 over into the next month, so compare it back.
	const midnight = new Date(day);
	if (Number.isNaN(midnight.getTime()) || !midnight.toISOString().startsWith(day)) return undefined;
	const date = new Date(text);
	return Number.isNaN(date.getTime()) ? undefined : date;
}

export const OBJECT_ID_SCHEMA: z.ZodString = z.string().regex(/^[a-f\d]{24}$/i, 'Invalid ObjectId');

/**
 * Type inferred from OBJECT_ID_SCHEMA.
 *
 * Represents a valid MongoDB ObjectId string (24 hex characters).
 */
export type TObjectId = z.infer<typeof OBJECT_ID_SCHEMA>;

/**
 * Zod schema for semantic version validation.
 *
 * Transforms valid semantic version strings into SemVer instances. Zod schemas validate
 * and return results rather than throw errors. Use .parse() to throw on invalid input,
 * or .safeParse() to return a Result object.
 *
 * @returns {z.ZodType<SemVer>} Zod schema that parses and transforms to SemVer instance
 *
 * @remarks
 * Invalid inputs throw errors when using .parse(), but .safeParse() returns a failure Result
 * without throwing. The transform produces a SemVer instance rather than a string.
 *
 * @example
 * ```typescript
 * const version = SEMVER_SCHEMA.parse('1.2.3');
 * console.log(version.major); // 1
 * ```
 *
 * @example
 * ```typescript
 * const result = SEMVER_SCHEMA.safeParse('invalid');
 * if (!result.success) {
 *   console.error('Invalid semver:', result.error);
 * }
 * ```
 */
export const SEMVER_SCHEMA: z.ZodPipe<z.ZodString, z.ZodTransform<SemVer, string>> = z.string().transform((val, ctx) => {
	try {
		return new SemVer(val);
	} catch {
		ctx.addIssue({
			code: z.ZodIssueCode.custom,
			message: `Invalid semver string: "${val}"`,
		});
		return z.NEVER;
	}
});
/**
 * Zod validator for ZodObject schemas (z.object()).
 *
 * Uses instanceof check to validate that a value is a Zod object schema.
 * Useful for runtime type guards when working with Zod schemas dynamically.
 *
 * @returns {z.ZodType<ZodObject<ZodRawShape>>} Zod schema that validates ZodObject instances
 *
 * @warning When using across module boundaries or in bundled environments,
 * instanceof checks may fail due to multiple ZodObject constructor instances.
 * If you encounter false negatives, consider using ZodObject method inspection
 * as an alternative validation strategy.
 *
 * @example
 * const schema = z.object({ name: z.string() });
 * ZOD_OBJECT_SCHEMA.parse(schema); // OK
 * ZOD_OBJECT_SCHEMA.parse("not a schema"); // throws ZodError
 */
export const ZOD_OBJECT_SCHEMA: z.ZodCustom<
	z.ZodObject<
		Readonly<{
			[k: string]: z.core.$ZodType<unknown, unknown, z.core.$ZodTypeInternals<unknown, unknown>>;
		}>,
		z.core.$strip
	>,
	z.ZodObject<
		Readonly<{
			[k: string]: z.core.$ZodType<unknown, unknown, z.core.$ZodTypeInternals<unknown, unknown>>;
		}>,
		z.core.$strip
	>
> = z.custom((val) => val instanceof z.ZodObject, { message: 'Must be a Zod object schema' });

/**
 * Type inferred from ZOD_OBJECT_SCHEMA.
 *
 * Represents a Zod object schema with arbitrary shape.
 */
export type TZodObjectSchema = z.infer<typeof ZOD_OBJECT_SCHEMA>;
/**
 * Recursive type for JSON-serializable values.
 *
 * Represents any value that can be safely serialized to JSON: primitives, arrays, or objects
 * with string keys and JSON-serializable values. Null is included but undefined is not.
 */
export type TJSONSerializable =
	| string
	| number
	| boolean
	| null
	| TJSONSerializable[]
	| {
			[key: string]: TJSONSerializable;
	  };

/**
 * Zod schema for generic JSON-serializable values.
 *
 * Validates that input conforms to the JSON-serializable type: strings, numbers, booleans,
 * null, arrays, and objects with string keys. Uses lazy evaluation to support recursive
 * structures without infinite type expansion.
 *
 * @returns {z.ZodType<TJSONSerializable>} Zod schema that validates JSON-serializable values
 *
 * @remarks
 * This schema uses z.lazy() to enable recursive validation of nested structures.
 * Undefined values and functions are rejected; only JSON-safe primitives and containers are allowed.
 *
 * @example
 * JSON_SERIALIZABLE_SCHEMA.parse({ name: 'Alice', age: 30, tags: ['a', 'b'] }); // OK
 *
 * @example
 * JSON_SERIALIZABLE_SCHEMA.parse({ fn: () => {} }); // throws ZodError (function not allowed)
 */
export const JSON_SERIALIZABLE_SCHEMA: z.ZodType<TJSONSerializable> = z.lazy(() =>
	z.union([
		z.string(),
		z.number(),
		z.boolean(),
		z.null(),
		z.array(JSON_SERIALIZABLE_SCHEMA),
		z.record(z.string(), JSON_SERIALIZABLE_SCHEMA),
	]),
);
/**
 * Zod schema for generic JSON objects.
 *
 * Validates that input is an object with string keys and JSON-serializable values.
 * More restrictive than JSON_SERIALIZABLE_SCHEMA because it disallows arrays and primitives
 * at the root level.
 *
 * @returns {z.ZodType} Zod schema that validates JSON objects with string keys
 *
 * @example
 * JSON_OBJECT_SCHEMA.parse({ a: 1, b: 'hello', c: null }); // OK
 *
 * @example
 * JSON_OBJECT_SCHEMA.parse([1, 2, 3]); // throws ZodError (array not allowed at root)
 */
export const JSON_OBJECT_SCHEMA: z.ZodRecord<
	z.ZodString,
	z.ZodType<TJSONSerializable, unknown, z.core.$ZodTypeInternals<TJSONSerializable, unknown>>
> = z.record(z.string(), JSON_SERIALIZABLE_SCHEMA);
/**
 * Zod schema for JSON date string validation.
 *
 * Transforms ISO 8601 date strings (`YYYY-MM-DD`, optionally with a time and UTC offset) into
 * Date instances. Any other text, including an impossible date such as `2024-02-30`, is rejected.
 *
 * @returns {z.ZodType<Date>} Zod schema that parses and transforms strings to Date instances
 *
 * @example
 * const date = JSON_DATE_SCHEMA.parse('2024-01-15T10:30:00Z');
 * console.log(date.getFullYear()); // 2024
 *
 * @example
 * JSON_DATE_SCHEMA.parse('not-a-date'); // throws ZodError
 * JSON_DATE_SCHEMA.parse('20240115'); // throws ZodError: only the extended format, with `-` and `:`
 */
export const JSON_DATE_SCHEMA: z.ZodPipe<z.ZodString, z.ZodTransform<Date, string>> = z.string().transform((val, ctx) => {
	const date = parseIsoDate(val);
	if (date === undefined) {
		ctx.addIssue({
			code: z.ZodIssueCode.custom,
			message: `Invalid date string (ISO 8601 expected): "${val}"`,
		});
		return z.NEVER;
	}
	return date;
});
