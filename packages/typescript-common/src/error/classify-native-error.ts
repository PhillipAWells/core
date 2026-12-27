import { GetErrorMessage } from './error-utils.js';

/**
 * A single pattern-matcher entry evaluated by {@link ClassifyNativeError}.
 *
 * @typeParam TCode - Type of the error code (typically a string literal union or enum value)
 */
export interface IClassifyNativeErrorMapping<TCode> {
	/** Predicate deciding whether this mapping applies to the caught error. */
	test: (err: unknown) => boolean;
	/** Code passed to `factory` when this mapping matches. Ignored when {@link rethrow} is set. */
	code: TCode;
	/**
	 * Optional override for the resulting error's message, replacing the default
	 * `GetErrorMessage(err)`-derived message for this mapping only. Accepts either a fixed string
	 * or a function of the original error (useful when the desired message needs context not
	 * derivable from `err` alone — e.g. a target path known only to the caller). Ignored when
	 * {@link rethrow} is set.
	 */
	message?: string | ((err: unknown) => string);
	/**
	 * When `true`, a match on this mapping rethrows `err` as-is — unwrapped, not passed through
	 * `factory` — instead of constructing a classified error. Models an explicit "pass this one
	 * through unmodified" entry (e.g. the last mapping in the list, matching anything not handled
	 * by an earlier entry), which is the identity-mapping equivalent of a hand-rolled
	 * `default: throw error;` fallback branch. `code`/`message` are ignored when this is set.
	 */
	rethrow?: boolean;
}

/**
 * Classifies a native/OS-level error against a list of pattern matchers and returns a custom error.
 *
 * Evaluates mappings in declaration order; the first matching test predicate wins. If no mapping
 * matches, falls back to using `defaultCode`. Passes the original error to `factory` as `cause`
 * when it is an `Error` instance; for any other thrown value `cause` is `undefined`.
 *
 * @typeParam TCode - Type of the error code (typically a string literal union or enum value)
 * @param err - The error to classify (typically from a catch block or rejection)
 * @param mappings - Array of pattern matchers; see {@link IClassifyNativeErrorMapping}
 * @param factory - Function to construct the result error; called with `(message, code, options)` where `options` is always `{ cause }` and `cause` is `undefined` unless `err` is an `Error`
 * @param defaultCode - Code to use if no mapping matches; its message is always `GetErrorMessage(err)`
 * @returns The result of calling `factory` with the determined code, the extracted (or overridden) error message, and the original error as cause. The error is returned, not thrown.
 * @throws `err` itself, unmodified, when the first matching mapping has `rethrow: true`. Errors thrown by a `test` predicate, a `message` function or `factory` also propagate.
 *
 * @example
 * ```typescript
 * import { CreateCodedErrorClass, ClassifyNativeError, GetErrorMessage } from '@pawells/typescript-common';
 *
 * // Create an error class
 * const FileError = CreateCodedErrorClass({
 *   NOT_FOUND: 'NOT_FOUND',
 *   PERMISSION_DENIED: 'PERMISSION_DENIED',
 *   UNKNOWN: 'UNKNOWN',
 * } as const);
 *
 * // Classify a native error
 * try {
 *   await fs.open('/nonexistent', 'r');
 * } catch (err) {
 *   const classified = ClassifyNativeError(
 *     err,
 *     [
 *       { test: (e) => 'code' in Object(e) && (e as any).code === 'ENOENT', code: FileError.Code.NOT_FOUND },
 *       { test: (e) => 'code' in Object(e) && (e as any).code === 'EACCES', code: FileError.Code.PERMISSION_DENIED },
 *     ],
 *     (msg, code, opts) => new FileError(msg, { code, cause: opts?.cause as Error | undefined }),
 *     FileError.Code.UNKNOWN
 *   );
 *   throw classified;
 * }
 * ```
 *
 * @example
 * ```typescript
 * // Per-mapping message override (using external context) and a rethrow-passthrough catch-all,
 * // modeling a hand-rolled `switch` with a custom message on one case and `default: throw error;`:
 * ClassifyNativeError(
 *   err,
 *   [
 *     { test: (e) => isPathNotContained(e), code: 'PATH_TRAVERSAL', message: () => `Path escapes workspace root: ${targetPath}` },
 *     { test: () => true, code: 'UNREACHABLE', rethrow: true }
 *   ],
 *   (msg, code, opts) => new ExecutorError(msg, { code, cause: opts?.cause }),
 *   'PATH_TRAVERSAL'
 * );
 * ```
 */
export function ClassifyNativeError<TCode>(
	err: unknown,
	mappings: readonly IClassifyNativeErrorMapping<TCode>[],
	factory: (message: string, code: TCode, options?: { cause?: unknown }) => Error,
	defaultCode: TCode,
): Error {
	const cause = err instanceof Error ? err : undefined;

	// Find the first mapping that matches
	for (const mapping of mappings) {
		if (!mapping.test(err)) continue;

		if (mapping.rethrow) {
			throw err;
		}

		const message = typeof mapping.message === 'function' ? mapping.message(err) : (mapping.message ?? GetErrorMessage(err));
		return factory(message, mapping.code, { cause });
	}

	// Fall back to default code
	return factory(GetErrorMessage(err), defaultCode, { cause });
}
