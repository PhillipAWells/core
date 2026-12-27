import { CreateCodedErrorClass } from './base-error.js';

/**
 * Enumeration of `object/` module error codes.
 *
 * - `CIRCULAR_REFERENCE` — A circular reference was detected while cloning, hashing or comparing an object
 * - `UNSUPPORTED_TYPE` — A value of an unsupported type (function, symbol, `RegExp`, `Map`, `Set`,
 *   `WeakMap`, `WeakSet`, or a class instance) was encountered by `ObjectClone`
 * - `INVALID_INPUT` — A supplied argument was not a valid object (`TransformObject`)
 * - `SERIALIZATION_FAILED` — `JSON.stringify` failed or produced `undefined` for a non-circular reason (`ObjectHash`)
 * - `KEY_COLLISION` — Flattening would overwrite an already-produced key and `onCollision: 'throw'` was requested
 */
export const OBJECT_UTILS_ERROR_CODES = {
	CIRCULAR_REFERENCE: 'CIRCULAR_REFERENCE',
	UNSUPPORTED_TYPE: 'UNSUPPORTED_TYPE',
	INVALID_INPUT: 'INVALID_INPUT',
	SERIALIZATION_FAILED: 'SERIALIZATION_FAILED',
	KEY_COLLISION: 'KEY_COLLISION',
} as const;

/**
 * Concrete `BaseError` subclass for all failures raised by this package's `object/` utilities
 * (`ObjectClone`, `ObjectEquals`, `TransformObject`, `ObjectHash`, `ObjectFlatten`).
 *
 * Every rejection these utilities raise (circular references, unsupported value types, invalid
 * input, serialization failures, flatten key collisions) throws this single class with a distinct
 * `Code`, rather than one subclass per failure mode. The default code is `UNSUPPORTED_TYPE`.
 *
 * Constructor parameters: `message` is the human-readable description of the failure; `options`
 * is an optional `ICodedErrorOptions` whose `code` should be one of {@link ObjectUtilsError.Code}
 * and whose `cause` chains the underlying error.
 *
 * @example
 * ```typescript
 * throw new ObjectUtilsError('ObjectClone: Circular reference detected, cannot clone object with circular references', {
 *   code: ObjectUtilsError.Code.CIRCULAR_REFERENCE
 * });
 * ```
 */
export class ObjectUtilsError extends CreateCodedErrorClass(OBJECT_UTILS_ERROR_CODES, OBJECT_UTILS_ERROR_CODES.UNSUPPORTED_TYPE) {}
