/**
 * Type guard that checks if the provided value is a non-null, non-array object.
 *
 * NOTE: Despite the `assert-` prefix, this file exports a type guard predicate (`IsObject`),
 * not an assertion function that throws. Type narrowing predicates are grouped here by
 * convention alongside related assertion functions (see `AssertObject` in the asserts module).
 *
 * Use this for type narrowing in conditionals. For runtime assertions that
 * throw on failure, use {@link AssertObject} from the asserts module.
 *
 * @param item - The value to check
 * @returns True if the value is an object (not null and not an array)
 *
 * @example
 * ```typescript
 * if (IsObject(value)) {
 *   // value is now typed as Record<string, any>
 *   console.log(value.someProperty);
 * }
 * ```
 */
export function IsObject(item: unknown): item is Record<string, unknown> {
	return item !== null && typeof item === 'object' && !Array.isArray(item);
}
