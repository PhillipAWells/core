/**
 * Generates an array of numbers from `start` to `end` (exclusive) with an optional `step`.
 *
 * @param start - The first value in the range
 * @param end - The value to stop before (exclusive)
 * @param step - Increment between values (default: `1`; use negative for descending ranges)
 * @returns Array of numbers. Returns `[]` if `step` is 0, or if the range is invalid (e.g., `start >= end` with positive `step`).
 * @throws {Error} If an argument is `NaN` or the range would be infinite
 *
 * @example
 * ```typescript
 * ArrayRange(0, 5);        // [0, 1, 2, 3, 4]
 * ArrayRange(0, 10, 2);    // [0, 2, 4, 6, 8]
 * ArrayRange(5, 0, -1);    // [5, 4, 3, 2, 1]
 * ArrayRange(0, 1, 0.5);   // [0, 0.5]
 * ```
 */
export function ArrayRange(start: number, end: number, step: number = 1): number[] {
	if (Number.isNaN(start) || Number.isNaN(end) || Number.isNaN(step)) {
		throw new Error(`ArrayRange arguments must be numbers, received ${String(start)}, ${String(end)}, ${String(step)}`);
	}
	if (step === Infinity || step === -Infinity) {
		throw new Error('ArrayRange step must be finite');
	}
	if (step === 0) return [];
	if (step > 0 && start >= end) return [];
	if (step < 0 && start <= end) return [];
	const result: number[] = [];
	// Use mathematical iteration count to avoid floating-point accumulation errors.
	// The quotient is rounded up (the last value may be a partial step short of `end`),
	// unless it is only floating-point noise away from a whole number.
	const quotient = (end - start) / step;
	const nearest = Math.round(quotient);
	const noise = 4 * Number.EPSILON * (Math.max(Math.abs(start), Math.abs(end)) / Math.abs(step) + quotient);
	const iterations = Math.abs(quotient - nearest) <= noise ? nearest : Math.ceil(quotient);
	if (iterations === Infinity) throw new Error('ArrayRange cannot generate an infinite range');
	for (let i = 0; i < iterations; i++) {
		result.push(start + i * step);
	}
	return result;
}
