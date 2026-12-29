import { ObjectUtilsError } from '../error/object-utils-error.js';
import { assertCount } from '../internal/assert-count.js';
import { defineValue } from '../internal/define-value.js';
import { IsPropertyKeySafe } from './security-utils.js';
/** Options for {@link ObjectFlatten}. */
export interface IObjectFlattenOptions {
	/** How many levels of nesting to open; deeper values are kept as they are. Default: no limit. */
	maxDepth?: number;
	/** What to do when two paths give the same key. Default: `'overwrite'` (the last one wins). */
	onCollision?: 'overwrite' | 'throw';
}

/**
 * Flattens a nested object into a single-level object, joining nested keys
 * with `separator` (default: `'.'`).
 *
 * Array values, `Date` instances, and `null` are treated as leaf values and
 * are not traversed.
 *
 * @param obj - The object to flatten
 * @param separator - The string used to join key segments (default: `'.'`)
 * @returns A new flat object with all nested keys joined by the separator
 *
 * @example
 * ```typescript
 * ObjectFlatten({ a: { b: { c: 1 }, d: 2 } });
 * // { 'a.b.c': 1, 'a.d': 2 }
 *
 * ObjectFlatten({ a: { b: 1 } }, '/');
 * // { 'a/b': 1 }
 * ```
 * Unsafe keys (see {@link IsPropertyKeySafe}) are left out.
 *
 * @throws {ObjectUtilsError} On circular input (`CIRCULAR_REFERENCE`)
 * @throws {ObjectUtilsError} On a collision when `onCollision` is `'throw'` (`KEY_COLLISION`)
 */
export function ObjectFlatten(
	obj: Record<string, unknown>,
	separator: string = '.',
	options: IObjectFlattenOptions = {},
): Record<string, unknown> {
	const maxDepth = options?.maxDepth ?? Infinity;
	assertCount(maxDepth, 'ObjectFlatten maxDepth');
	const result: Record<string, unknown> = {};
	// The objects being opened, to find cycles
	const ancestors = new Set<object>();
	const visit = (node: Record<string, unknown>, prefix: string, depth: number): void => {
		if (ancestors.has(node)) {
			throw new ObjectUtilsError('ObjectFlatten: Circular reference detected', { code: ObjectUtilsError.Code.CIRCULAR_REFERENCE });
		}
		ancestors.add(node);
		for (const key of Object.keys(node)) {
			if (!IsPropertyKeySafe(key)) continue;
			const value = node[key];
			const newKey = prefix ? `${prefix}${separator}${key}` : key;

			// Arrays and built-ins such as Date, Map, Set and RegExp are kept as values
			if (depth < maxDepth && value !== null && typeof value === 'object' && Object.prototype.toString.call(value) === '[object Object]') {
				visit(value as Record<string, unknown>, newKey, depth + 1);
				continue;
			}
			if (options?.onCollision === 'throw' && Object.prototype.hasOwnProperty.call(result, newKey)) {
				throw new ObjectUtilsError(`ObjectFlatten: key collision detected for "${newKey}"`, { code: ObjectUtilsError.Code.KEY_COLLISION });
			}
			defineValue(result, newKey, value);
		}
		ancestors.delete(node);
	};
	visit(obj, '', 0);
	return result;
}
