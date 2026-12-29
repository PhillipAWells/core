/**
 * Options accepted by {@link GetErrorMessage}.
 */
export interface IGetErrorMessageOptions {
	/**
	 * When `true`, a non-`Error` value that is a JSON-serializable object (or array) is returned
	 * as its `JSON.stringify()` representation instead of `String(value)` — which produces the
	 * uninformative `'[object Object]'` for plain objects. Falls back to `String(value)` when
	 * `JSON.stringify` throws (e.g. a circular reference) or would itself return `undefined`
	 * (e.g. a value containing only `undefined`/function/symbol members).
	 *
	 * Defaults to `false`, preserving the original `String(value)` behavior for every value type.
	 */
	jsonStringifyObjects?: boolean;
}

/**
 * Stringifies an arbitrary non-`Error` value the same way {@link GetErrorMessage} does for its
 * top-level non-`Error` case: `JSON.stringify()` when `options.jsonStringifyObjects` is set and
 * the value is a JSON-serializable object/array, falling back to `String(value)` otherwise (or
 * whenever `JSON.stringify` throws or returns `undefined`). A value that cannot be converted at all
 * gives a generic tag such as `[object Object]`, never an exception.
 *
 * @param value - The non-`Error` value to stringify
 * @param options - See {@link IGetErrorMessageOptions}
 * @returns The JSON representation or `String(value)`
 */
function stringifyErrorValue(value: unknown, options: IGetErrorMessageOptions): string {
	if (options?.jsonStringifyObjects && typeof value === 'object' && value !== null) {
		try {
			const json = JSON.stringify(value);
			if (typeof json === 'string') return json;
		} catch {
			// Circular structure or other serialization error; fall through to String() below.
		}
	}

	return describe(value);
}

/** `String(value)`, for any value. */
function describe(value: unknown): string {
	try {
		return String(value);
	} catch {
		// No usable string conversion, such as an object without a prototype
	}
	try {
		return Object.prototype.toString.call(value);
	} catch {
		return '[unprintable value]';
	}
}

/** `instanceof Error` throws for a revoked proxy. */
function isError(value: unknown): value is Error {
	try {
		return value instanceof Error;
	} catch {
		return false;
	}
}

/** Reads a property of an error, whose getter may throw. */
function readProperty(error: Error, name: 'message' | 'cause' | 'stack'): unknown {
	try {
		return error[name];
	} catch {
		return undefined;
	}
}

function messageOf(error: Error): string {
	const message = readProperty(error, 'message');
	return typeof message === 'string' ? message : message === undefined || message === null ? '' : describe(message);
}

/**
 * Derives a human-readable message for an `Error`'s `cause`, if it has one worth surfacing.
 * Returns `undefined` when `cause` is `undefined`/`null`, or stringifies to an empty string —
 * signaling to {@link GetErrorMessage} that nothing should be appended.
 *
 * @param cause - The `cause` property of an `Error`
 * @param options - See {@link IGetErrorMessageOptions}
 * @returns The non-empty cause message, or `undefined` when there is nothing to append
 */
function getCauseMessage(cause: unknown, options: IGetErrorMessageOptions): string | undefined {
	if (cause === undefined || cause === null) return undefined;

	const message = isError(cause) ? messageOf(cause) : stringifyErrorValue(cause, options);
	return message.length > 0 ? message : undefined;
}

/**
 * Safely extracts a human-readable message from an unknown error value.
 *
 * Returns `error.message` when the value is an `Error` instance. When that `Error` also carries a
 * `cause` (per the standard `Error` `cause` option) with a non-empty derived message, the cause's
 * message is appended as `` `${message} (caused by: ${causeMessage})` `` — `causeMessage` is the
 * cause's own `.message` when it is itself an `Error`, otherwise its string coercion (or, if opted
 * in, JSON representation) via the same logic as the non-`Error` case below. A `cause` that is
 * `undefined`/`null`/empty after stringification is not appended, leaving the returned message
 * unchanged from `error.message`.
 *
 * Falls back to `String(error)` for all other values, including primitives,
 * plain objects, `null`, and `undefined` — unless `options.jsonStringifyObjects` is set, in which
 * case a non-`Error` object/array value is JSON-stringified instead (see {@link IGetErrorMessageOptions}).
 *
 * Cause messages can carry internal detail (hosts, paths, queries): do not show the result to end
 * users unchecked.
 *
 * @param error - The value to extract a message from (typically caught in a `catch` block)
 * @param options - Optional behavior flags; see {@link IGetErrorMessageOptions}
 * @returns The error message string (with an appended `(caused by: ...)` suffix when a meaningful
 * `cause` is present), or the string coercion (or, if opted in, JSON representation) of the value
 * if it is not an `Error`. Never throws: a value with no usable string conversion, such as
 * `Object.create(null)`, gives a generic tag such as `[object Object]`
 *
 * @example
 * ```typescript
 * try {
 *   riskyOperation();
 * } catch (err) {
 *   logger.error(GetErrorMessage(err)); // always a string
 * }
 *
 * GetErrorMessage(new Error('something failed')); // 'something failed'
 * GetErrorMessage('plain string error');          // 'plain string error'
 * GetErrorMessage(42);                            // '42'
 * GetErrorMessage(null);                          // 'null'
 * GetErrorMessage({ key: 'value' });                                        // '[object Object]' (default, unchanged)
 * GetErrorMessage({ key: 'value' }, { jsonStringifyObjects: true });        // '{"key":"value"}'
 *
 * GetErrorMessage(new Error('fetch failed', { cause: new Error('DEPTH_ZERO_SELF_SIGNED_CERT') }));
 * // 'fetch failed (caused by: DEPTH_ZERO_SELF_SIGNED_CERT)'
 * GetErrorMessage(new Error('failed', { cause: 'plain string cause' }));
 * // 'failed (caused by: plain string cause)'
 * ```
 */
export function GetErrorMessage(error: unknown, options: IGetErrorMessageOptions = {}): string {
	if (isError(error)) {
		const message = messageOf(error);
		const causeMessage = getCauseMessage(readProperty(error, 'cause'), options);
		return causeMessage === undefined ? message : `${message} (caused by: ${causeMessage})`;
	}

	return stringifyErrorValue(error, options);
}

/**
 * Safely extracts the stack trace from an unknown error value.
 *
 * Returns `error.stack` when the value is an `Error` instance and `stack` is defined.
 * Returns `undefined` for non-`Error` values, or when `stack` is absent or an empty string (which
 * can occur in environments that do not support `Error.captureStackTrace`).
 *
 * @param error - The value to extract a stack trace from (typically caught in a `catch` block)
 * @returns The stack trace string, or `undefined` if unavailable
 *
 * @example
 * ```typescript
 * try {
 *   riskyOperation();
 * } catch (err) {
 *   const stack = GetErrorStack(err);
 *   if (stack) logger.debug(stack);
 * }
 *
 * GetErrorStack(new Error('oops'));  // 'Error: oops\n    at ...'
 * GetErrorStack('not an error');    // undefined
 * GetErrorStack(null);              // undefined
 * ```
 */
export function GetErrorStack(error: unknown): string | undefined {
	const stack = isError(error) ? readProperty(error, 'stack') : undefined;
	return typeof stack === 'string' && stack.length > 0 ? stack : undefined;
}

/**
 * Normalizes an unknown caught/rejected value to an `Error` instance.
 *
 * Returns the value unchanged when it is already an `Error`. Otherwise wraps it in a new `Error`
 * whose message is the value's string coercion, mirroring how `WithRetry` and similar helpers
 * normalize non-`Error` throws.
 *
 * @param value - The value to normalize (typically caught in a `catch` block or a rejected promise)
 * @returns `value` itself if it is an `Error`, otherwise a new `Error` wrapping its string form
 * (the original value is not attached as `cause`). Never throws
 *
 * @example
 * ```typescript
 * try {
 *   riskyOperation();
 * } catch (err) {
 *   const error = ToError(err); // always an Error instance
 *   logger.error(error.message, { stack: error.stack });
 * }
 *
 * ToError(new Error('boom'));  // returned as-is
 * ToError('plain string');     // new Error('plain string')
 * ToError(42);                 // new Error('42')
 * ```
 */
export function ToError(value: unknown): Error {
	return isError(value) ? value : new Error(describe(value));
}

/** An `Error` with a system error code. Declared here so that no Node.js types are needed. */
export interface IErrnoException extends Error {
	code: string;
	errno?: number;
	path?: string;
	syscall?: string;
}

/**
 * Type guard narrowing an unknown caught error to a system error with a string `code`, as Node.js reports them.
 *
 * @param error - The caught value to check
 * @returns `true` if `error` is an `Error` instance that has a string `code` property (own or
 * inherited); the code value itself is not validated against any errno list
 *
 * @example
 * ```typescript
 * try {
 *   await fs.open(path, 'r');
 * }
 * catch (error: unknown) {
 *   if (IsErrnoException(error) && error.code === 'ENOENT') {
 *     // handle missing file
 *   }
 * }
 * ```
 */
export function IsErrnoException(error: unknown): error is IErrnoException {
	return error instanceof Error && 'code' in error && typeof (error as { code?: unknown }).code === 'string';
}
