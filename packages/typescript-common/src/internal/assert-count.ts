/**
 * Rejects sizes and counts that are negative, fractional or `NaN`.
 * `Infinity` is accepted as "no limit".
 *
 * @throws {Error} If `value` is not a non-negative integer or `Infinity`
 */
export function assertCount(value: number, name: string): void {
	if (value === Infinity || (Number.isInteger(value) && value >= 0)) return;
	throw new Error(`${name} must be a non-negative integer, received ${String(value)}`);
}

/**
 * Rejects counts that are not a whole number of at least 1.
 *
 * @throws {Error} If `value` is not a positive integer
 */
export function assertPositiveCount(value: number, name: string): void {
	if (Number.isInteger(value) && value >= 1) return;
	throw new Error(`${name} must be a positive integer, received ${String(value)}`);
}
