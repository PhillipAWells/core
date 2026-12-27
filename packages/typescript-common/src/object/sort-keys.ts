import { defineValue } from '../internal/define-value.js';
/** Options for {@link ObjectSortKeys}. */
export interface IObjectSortKeysOptions {
	/** Sort keys that start with a number by that number, ahead of the other keys. */
	numeric?: boolean;
}

function compareText(a: string, b: string): number {
	if (a < b) return -1;
	if (a > b) return 1;
	return 0;
}

function compareNumeric(a: string, b: string): number {
	const numberA = Number.parseFloat(a);
	const numberB = Number.parseFloat(b);
	const isNumberA = Number.isFinite(numberA);
	const isNumberB = Number.isFinite(numberB);
	if (isNumberA !== isNumberB) return isNumberA ? -1 : 1;
	if (isNumberA && numberA !== numberB) return numberA - numberB;
	return compareText(a, b);
}

/**
 * Sorts the enumerable keys of an object in ascending order.
 *
 * @remarks
 * - Sorts only enumerable keys; non-enumerable properties are preserved in-place
 * - Symbol keys are not sorted (enumerable symbols appear in creation order)
 * - Returns a new object with sorted enumerable keys and all non-enumerable properties
 *
 * @param object - The object to sort
 * @returns A new object with sorted enumerable keys
 * @example
 * const obj = { z: 1, a: 2, m: 3 };
 * ObjectSortKeys(obj); // { a: 2, m: 3, z: 1 }
 */
export function ObjectSortKeys<T extends Record<string, unknown>>(object: T, options: IObjectSortKeysOptions = {}): T {
	if (!object || typeof object !== 'object' || Array.isArray(object)) {
		return object;
	}
	// Single-pass collection: get all property names and classify them by enumerability
	const allKeys = Object.getOwnPropertyNames(object);
	const enumerableKeys: string[] = [];
	const nonEnumerableDescriptors: [string, PropertyDescriptor][] = [];
	for (const key of allKeys) {
		const descriptor = Object.getOwnPropertyDescriptor(object, key);
		if (descriptor?.enumerable) {
			enumerableKeys.push(key);
		} else if (descriptor) {
			nonEnumerableDescriptors.push([key, descriptor]);
		}
	}
	// Sort enumerable keys and build result with them
	const sorted = enumerableKeys.sort(options?.numeric ? compareNumeric : compareText).reduce(
		(entry, key) => {
			defineValue(entry, key, object[key]);
			return entry;
		},
		{} as Record<string, unknown>,
	);
	// Restore non-enumerable properties with their original descriptors
	for (const [key, descriptor] of nonEnumerableDescriptors) {
		Object.defineProperty(sorted, key, descriptor);
	}
	for (const symbol of Object.getOwnPropertySymbols(object)) {
		Object.defineProperty(sorted, symbol, Object.getOwnPropertyDescriptor(object, symbol)!);
	}

	return sorted as T;
}
