import { FilterDangerousKeys } from './security-utils.js';
/**
 * Merges two objects deeply with security protections.
 *
 * **Merge behaviour:**
 * - Primitive values from `source` overwrite those in `target`.
 * - Arrays are concatenated (target array followed by source array).
 * - Plain objects are recursively merged.
 *
 * **Security Features:**
 * - Prevents prototype pollution by filtering dangerous keys (`__proto__`, `constructor`, `prototype`).
 * - Safely handles nested object merging.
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
	// Security: Filter out dangerous keys from source object
	const safeSource = FilterDangerousKeys(source as Record<string, unknown>);
	const output = { ...target };
	// Object.keys() returns only own enumerable properties — no further guard needed.
	for (const key of Object.keys(safeSource)) {
		const outputRecord = output as Record<string, unknown>;
		const targetValue = outputRecord[key];
		const sourceValue = safeSource[key];
		if (Array.isArray(targetValue) && Array.isArray(sourceValue)) {
			outputRecord[key] = [...targetValue, ...sourceValue];
		} else if (targetValue && typeof targetValue === 'object' && sourceValue && typeof sourceValue === 'object') {
			outputRecord[key] = ObjectMerge(targetValue as object, sourceValue as object);
		} else {
			outputRecord[key] = sourceValue;
		}
	}
	return output;
}
