/**
 * Safely extracts a human-readable message from an unknown error value.
 *
 * Returns `error.message` when the value is an `Error` instance.
 * Falls back to `String(error)` for all other values, including primitives,
 * plain objects, `null`, and `undefined`.
 *
 * @param error - The value to extract a message from (typically caught in a `catch` block)
 * @returns The error message string, or the string coercion of the value if it is not an `Error`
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
 * ```
 */
export function GetErrorMessage(error: unknown): string {
	if (error instanceof Error) return error.message;
	return String(error);
}
/**
 * Safely extracts the stack trace from an unknown error value.
 *
 * Returns `error.stack` when the value is an `Error` instance and `stack` is defined.
 * Returns `undefined` for non-`Error` values or when `stack` is absent (which can occur
 * in environments that do not support `Error.captureStackTrace`).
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
	if (error instanceof Error && typeof error.stack === 'string' && error.stack.length > 0) return error.stack;
	return undefined;
}
