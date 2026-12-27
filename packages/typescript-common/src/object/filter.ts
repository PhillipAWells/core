import { defineValue } from '../internal/define-value.js';
import { ObjectEquals } from './equals.js';
import { IsPropertyKeySafe, IsPropertyPathSafe } from './security-utils.js';
import { ObjectGetPropertyByPath } from './property-paths.js';
import { StringEquals } from '../string/comparison.js';
import type { IObjectFilterOptions, TPropertyFilter } from './types.js';
/**
 * Type guard to safely identify a filter predicate function.
 *
 * @param v - The value to check
 * @returns True if the value is a function that can be used as a filter predicate
 */
/** Object and filter pairs on the current path. */
type TFilterPath = Map<object, Set<object>>;

function isFilterPredicate(v: unknown): v is (value: unknown) => boolean {
	return typeof v === 'function';
}
/**
 * Compares two values for ObjectFilter with support for predicates, case-insensitive strings,
 * and deep equality via ObjectEquals.
 *
 * @param objValue - The object value to compare
 * @param filterValue - The filter value to compare against
 * @param caseInsensitiveStrings - Whether to use case-insensitive string comparison
 * @param useDeepEqual - Whether to use deep equality for nested objects
 * @returns True if the values match according to filter comparison rules
 */
function compareValuesForFilter(
	objValue: unknown,
	filterValue: unknown,
	caseInsensitiveStrings = false,
	useDeepEqual = false,
	path: TFilterPath = new Map(),
): boolean {
	// Handle function as predicate
	if (isFilterPredicate(filterValue)) {
		return filterValue(objValue);
	}
	// Handle case-insensitive string comparison (filter-specific feature)
	if (caseInsensitiveStrings && typeof objValue === 'string' && typeof filterValue === 'string') {
		return StringEquals(objValue, filterValue, true);
	}
	// Special handling for NaN - ObjectEquals handles this, but strict equality doesn't
	if (typeof objValue === 'number' && typeof filterValue === 'number' && isNaN(objValue) && isNaN(filterValue)) {
		return true;
	}
	// Handle array cases: if objValue is an array, use array comparison logic
	if (Array.isArray(objValue)) {
		return objectHandleArrayComparison(objValue, filterValue, caseInsensitiveStrings, useDeepEqual, path);
	}
	// For deeply nested structures, check if filter is a subset of the object
	// Dates have no own properties: compare them by time, never as an object of criteria
	if (objValue instanceof Date || filterValue instanceof Date) {
		return ObjectEquals(objValue, filterValue);
	}

	if (
		typeof objValue === 'object' &&
		objValue !== null &&
		typeof filterValue === 'object' &&
		filterValue !== null &&
		!Array.isArray(filterValue)
	) {
		// A Date, Map, Set, etc. has no own keys, so as a "subset" it would match any object
		if (Object.prototype.toString.call(filterValue) !== '[object Object]') {
			return ObjectEquals(objValue, filterValue);
		}
		// A pair already being compared further up is taken to match, which ends cycles
		let seen = path.get(objValue);
		if (seen === undefined) path.set(objValue, (seen = new Set()));
		if (seen.has(filterValue)) return true;
		seen.add(filterValue);
		const matches = matchesFilter(objValue, filterValue as Record<string, unknown>, { useDeepEqual: true, caseInsensitiveStrings }, path);
		seen.delete(filterValue);
		return matches;
	}
	// Use deep equality if requested; otherwise use strict equality
	if (useDeepEqual) {
		return ObjectEquals(objValue, filterValue);
	}
	// Default: strict equality
	return objValue === filterValue;
}
/**
 * Handles array filtering logic with support for string inclusion and subset matching.
 * Uses compareValuesForFilter for consistent comparison logic.
 *
 * @param objValue - The array value from the object
 * @param filterValue - The filter value to match against
 * @param caseInsensitiveStrings - Whether to use case-insensitive string comparison
 * @param useDeepEqual - Whether to use deep equality for nested objects
 * @returns True if the filter matches the array value
 */
function objectHandleArrayComparison(
	objValue: unknown[],
	filterValue: unknown,
	caseInsensitiveStrings: boolean,
	useDeepEqual: boolean,
	path: TFilterPath,
): boolean {
	// If filterValue is a string, check if it exists in the array
	if (typeof filterValue === 'string') {
		if (caseInsensitiveStrings) {
			return objValue.some((item) => typeof item === 'string' && StringEquals(item, filterValue, true));
		}
		return objValue.includes(filterValue);
	}
	// If filterValue is also an array, check if it's a subset
	if (Array.isArray(filterValue)) {
		// PERFORMANCE: For arrays of primitives without deep equality or case-insensitive matching,
		// use a Set-based approach for O(n+m) performance instead of nested loops.
		if (!useDeepEqual && !caseInsensitiveStrings && filterValue.every((item) => typeof item !== 'object' || item === null)) {
			const objSet = new Set(objValue);
			return filterValue.every((item) => objSet.has(item));
		}
		// For object arrays or when deep equality is enabled, fall back to nested loop comparison
		// (reference equality for objects, deep equality if requested)
		return filterValue.every((item) =>
			objValue.some((objItem) => compareValuesForFilter(objItem, item, caseInsensitiveStrings, useDeepEqual, path)),
		);
	}
	// For non-string, non-array filter values, check direct inclusion
	return objValue.some((item) => compareValuesForFilter(item, filterValue, caseInsensitiveStrings, useDeepEqual, path));
}
/**
 * Filters an object based on a provided filter using flexible matching criteria.
 * Supports dot notation for nested properties, deep equality comparison, case-insensitive string matching,
 * and array inclusion/subset matching.
 *
 * @template T - The type of object being filtered
 * @param object - The object to filter
 * @param filter - The filter criteria to apply
 * @param options - Optional configuration for filtering behavior
 * @returns True if the object satisfies the filter, false otherwise
 *
 * @example
 * ```typescript
 * // Basic property matching
 * const user = { name: 'John', age: 30, active: true };
 * ObjectFilter(user, { name: 'John' }); // true
 * ObjectFilter(user, { age: 25 }); // false
 *
 * // Multiple properties (AND logic)
 * ObjectFilter(user, { name: 'John', active: true }); // true
 * ObjectFilter(user, { name: 'John', age: 25 }); // false
 *
 * // Dot notation for nested properties
 * const profile = {
 *   user: { name: 'John', details: { age: 30, city: 'NYC' } },
 *   meta: { created: '2023-01-01', active: true }
 * };
 * ObjectFilter(profile, { 'user.name': 'John' }); // true
 * ObjectFilter(profile, { 'user.details.city': 'NYC' }); // true
 * ObjectFilter(profile, { 'meta.active': true }); // true
 *
 * // Case-insensitive string matching
 * ObjectFilter(user, { name: 'john' }, { caseInsensitiveStrings: true }); // true
 * ObjectFilter(user, { name: 'JOHN' }, { caseInsensitiveStrings: true }); // true
 *
 * // Array matching - inclusion check
 * const post = { tags: ['javascript', 'typescript', 'node'], category: 'tech' };
 * ObjectFilter(post, { tags: 'javascript' }); // true (string in array)
 * ObjectFilter(post, { tags: 'python' }); // false
 *
 * // Array subset matching
 * ObjectFilter(post, { tags: ['javascript', 'typescript'] }); // true (subset)
 * ObjectFilter(post, { tags: ['javascript', 'python'] }); // false (not subset)
 *
 * // Deep equality for nested objects
 * const order = {
 *   items: [{ id: 1, name: 'Book' }, { id: 2, name: 'Pen' }],
 *   shipping: { address: { city: 'NYC', zip: '10001' } }
 * };
 * ObjectFilter(order,
 *   { shipping: { address: { city: 'NYC' } } },
 *   { useDeepEqual: true }
 * ); // true (partial match with deep equality)
 *
 * // Path validation (security)
 * ObjectFilter(profile, { '../malicious': 'value' }, { validatePaths: true }); // false
 * ObjectFilter(profile, { 'user..name': 'John' }, { validatePaths: true }); // false
 *
 * // Predicate functions as filter values
 * const user = { name: 'John', age: 30, role: 'admin' };
 * ObjectFilter(user, { age: (v) => v > 18 }); // true
 * ObjectFilter(user, { role: (v) => v === 'admin', age: (v) => v > 25 }); // true
 * ObjectFilter(user, { age: (v) => v < 18 }); // false
 * ```
 */
export function ObjectFilter<T>(object: T, filter: Record<string, unknown>, options: IObjectFilterOptions = {}): boolean {
	return matchesFilter(object, filter, options, new Map());
}

function matchesFilter(object: unknown, filter: Record<string, unknown>, options: IObjectFilterOptions, path: TFilterPath): boolean {
	// Default options
	const { useDeepEqual = false, caseInsensitiveStrings = false, validatePaths = false } = options;
	for (const key of Object.keys(filter)) {
		// Handle dot notation paths
		if (key.includes('.')) {
			if (validatePaths && !IsPropertyPathSafe(key)) {
				return false;
			}
			const objValue = ObjectGetPropertyByPath(object, key);
			if (objValue === undefined) {
				return false;
			}
			// Compare the values using the consolidated function
			const filterValue = filter[key];
			if (!compareValuesForFilter(objValue, filterValue, caseInsensitiveStrings, useDeepEqual, path)) {
				return false;
			}
		} else {
			// Direct property comparison
			const objValue: unknown = (object as Record<string, unknown>)[key];
			const filterValue = filter[key];
			if (!IsPropertyKeySafe(key) || !Object.prototype.hasOwnProperty.call(object, key)) {
				return false;
			}
			if (!compareValuesForFilter(objValue, filterValue, caseInsensitiveStrings, useDeepEqual, path)) {
				return false;
			}
		}
	}
	return true;
}
/**
 * Filters an object's properties using a predicate function.
 * Creates a new object containing only the properties for which the predicate returns true.
 *
 * @template T - The type of the source object
 * @param obj - The object to filter
 * @param predicate - A function that takes a property key and value, returning true to include the property
 * @returns A new object with only the filtered properties
 *
 * @example
 * ```typescript
 * const obj = { a: 1, b: 2, c: 3, d: 4 };
 * const filtered = FilterObject(obj, (key, value) => value > 2);
 * // Result: { c: 3, d: 4 }
 *
 * // Type-safe filtering
 * interface User { id: number; name: string; age: number; }
 * const user: User = { id: 1, name: 'John', age: 30 };
 * const publicData = FilterObject(user, (key, value) => key !== 'age');
 * // Result: { id: 1, name: 'John' }
 * ```
 */
export function FilterObject<T extends object>(obj: T, predicate: TPropertyFilter<T>): Partial<T> {
	if (!obj || typeof obj !== 'object') {
		return {};
	}
	const result: Partial<T> = {};
	for (const key in obj) {
		if (Object.prototype.hasOwnProperty.call(obj, key)) {
			const value = obj[key];
			if (predicate(key, value)) {
				defineValue(result, key, value);
			}
		}
	}
	return result;
}
