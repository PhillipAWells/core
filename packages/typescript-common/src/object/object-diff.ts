import { defineValue } from '../internal/define-value.js';
import { ObjectEquals } from './equals.js';
/** Describes the differences between two objects at the top level. */
export interface IObjectDiffResult {
	/** Keys present in `objB` but not in `objA`. */
	added: Record<string, unknown>;
	/** Keys present in `objA` but not in `objB`. */
	removed: Record<string, unknown>;
	/** Keys present in both objects whose values differ. */
	changed: Record<
		string,
		{
			from: unknown;
			to: unknown;
		}
	>;
}

/**
 * Computes a shallow diff between two objects.
 *
 * Returns three groups:
 * - **added** — keys in `objB` that are absent from `objA`
 * - **removed** — keys in `objA` that are absent from `objB`
 * - **changed** — keys present in both whose values differ
 *   (compared via `ObjectEquals` for deep value equality)
 *
 * **Important**: Comparison is performed with deep equality (`ObjectEquals`),
 * which correctly handles nested objects regardless of key insertion order,
 * Dates, RegExps, and NaN. Functions, Symbols, and circular references are
 * not supported (see `ObjectEquals` for details).
 *
 * @param objA - The baseline object ("before")
 * @param objB - The comparison object ("after")
 * @returns {@link IObjectDiffResult}
 *
 * @example
 * ```typescript
 * ObjectDiff(
 *   { a: 1, b: 2, c: 3 },
 *   { b: 99, c: 3, d: 4 },
 * );
 * // {
 * //   added:   { d: 4 },
 * //   removed: { a: 1 },
 * //   changed: { b: { from: 2, to: 99 } },
 * // }
 * ```
 */
export function ObjectDiff(objA: Record<string, unknown>, objB: Record<string, unknown>): IObjectDiffResult {
	const result: IObjectDiffResult = { added: {}, removed: {}, changed: {} };
	// Combine keys from both objects efficiently
	const allKeys = new Set<string>();
	for (const key of Object.keys(objA)) {
		allKeys.add(key);
	}
	for (const key of Object.keys(objB)) {
		allKeys.add(key);
	}
	for (const key of allKeys) {
		const inA = Object.prototype.hasOwnProperty.call(objA, key);
		const inB = Object.prototype.hasOwnProperty.call(objB, key);
		if (inA && !inB) {
			defineValue(result.removed, key, objA[key]);
		} else if (!inA && inB) {
			defineValue(result.added, key, objB[key]);
		} else if (!ObjectEquals(objA[key], objB[key])) {
			defineValue(result.changed, key, { from: objA[key], to: objB[key] });
		}
	}
	return result;
}
