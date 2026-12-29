import { ObjectUtilsError } from '../error/object-utils-error.js';
import { isPlainObject } from '../internal/is-plain-object.js';
import { FilterDangerousKeys } from './security-utils.js';
import type { TObjectTransformer } from './types.js';
function isObjectIdShaped(value: unknown): value is { toHexString?(): string; _bsontype?: string; toString(): string } {
	if (typeof value !== 'object' || value === null) return false;
	const candidate = value as Record<string, unknown>;
	if (typeof candidate['toHexString'] === 'function') return true;
	if (candidate['_bsontype'] !== 'ObjectId' || typeof candidate['toString'] !== 'function') return false;
	// Parsed data can have the field too: a plain object counts only if it brings its own conversion
	return !isPlainObject(value) || Object.prototype.hasOwnProperty.call(value, 'toString');
}

/**
 * Creates a deep clone of an object with security protections.
 *
 * **Security Features:**
 * - Prevents infinite recursion with circular reference detection.
 * - Filters out dangerous properties that could cause prototype pollution.
 * - Safely handles complex object structures.
 *
 * @template T - The type of the object to clone
 * @param obj - Object to clone
 * @returns Deep clone of the object
 * @throws {ObjectUtilsError} When `obj` contains circular references (`CIRCULAR_REFERENCE`).
 * @throws {ObjectUtilsError} When `obj` is a function, symbol, `Map`, `Set`, `WeakMap`, or a class instance (`UNSUPPORTED_TYPE`).
 * ObjectId-shaped values (with `toHexString()`, or `_bsontype: 'ObjectId'`) are cloned as their text.
 *
 * @example
 * ```typescript
 * const original = { a: 1, b: { c: 2 } };
 * const clone = ObjectClone(original);
 * clone.b.c = 99;
 * console.log(original.b.c); // 2  (original is not affected)
 * ```
 * @example
 * ```typescript
 * const nullProtoObj = Object.create(null);
 * nullProtoObj.x = 1;
 * const cloned = ObjectClone(nullProtoObj); // Works correctly even for null-prototype objects
 * ```
 */
export function ObjectClone<T>(obj: T): T {
	return _cloneInternal(obj, new WeakSet()) as T;
}
/**
 * Internal recursive clone implementation with circular reference tracking.
 *
 * @template T - The type of the object to clone
 * @param obj - Object to clone
 * @param visited - WeakSet tracking visited objects for circular reference detection
 * @returns Deep clone of the object
 */
function _cloneInternal(obj: unknown, visited: WeakSet<object>): unknown {
	if (obj === null || obj === undefined) {
		return obj;
	}
	// Only check for circular references in objects
	if (typeof obj === 'object' && obj !== null) {
		// Check for circular reference
		if (visited.has(obj)) {
			throw new ObjectUtilsError('ObjectClone: Circular reference detected, cannot clone object with circular references', {
				code: ObjectUtilsError.Code.CIRCULAR_REFERENCE,
			});
		}
		// Mark this object as visited
		visited.add(obj);
	}
	// PERFORMANCE NOTE: The backtrack pattern (visited.delete() after processing composite types)
	// uses delete/add operations on WeakSet for each Date, Array, and Object. For deeply nested
	// structures (100+ levels), this delete/add cost accumulates. Depth tracking would optimize
	// this, but the current implementation is correct for circular reference handling.
	// Handle Date
	if (obj instanceof Date) {
		const result = new Date(obj.getTime());
		// Remove from visited: the same value-type object appearing at two distinct
		// paths is not a circular reference; only a back-edge in the traversal graph is.
		// Without this removal, a second encounter of the same Date/Array/object instance
		// would be incorrectly flagged as circular.
		visited.delete(obj);
		return result;
	}
	// Handle Array
	if (Array.isArray(obj)) {
		const result: unknown[] = obj.map((item) => _cloneInternal(item, visited));
		// Remove from visited: the same value-type object appearing at two distinct
		// paths is not a circular reference; only a back-edge in the traversal graph is.
		// Without this removal, a second encounter of the same Date/Array/object instance
		// would be incorrectly flagged as circular.
		visited.delete(obj);
		return result;
	}
	// ObjectId-shaped values (database identifiers) are cloned as their text
	if (isObjectIdShaped(obj)) {
		const text = typeof obj.toHexString === 'function' ? obj.toHexString() : obj.toString();
		visited.delete(obj);
		return text;
	}

	// Handle plain objects only
	// Decided by the prototype: an own `constructor` property is a dropped key, not a type
	if (isPlainObject(obj)) {
		// Security: Filter out dangerous keys
		const safeObj: Record<string, unknown> = FilterDangerousKeys(obj as Record<string, unknown>);
		const copy: Record<string, unknown> = {};
		// Object.keys() returns only own enumerable properties — no further guard needed.
		for (const key of Object.keys(safeObj)) {
			copy[key] = _cloneInternal(safeObj[key], visited);
		}
		// Note: Symbol properties are intentionally not cloned. Symbols often represent
		// object identity or metadata that should not be duplicated across instances.
		// If symbol cloning is needed, use Object.getOwnPropertySymbols() manually.
		// Remove from visited: the same value-type object appearing at two distinct
		// paths is not a circular reference; only a back-edge in the traversal graph is.
		// Without this removal, a second encounter of the same Date/Array/object instance
		// would be incorrectly flagged as circular.
		visited.delete(obj);
		return copy;
	}
	// Return primitives unchanged (except symbols)
	if (typeof obj === 'string' || typeof obj === 'number' || typeof obj === 'boolean' || typeof obj === 'bigint') {
		return obj;
	}
	// Provide detailed error message for unsupported types
	const typeName = typeof obj === 'object' ? (Object.getPrototypeOf(obj)?.constructor?.name ?? 'Object') : typeof obj;
	throw new ObjectUtilsError(`ObjectClone: ${typeName} objects are not supported. Create a new ${typeName} instance manually.`, {
		code: ObjectUtilsError.Code.UNSUPPORTED_TYPE,
	});
}
/**
 * Transforms an object using a transformer function.
 * Applies the transformer to the entire object structure.
 *
 * @template TInput - The input object type
 * @template TOutput - The output object type
 * @param obj - The object to transform
 * @param transformer - A function that takes the input object and returns the transformed object
 * @returns The transformed object
 *
 * @example
 * ```typescript
 * const obj = { a: 1, b: 2, c: 3 };
 * const transformed = TransformObject(obj, (input) => ({ sum: input.a + input.b + input.c }));
 * // Result: { sum: 6 }
 *
 * // Type-safe transformation
 * interface User { id: number; name: string; age: number; }
 * const user: User = { id: 1, name: 'John', age: 30 };
 * const summary = TransformObject(user, (u) => ({ displayName: `${u.name} (${u.age})`, identifier: u.id }));
 * // Result: { displayName: 'John (30)', identifier: 1 }
 * ```
 */
export function TransformObject<TInput extends object, TOutput extends object>(
	obj: TInput,
	transformer: TObjectTransformer<TInput, TOutput>,
): TOutput {
	if (!obj || typeof obj !== 'object') {
		throw new ObjectUtilsError('TransformObject: Input must be a valid object', {
			code: ObjectUtilsError.Code.INVALID_INPUT,
		});
	}
	return transformer(obj);
}
