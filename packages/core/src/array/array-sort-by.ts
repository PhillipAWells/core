import type { TTransform } from './types.js';

/**
 * Returns a new array sorted by the value produced by `keyFn`, without mutating the original.
 *
 * @template T - The type of array elements
 * @param array - The array to sort
 * @param keyFn - Function that extracts the sort key from each element
 * @param direction - Sort direction: `'asc'` (default) or `'desc'`
 * @returns A sorted copy of the array. Returns `[]` if `array` is `null` or `undefined`.
 *
 * @example
 * ```typescript
 * ArraySortBy([{ name: 'Charlie' }, { name: 'Alice' }], (u) => u.name);
 * // [{ name: 'Alice' }, { name: 'Charlie' }]
 *
 * ArraySortBy([3, 1, 2], (n) => n, 'desc'); // [3, 2, 1]
 * ```
 */
export function ArraySortBy<T>(array: readonly T[], keyFn: TTransform<T, string | number>, direction: 'asc' | 'desc' = 'asc'): T[] {
	if (array === null || array === undefined) return [];
	// Each key is computed once. As with Array.prototype.sort, `undefined` items go last without a key
	const items = [...array];
	const defined = items.filter((item) => item !== undefined);
	if (defined.length < 2) return [...defined, ...items.filter((item) => item === undefined)];
	const keyed = defined.map((item) => [keyFn(item), item] as const);
	keyed.sort(([keyA], [keyB]) => {
		if (keyA < keyB) return direction === 'asc' ? -1 : 1;
		if (keyA > keyB) return direction === 'asc' ? 1 : -1;
		return 0;
	});
	return [...keyed.map(([, item]) => item), ...items.filter((item) => item === undefined)];
}
