import { z } from 'zod/v4';
/**
 * Zod schema validating the shape of {@link TErrorMetadata}: an optional string `code` and an optional `cause` Error.
 */
export const ERROR_METADATA_SCHEMA: z.ZodObject<
	{
		code: z.ZodOptional<z.ZodString>;
		cause: z.ZodOptional<z.ZodCustom<Error, Error>>;
	},
	z.core.$strip
> = z.object({
	code: z.string().optional(),
	cause: z.instanceof(Error).optional(),
});

/**
 * Structured metadata accepted by {@link BaseError}.
 */
export type TErrorMetadata = z.infer<typeof ERROR_METADATA_SCHEMA>;

/**
 * Asserts that `metadata` conforms to {@link TErrorMetadata}, throwing a Zod validation error if not.
 *
 * @param metadata - The value to validate
 * @throws {ZodError} if `metadata` does not conform to `TErrorMetadata`
 */
export function AssertErrorMetadata(metadata: unknown): asserts metadata is TErrorMetadata {
	ERROR_METADATA_SCHEMA.parse(metadata);
}
/**
 * Returns `true` if `metadata` conforms to {@link TErrorMetadata}, `false` otherwise.
 *
 * @param metadata - The value to validate
 * @returns `true` if `metadata` is valid `TErrorMetadata`, `false` otherwise
 */
export function ValidateErrorMetadata(metadata: unknown): boolean {
	try {
		AssertErrorMetadata(metadata);
		return true;
	} catch {
		return false;
	}
}
/**
 * Base error class for all custom errors in this library.
 *
 * Extends the built-in `Error` with a machine-readable `Code` string and an
 * optional `Metadata` bag for structured diagnostic metadata. This is the base
 * class extended by error hierarchies elsewhere in the workspace (e.g.
 * `@pawells/http-common`, `@pawells/config`).
 *
 * @example
 * ```typescript
 * class MyError extends BaseError {
 *   constructor(message: string) {
 *     super(message, { code: 'MY_ERROR' });
 *   }
 * }
 * throw new MyError('Something went wrong');
 * ```
 */
export class BaseError<TMetadata extends TErrorMetadata = TErrorMetadata> extends Error {
	private readonly metadata: TMetadata;
	get Code(): string | undefined {
		return this.Metadata?.code;
	}
	get Cause(): Error | undefined {
		return this.Metadata?.cause;
	}
	get Metadata(): TMetadata | undefined {
		return this.metadata;
	}
	/**
	 * @param message - Human-readable description of the error
	 * @param metadata - Structured metadata for diagnostics
	 */
	constructor(message: string, metadata: TMetadata = {} as TMetadata) {
		AssertErrorMetadata(metadata);
		const { cause } = metadata;
		super(message, { cause });
		this.metadata = metadata;
		// Fix prototype chain so that `instanceof` works correctly when the class
		// is transpiled (e.g. tsc targeting ES5).  Must come before reading
		// `this.constructor.name` because that relies on the prototype being set.
		Object.setPrototypeOf(this, new.target.prototype);
		this.name = this.constructor.name;
		const ErrorWithCapture = Error;
		if (typeof ErrorWithCapture.captureStackTrace === 'function') {
			ErrorWithCapture.captureStackTrace(this, this.constructor);
		}
	}
}
