/**
 * Factory function to create a Validate* type guard from an Assert* function.
 *
 * Converts an assertion function (which throws on invalid input) into a boolean
 * type guard predicate that returns true for valid input and false otherwise.
 * This pattern allows for type-safe conditional logic without exception handling,
 * and lets any package with a throwing `Assert*` guard derive its non-throwing
 * `Validate*` counterpart without hand-copying the try/catch wrapper — the exact
 * boilerplate otherwise duplicated per validated value.
 *
 * @typeParam T - The type being validated
 * @param assert - The assertion function to wrap (throws if validation fails)
 * @returns A type guard function that returns true if valid, false otherwise
 *
 * @example
 * ```typescript
 * // Create a type guard for HTTP error metadata
 * const ValidateHTTPErrorMetadata = MakeValidate(AssertHTTPErrorMetadata);
 *
 * // Use the guard in conditional logic
 * if (ValidateHTTPErrorMetadata(metadata)) {
 *   console.log('Valid metadata');
 * }
 * ```
 */
export function MakeValidate<T>(assert: (value: unknown) => asserts value is T): (value: unknown) => value is T {
	return (value: unknown): value is T => {
		try {
			assert(value);
			return true;
		} catch {
			return false;
		}
	};
}
