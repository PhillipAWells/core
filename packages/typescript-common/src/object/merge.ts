import { defineValue } from '../internal/define-value.js';
import { isPlainObject } from '../internal/is-plain-object.js';
import { IsPropertyKeySafe } from './security-utils.js';
/**
 * Merges two objects deeply with security protections.
 *
 * **Merge behaviour:**
 * - Primitive values from `source` overwrite those in `target`.
 * - Arrays are concatenated (target array followed by source array).
 * - Plain objects are recursively merged.
 * - Any other object (`Date`, `Map`, `Set`, class instance) is taken whole from `source`, without merging into it.
 * - A `target` of that kind is not merged into either: the result is `source`.
 *
 * **Security Features:**
 * - Prevents prototype pollution by filtering dangerous keys (`__proto__`, `constructor`, `prototype`).
 * - Applies the filter at every depth: plain objects and arrays taken from `source` are copied without those keys.
 *
 * @template T - The type of the target object
 * @param target - Target object (base values)
 * @param source - Source object (values to merge in)
 * @returns A new merged object (neither `target` nor `source` is mutated)
 *
 * @example
 * ```typescript
 * ObjectMerge({ a: 1, b: { x: 1 } }, { b: { y: 2 }, c: 3 });
 * // { a: 1, b: { x: 1, y: 2 }, c: 3 }
 * ```
 */
export function ObjectMerge<T extends object = object>(target: T, source: Partial<T>): T {
	if (!target || typeof target !== 'object') return target;
	if (!source || typeof source !== 'object') return target;
	return mergeObjects(target, source, new Map()) as T;
}

// `merged` holds the results by source and target, so that cycles end.
function mergeObjects(target: object, source: object, merged: Map<object, Map<object, unknown>>): unknown {
	const copies = new Map<object, unknown>();
	if (Array.isArray(target) && Array.isArray(source))
		return [...(target as unknown[]), ...(withoutDangerousKeys(source, copies) as unknown[])];
	if (!isPlainObject(target)) return withoutDangerousKeys(source, copies);

	let byTarget = merged.get(source);
	if (byTarget === undefined) merged.set(source, (byTarget = new Map()));
	if (byTarget.has(target)) return byTarget.get(target);

	const output: Record<string, unknown> = { ...target };
	byTarget.set(target, output);
	// Object.keys() returns only own enumerable properties — no further guard needed.
	for (const key of Object.keys(source)) {
		// Security: Filter out dangerous keys from source object
		if (!IsPropertyKeySafe(key)) continue;
		const targetValue = output[key];
		const sourceValue = (source as Record<string, unknown>)[key];
		if (Array.isArray(targetValue) && Array.isArray(sourceValue)) {
			output[key] = mergeObjects(targetValue, sourceValue, merged);
		} else if (isPlainObject(targetValue) && isPlainObject(sourceValue)) {
			output[key] = mergeObjects(targetValue, sourceValue, merged);
		} else {
			output[key] = withoutDangerousKeys(sourceValue, copies);
		}
	}
	return output;
}

// Copies plain objects and arrays without their dangerous keys; other values are returned as they are.
function withoutDangerousKeys(value: unknown, copies: Map<object, unknown>): unknown {
	if (!Array.isArray(value) && !isPlainObject(value)) return value;
	const existing = copies.get(value);
	if (existing !== undefined) return existing;

	if (Array.isArray(value)) {
		const items: unknown[] = new Array(value.length);
		copies.set(value, items);
		value.forEach((item, index) => (items[index] = withoutDangerousKeys(item, copies)));
		return items;
	}

	const copy = Object.create(Object.getPrototypeOf(value) as object | null) as Record<PropertyKey, unknown>;
	copies.set(value, copy);
	for (const key of Reflect.ownKeys(value)) {
		if (typeof key === 'string' && !IsPropertyKeySafe(key)) continue;
		if (!Object.prototype.propertyIsEnumerable.call(value, key)) continue;
		defineValue(copy, key, withoutDangerousKeys((value as Record<PropertyKey, unknown>)[key], copies));
	}
	return copy;
}
