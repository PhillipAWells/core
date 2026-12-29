import { z } from 'zod';

import { MakeValidate } from '../make-validate.js';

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
export const ValidateErrorMetadata: (metadata: unknown) => boolean = MakeValidate(AssertErrorMetadata);

/**
 * Base error class for all custom errors in this library.
 *
 * Extends the built-in `Error` with a machine-readable `Code` string and an
 * optional `Metadata` bag for structured diagnostic metadata. This is the base
 * class of the other errors in this library.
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
	/**
	 * Gets the error code from the metadata.
	 *
	 * @returns The error code if present in metadata, undefined otherwise
	 */
	public get Code(): string | undefined {
		return this.Metadata?.code;
	}

	/**
	 * Gets the underlying error that caused this error (Error.cause chain).
	 *
	 * @returns The cause error if present in metadata, undefined otherwise
	 */
	public get Cause(): Error | undefined {
		return this.Metadata?.cause;
	}

	/**
	 * Gets the error metadata.
	 *
	 * @returns The metadata passed to the constructor (`{}` when none was supplied)
	 */
	public get Metadata(): TMetadata | undefined {
		return this.metadata;
	}

	/**
	 * Creates the error, validating `metadata` before delegating to the native `Error` constructor.
	 * Sets `name` to the concrete subclass's constructor name and captures the stack trace where
	 * `Error.captureStackTrace` exists.
	 *
	 * @param message - Human-readable description of the error
	 * @param metadata - Structured metadata for diagnostics; `cause` is forwarded to the native `Error` `cause` option
	 * @throws {ZodError} If `metadata` does not conform to {@link TErrorMetadata}
	 */
	constructor(
		message: string,
		private readonly metadata: TMetadata = {} as TMetadata,
	) {
		AssertErrorMetadata(metadata);
		const { cause } = metadata;
		super(message, { cause });

		// Fix prototype chain so that `instanceof` works correctly when the class
		// is transpiled (e.g. tsc targeting ES5).  Must come before reading
		// `this.constructor.name` because that relies on the prototype being set.
		Object.setPrototypeOf(this, new.target.prototype);
		this.name = this.constructor.name;

		/* eslint-disable @typescript-eslint/no-explicit-any */
		const ErrorWithCapture = Error as ErrorConstructor & {
			captureStackTrace?: (target: object, ctor: new (...args: any[]) => unknown) => void;
		};

		if (typeof ErrorWithCapture.captureStackTrace === 'function') {
			ErrorWithCapture.captureStackTrace(this, this.constructor as new (...args: any[]) => unknown);
		}
	}
}

/**
 * Options accepted by the constructor of a class returned from {@link CreateCodedErrorClass}.
 */
export interface ICodedErrorOptions {
	/** Error code; defaults to the coded class's configured default code when omitted. */
	code?: string;
	/** Underlying cause to chain, if any. Must be an `Error` instance, otherwise the constructor throws a `ZodError`. */
	cause?: Error;
}

/**
 * Constructor shape accepted as the `baseClass` option of {@link CreateCodedErrorClass}.
 *
 * Any class (concrete or `abstract`) that ultimately extends {@link BaseError} and whose
 * constructor accepts `(message, metadata?)` satisfies this — including `abstract` classes, since
 * this is declared as an `abstract new` construct signature.
 */
export type TCodedErrorBaseClass = abstract new (message: string, metadata?: TErrorMetadata) => BaseError<TErrorMetadata>;

/**
 * Options accepted by {@link CreateCodedErrorClass}'s third parameter.
 *
 * @typeParam TBase - The base class type; inferred from {@link ICreateCodedErrorClassOptions.baseClass} when supplied
 */
export interface ICreateCodedErrorClassOptions<TBase extends TCodedErrorBaseClass = typeof BaseError> {
	/**
	 * Base class the generated coded-error class extends instead of {@link BaseError} directly.
	 * Useful for building a multi-level coded-error hierarchy (each level's `CreateCodedErrorClass`
	 * call chains off the previous level's output) or for preserving an existing `instanceof`
	 * chain (e.g. extending an abstract domain-specific base like `ConfigError` that itself
	 * extends `BaseError`). Defaults to `BaseError` itself.
	 */
	baseClass?: TBase;
}

/**
 * Shape of the class returned by {@link CreateCodedErrorClass}.
 *
 * Declared explicitly (rather than letting it be inferred) because a generic function's inferred
 * return type cannot reference `BaseError`'s private `metadata` field in a `.d.ts` declaration
 * emit; naming this interface sidesteps that restriction.
 *
 * @typeParam TCode - Map of code names to their string values
 * @typeParam TInstance - The instance type produced by the constructor (defaults to a plain `BaseError`); overridden
 * when a `baseClass` option is supplied to {@link CreateCodedErrorClass}
 */
export interface ICodedErrorClass<
	TCode extends Readonly<Record<string, string>>,
	TInstance extends BaseError<TErrorMetadata> = BaseError<TErrorMetadata & { code: string }>,
> {
	/**
	 * Constructs a coded error instance. Every constructed instance also exposes `code` as a
	 * lowercase own-property (in addition to the inherited `Code` getter), matching common
	 * error-shape conventions (`error.code`) used outside this package's own `Code` accessor.
	 */
	new (message: string, options?: ICodedErrorOptions): TInstance & { readonly code: string };
	/** Frozen map of this class's built-in error codes (the `codes` argument of {@link CreateCodedErrorClass}). */
	readonly Code: TCode;
}

/**
 * Builds a {@link BaseError} subclass that owns a frozen static `Code` enum and a constructor that
 * defaults `metadata.code` to `defaultCode` and forwards `{ code, cause }` to `super()` — a
 * one-line replacement for hand-rolling that shape.
 *
 * For a base class that is not a {@link BaseError} (such as a framework's HTTP error), use
 * `CreateCodedForeignErrorClass` instead.
 *
 * The returned class can be extended directly (for the common case of no extra constructor logic)
 * or used as-is. Subclasses inherit the static `Code` enum built from `codes`.
 *
 * The static `Code` is `Object.freeze(codes)`, so the object passed as `codes` is itself frozen
 * (shallowly) in place, not copied. The generated constructor throws a `ZodError` when
 * `options.cause` is not an `Error` instance (the metadata validation of {@link BaseError}).
 *
 * @param codes - Map of code names to their string values, typically passed as an `as const` object literal
 * @param defaultCode - Code applied when a caller does not supply `options.code`; defaults to the first value in `codes` (`''` when `codes` is empty)
 * @param options - Optional configuration; supply `{ baseClass }` to extend a class other than {@link BaseError} directly
 * @returns A class extending {@link BaseError} (or `options.baseClass`, when supplied) with a frozen static `Code`
 * property and a `(message, options?)` constructor. Every constructed instance exposes `code` as a lowercase
 * own-property in addition to the inherited `Code` getter.
 *
 * @example
 * ```typescript
 * class FooError extends CreateCodedErrorClass({ NOT_FOUND: 'NOT_FOUND', INVALID: 'INVALID' } as const) {}
 *
 * throw new FooError('Widget not found', { code: FooError.Code.NOT_FOUND });
 * throw new FooError('Widget invalid', { code: FooError.Code.INVALID, cause: originalError });
 * throw new FooError('Widget not found'); // code defaults to the first entry, NOT_FOUND
 * new FooError('Widget not found').code; // 'NOT_FOUND' — lowercase own-property, same value as `.Code`
 * ```
 *
 * @example
 * ```typescript
 * // Extending a different base class (e.g. to preserve an existing `instanceof` chain, or to
 * // chain a multi-level coded hierarchy) via the `baseClass` option:
 * abstract class ConfigError extends BaseError {}
 *
 * class ConfigPathTraversalError extends CreateCodedErrorClass(
 *   { PATH_TRAVERSAL: 'PATH_TRAVERSAL' } as const,
 *   undefined,
 *   { baseClass: ConfigError }
 * ) {}
 *
 * const err = new ConfigPathTraversalError('bad path');
 * err instanceof ConfigError; // true
 * err instanceof BaseError; // true
 * ```
 */
export function CreateCodedErrorClass<TCode extends Readonly<Record<string, string>>>(
	codes: TCode,
	defaultCode?: string,
): ICodedErrorClass<TCode>;
export function CreateCodedErrorClass<TCode extends Readonly<Record<string, string>>, TBase extends TCodedErrorBaseClass>(
	codes: TCode,
	defaultCode: string | undefined,
	options: ICreateCodedErrorClassOptions<TBase>,
): ICodedErrorClass<TCode, InstanceType<TBase>>;
export function CreateCodedErrorClass<
	TCode extends Readonly<Record<string, string>>,
	TBase extends TCodedErrorBaseClass = typeof BaseError,
>(
	codes: TCode,
	defaultCode: string = Object.values(codes)[0] ?? '',
	options: ICreateCodedErrorClassOptions<TBase> = {},
): ICodedErrorClass<TCode, InstanceType<TBase>> {
	const Base: TCodedErrorBaseClass = options.baseClass ?? BaseError;

	/** Coded error class generated by {@link CreateCodedErrorClass}; see that function's JSDoc. */
	class CodedError extends Base {
		public static readonly Code = Object.freeze(codes);

		/** Lowercase own-property mirror of the inherited `Code` getter (see class JSDoc). */
		public readonly code: string;

		/**
		 * Constructs a coded error instance.
		 *
		 * @param message - The error message
		 * @param options - Optional configuration (code and cause)
		 * @throws {ZodError} If `options.cause` is not an `Error` instance
		 */
		constructor(message: string, options: ICodedErrorOptions = {}) {
			const code = options.code ?? defaultCode;
			super(message, { code, cause: options.cause });
			this.code = code;
		}
	}

	return CodedError as unknown as ICodedErrorClass<TCode, InstanceType<TBase>>;
}
