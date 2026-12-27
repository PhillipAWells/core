import type { ICodedErrorOptions } from './base-error.js';

/**
 * Constructor shape accepted as the `base` argument of {@link CreateCodedForeignErrorClass}.
 *
 * Any class (concrete or `abstract`) whose instances are `Error`s satisfies this, regardless of its
 * constructor signature — e.g. NestJS's `HttpException`, `DOMException`-style platform errors, or a
 * third-party error base. The coded class supplies the base's constructor arguments itself via the
 * {@link TCodedForeignArgsBuilder} callback, whose return type is the base's own parameter tuple
 * (`TArgs`), so the arguments are type-checked against the base.
 *
 * @typeParam TArgs - The base class's constructor parameter tuple; inferred from `base`
 * @typeParam TInstance - The base class's instance type; inferred from `base`
 */
export type TCodedForeignBaseClass<TArgs extends readonly unknown[] = never[], TInstance extends Error = Error> = abstract new (
	...args: TArgs
) => TInstance;

/**
 * Callback that maps a coded class's `(message, options, code)` constructor input onto the
 * constructor arguments of the foreign base class.
 *
 * It is the caller's responsibility to forward `options.cause` (if the base supports a cause) and
 * to translate any extra fields carried on `options` into whatever the base expects.
 *
 * @typeParam TArgs - The foreign base class's constructor parameter tuple
 * @typeParam TOptions - The (possibly extended) options type accepted by the coded class's constructor
 * @param message - The error message passed to the coded class's constructor
 * @param options - The options passed to the coded class's constructor (`{}` when omitted)
 * @param code - The resolved error code (`options.code ?? defaultCode`)
 * @returns The argument tuple forwarded to `super(...)` of the foreign base class
 */
export type TCodedForeignArgsBuilder<TArgs extends readonly unknown[], TOptions extends ICodedErrorOptions = ICodedErrorOptions> = (
	message: string,
	options: TOptions,
	code: string,
) => TArgs;

/**
 * Shape of the class returned by {@link CreateCodedForeignErrorClass}.
 *
 * Declared as an exported interface (rather than left to inference) so a subclass declared with
 * `class X extends CreateCodedForeignErrorClass(...) {}` — or a `const Base: ICodedForeignErrorClass<...>`
 * annotation — can name it through the package entry point in emitted `.d.ts` files.
 *
 * @typeParam TCode - Map of code names to their string values
 * @typeParam TInstance - The instance type of the foreign base class (e.g. `HttpException`)
 * @typeParam TOptions - The options type accepted by the constructor (defaults to {@link ICodedErrorOptions})
 */
export interface ICodedForeignErrorClass<
	TCode extends Readonly<Record<string, string>>,
	TInstance extends Error = Error,
	TOptions extends ICodedErrorOptions = ICodedErrorOptions,
> {
	/**
	 * Constructs a coded error instance. Every constructed instance exposes the resolved code both as
	 * the PascalCase `Code` getter and as a lowercase `code` own-property.
	 */
	new (message: string, options?: TOptions): TInstance & { readonly Code: string; readonly code: string };
	/** Frozen map of this class's built-in error codes. */
	readonly Code: TCode;
}

/**
 * Builds a subclass of an arbitrary `Error`-derived (non-`BaseError`) base class that owns a frozen
 * static `Code` enum, a lowercase `code` own-property and a PascalCase `Code` getter — the same
 * contract {@link CreateCodedErrorClass} provides for `BaseError` subclasses, generalized to a
 * foreign base such as NestJS's `HttpException`.
 *
 * The helper is framework-agnostic: it never imports the base it decorates. Because a foreign
 * base's constructor signature is unknown, the caller supplies `buildBaseArgs`, which maps the
 * coded class's uniform `(message, options?)` constructor input onto the base's own constructor
 * arguments. The returned class therefore keeps `instanceof` for both itself and the foreign base
 * (and `Error`), and preserves every behaviour of the base (e.g. an `HttpException`'s status and
 * response) — only the code contract is added.
 *
 * Contract of the generated class:
 * - `static readonly Code` is `Object.freeze(codes)`, which freezes the `codes` object passed in
 *   (shallowly, in place) rather than a copy.
 * - `new (message, options?)` resolves the code as `options.code ?? defaultCode` (`defaultCode`
 *   falls back to the first value of `codes`), calls `super(...buildBaseArgs(message, options, code))`,
 *   then sets `this.code` and `this.name` (to the concrete subclass's constructor name, matching `BaseError`).
 * - The instance exposes `code` (lowercase own-property) and a `Code` getter returning the same value.
 * - The prototype chain is repaired with `Object.setPrototypeOf(this, new.target.prototype)`.
 *
 * Use {@link CreateCodedErrorClass} instead when the class can extend {@link BaseError}.
 *
 * @typeParam TCode - Map of code names to their string values
 * @typeParam TArgs - The foreign base class's constructor parameter tuple; inferred from `base`
 * @typeParam TInstance - The foreign base class's instance type; inferred from `base`
 * @typeParam TOptions - The options type accepted by the constructor; inferred from the annotated `options`
 * parameter of `buildBaseArgs`, defaulting to {@link ICodedErrorOptions}. Must extend it.
 * @param base - The foreign base class to extend (e.g. `HttpException`)
 * @param codes - Map of code names to their string values, typically an `as const` object literal
 * @param buildBaseArgs - Maps `(message, options, code)` to the base class's constructor arguments; responsible for forwarding `options.cause`
 * @param defaultCode - Code applied when a caller does not supply `options.code`; defaults to the first value in `codes` (`''` when `codes` is empty)
 * @returns A class extending `base` with a frozen static `Code`, a lowercase `code` own-property and a PascalCase `Code` getter
 *
 * @example
 * ```typescript
 * // Coded class on top of a foreign base whose constructor is (response, status, options)
 * class ForeignHttpError extends Error {
 *   constructor(public readonly response: object, public readonly status: number, options?: { cause?: unknown }) {
 *     super('http error', options);
 *   }
 * }
 *
 * class CacheError extends CreateCodedForeignErrorClass(
 *   ForeignHttpError,
 *   { CACHE_ERROR: 'CACHE_ERROR' } as const,
 *   (message, options) => [{ message }, 500, { cause: options.cause }]
 * ) {}
 *
 * const err = new CacheError('cache unavailable', { cause: new Error('redis down') });
 * err instanceof CacheError; // true
 * err instanceof ForeignHttpError; // true
 * err.Code; // 'CACHE_ERROR'
 * CacheError.Code.CACHE_ERROR; // 'CACHE_ERROR'
 * ```
 */
export function CreateCodedForeignErrorClass<
	TCode extends Readonly<Record<string, string>>,
	TArgs extends readonly unknown[] | [],
	TInstance extends Error,
	TOptions extends ICodedErrorOptions = ICodedErrorOptions,
>(
	base: TCodedForeignBaseClass<TArgs, TInstance>,
	codes: TCode,
	buildBaseArgs: TCodedForeignArgsBuilder<TArgs, TOptions>,
	defaultCode: string = Object.values(codes)[0] ?? '',
): ICodedForeignErrorClass<TCode, TInstance, TOptions> {
	// A class cannot extend an abstract, generically-parameterised constructor type directly; the runtime
	// shape is always correct because `buildBaseArgs` produces the base's own argument tuple.
	const Base = base as unknown as new (...args: unknown[]) => Error;

	/** Coded error class generated by {@link CreateCodedForeignErrorClass}; see that function's JSDoc. */
	class CodedForeignError extends Base {
		public static readonly Code = Object.freeze(codes);

		/** Lowercase own-property carrying the resolved error code. */
		public readonly code: string;

		/**
		 * PascalCase accessor for {@link CodedForeignError.code}, matching the `Code` getter that
		 * `BaseError`-derived coded classes expose.
		 *
		 * @returns The machine-readable error code
		 */
		public get Code(): string {
			return this.code;
		}

		/**
		 * Constructs a coded error instance.
		 *
		 * @param message - The error message
		 * @param options - Optional configuration (code, cause, and any extra fields `buildBaseArgs` reads);
		 *   no validation is applied, so `cause` is passed to `buildBaseArgs` as given
		 */
		constructor(message: string, options: TOptions = {} as TOptions) {
			const code = options.code ?? defaultCode;
			super(...buildBaseArgs(message, options, code));
			this.code = code;
			Object.setPrototypeOf(this, new.target.prototype);
			this.name = this.constructor.name;
		}
	}

	return CodedForeignError as unknown as ICodedForeignErrorClass<TCode, TInstance, TOptions>;
}
