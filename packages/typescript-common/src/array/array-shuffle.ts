/**
 * Returns a shuffled copy of the array using the Fisher-Yates algorithm.
 *
 * @template T - The type of array elements
 * @param array - The array to shuffle
 * @param random - Optional custom RNG function (returns number between 0 and 1). Defaults to `Math.random`.
 * @returns A new shuffled array (original is not mutated). Returns `[]` if `array` is `null` or `undefined`.
 *
 * @remarks Uses `Math.random()` by default — not cryptographically secure. Do not use for
 * security-sensitive operations.
 *
 * @example
 * ```typescript
 * ArrayShuffle([1, 2, 3, 4, 5]); // e.g. [3, 1, 5, 2, 4]
 * ArrayShuffle([1, 2, 3], () => 0.5); // deterministic with custom RNG
 * ```
 */
export function ArrayShuffle<T>(array: T[], random?: () => number, mutate?: boolean): T[];
export function ArrayShuffle<T>(array: readonly T[], random?: () => number, mutate?: false): T[];
export function ArrayShuffle<T>(array: readonly T[], random?: () => number, mutate?: boolean): T[] {
	if (array === null || array === undefined) return [];
	const rng = random ?? Math.random;
	const result = mutate === true ? (array as T[]) : [...array];
	for (let i = result.length - 1; i > 0; i--) {
		// `random()` returning 1 must not reach past the end
		const j = Math.min(Math.floor(rng() * (i + 1)), i);
		const temp = result[i];
		result[i] = result[j];
		result[j] = temp;
	}
	return result;
}
