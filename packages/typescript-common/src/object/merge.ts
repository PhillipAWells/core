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
 * - Any other object in `source` (`Date`, `Map`, `Set`, class instance) is taken whole, without merging into it.
 * - A plain `source` merged onto a class instance gives a new object with the same prototype, made without
 *   running the constructor. Setters of the class run. A getter without a setter, or a read-only member, is
 *   replaced on the result by an own property holding the source value. Accessors that use private fields
 *   (`#name`) do not work on the result.
 * - Otherwise values of different kinds do not merge: the result is `source`.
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
	const state: IMerge = { merged: new Map(), copies: new Map() };
	if (Array.isArray(target) ? Array.isArray(source) : isPlainObject(target) && isPlainObject(source)) {
		return mergeObjects(target, source, state) as T;
	}
	if (isPlainObject(source) && isUserClassInstance(target)) return mergeInstance(target, source, state) as T;
	// Different kinds of value do not merge: the source is taken whole
	return withoutDangerousKeys(source, state.copies) as T;
}

// `merged` holds the results by source and target, so that cycles end.
interface IMerge {
	/** Results of the pairs already being merged, by source and target, to end cycles. */
	merged: Map<object, Map<object, unknown>>;
	/** Copies already made, by original. */
	copies: Map<object, unknown>;
}

/** Whether `value` is an instance of a class that is not built into the language or platform. */
function isUserClassInstance(value: unknown): value is object {
	if (Object.prototype.toString.call(value) !== '[object Object]' || isPlainObject(value)) return false;
	let prototype = Object.getPrototypeOf(value) as object | null;
	while (prototype !== null && Object.getPrototypeOf(prototype) !== null) {
		const own = Object.getOwnPropertyDescriptor(prototype, 'constructor')?.value as unknown;
		if (typeof own === 'function' && Function.prototype.toString.call(own).includes('[native code]')) return false;
		prototype = Object.getPrototypeOf(prototype) as object | null;
	}
	return true;
}

function isAssignable(target: object, key: string): boolean {
	for (let owner: object | null = target; owner !== null; owner = Object.getPrototypeOf(owner) as object | null) {
		const descriptor = Object.getOwnPropertyDescriptor(owner, key);
		if (descriptor) return 'value' in descriptor ? descriptor.writable === true : descriptor.set !== undefined;
	}
	return false;
}

function mergeInto(output: Record<string, unknown>, target: object, source: object, state: IMerge): void {
	for (const key of Object.keys(source)) {
		if (!IsPropertyKeySafe(key)) continue;
		const own = Object.getOwnPropertyDescriptor(target, key);
		const targetValue = own === undefined ? undefined : (target as Record<string, unknown>)[key];
		const sourceValue = (source as Record<string, unknown>)[key];
		const recurse = Array.isArray(targetValue) ? Array.isArray(sourceValue) : isPlainObject(targetValue) && isPlainObject(sourceValue);
		const value = recurse
			? mergeObjects(targetValue as object, sourceValue as object, state)
			: withoutDangerousKeys(sourceValue, state.copies);
		// Assignment runs the setters of a class. A new key is defined, so that it cannot reach the prototype,
		// and so is one that cannot be assigned: a getter without a setter, or a read-only value.
		if (isAssignable(output, key)) output[key] = value;
		else defineValue(output, key, value);
	}
}

/** Merges two arrays, or two plain objects. */
function mergeObjects(target: object, source: object, state: IMerge): unknown {
	if (Array.isArray(target)) {
		return [...(withoutDangerousKeys(target, state.copies) as unknown[]), ...(withoutDangerousKeys(source, state.copies) as unknown[])];
	}

	let byTarget = state.merged.get(source);
	if (byTarget === undefined) state.merged.set(source, (byTarget = new Map()));
	if (byTarget.has(target)) return byTarget.get(target);

	const output: Record<string, unknown> = {};
	byTarget.set(target, output);
	// A reference back to the target, in a part that is only copied, leads to the result
	if (!state.copies.has(target)) state.copies.set(target, output);

	for (const key of Reflect.ownKeys(target)) {
		if (typeof key === 'string' && !IsPropertyKeySafe(key)) continue;
		if (!Object.prototype.propertyIsEnumerable.call(target, key)) continue;
		const replaced = typeof key === 'string' && Object.prototype.propertyIsEnumerable.call(source, key);
		const value = (target as Record<PropertyKey, unknown>)[key];
		defineValue(output, key, replaced ? undefined : withoutDangerousKeys(value, state.copies));
	}
	mergeInto(output, target, source, state);
	return output;
}

/** Copies a class instance, keeping its prototype, and merges a plain object into the copy. */
function mergeInstance(target: object, source: object, state: IMerge): object {
	const output = Object.create(Object.getPrototypeOf(target) as object) as Record<string, unknown>;
	state.copies.set(target, output);
	for (const key of Reflect.ownKeys(target)) {
		if (typeof key === 'string' && !IsPropertyKeySafe(key)) continue;
		const descriptor = Object.getOwnPropertyDescriptor(target, key)!;
		if ('value' in descriptor) {
			descriptor.value = withoutDangerousKeys(descriptor.value, state.copies);
			descriptor.writable = true;
		}
		descriptor.configurable = true;
		Object.defineProperty(output, key, descriptor);
	}
	mergeInto(output, target, source, state);
	return output;
}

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
