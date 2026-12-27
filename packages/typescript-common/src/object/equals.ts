import { isPlainObject } from '../internal/is-plain-object.js';

/**
 * Performs a deep comparison between two values to determine if they are equivalent.
 * Handles primitives, objects, arrays, dates, regular expressions, maps, sets, typed arrays,
 * array buffers and special values like NaN. Maps and sets are compared without regard to order.
 * Two different `WeakMap`, `WeakSet` or `Promise` instances are never equal, and neither are
 * instances of different classes. Errors are compared by name, message and cause, as well as
 * their enumerable properties. Cyclic structures are supported.
 *
 * @param a - First value to compare
 * @param b - Second value to compare
 * @returns True if the values are equivalent, false otherwise
 *
 * @example
 * ```typescript
 * // Primitive values
 * ObjectEquals(42, 42); // true
 * ObjectEquals('hello', 'hello'); // true
 * ObjectEquals(true, false); // false
 *
 * // Objects
 * ObjectEquals({ a: 1, b: 2 }, { a: 1, b: 2 }); // true
 * ObjectEquals({ a: 1, b: 2 }, { a: 1, b: 3 }); // false
 *
 * // Nested objects
 * const obj1 = { user: { name: 'John', age: 30 }, active: true };
 * const obj2 = { user: { name: 'John', age: 30 }, active: true };
 * ObjectEquals(obj1, obj2); // true
 *
 * // Arrays
 * ObjectEquals([1, 2, 3], [1, 2, 3]); // true
 * ObjectEquals([1, [2, 3]], [1, [2, 3]]); // true
 *
 * // Date objects
 * const date1 = new Date('2023-01-01');
 * const date2 = new Date('2023-01-01');
 * ObjectEquals(date1, date2); // true
 *
 * // Regular expressions
 * ObjectEquals(/abc/g, /abc/g); // true
 * ObjectEquals(/abc/g, /abc/i); // false
 *
 * // Maps and sets
 * ObjectEquals(new Set([1, 2]), new Set([2, 1])); // true
 * ObjectEquals(new Map([['a', 1]]), new Map([['a', 2]])); // false
 *
 * // Special cases
 * ObjectEquals(NaN, NaN); // true (unlike === comparison)
 * ObjectEquals(null, undefined); // false
 * ```
 */
export function ObjectEquals(a: unknown, b: unknown): boolean {
	return equals(a, b, { assumed: new Map(), trail: [] });
}

// Pairs already under comparison are assumed equal, which ends cycles. A failed
// trial match (in a Map or Set) takes back the assumptions that it added.
interface IComparison {
	assumed: Map<object, Set<object>>;
	trail: [object, object][];
}

function attempt(a: unknown, b: unknown, state: IComparison): boolean {
	const mark = state.trail.length;
	if (equals(a, b, state)) return true;
	for (const [left, right] of state.trail.splice(mark)) state.assumed.get(left)!.delete(right);
	return false;
}

function isSameClass(a: object, b: object): boolean {
	const prototypeA = Object.getPrototypeOf(a) as object | null;
	const prototypeB = Object.getPrototypeOf(b) as object | null;
	if (prototypeA === prototypeB || (isPlainObject(a) && isPlainObject(b))) return true;
	// Built-ins of another realm have their own prototypes.
	const name = builtInName(prototypeA);
	return name !== undefined && name === builtInName(prototypeB);
}

function builtInName(prototype: object | null): string | undefined {
	if (prototype === null || !Object.prototype.hasOwnProperty.call(prototype, 'constructor')) return undefined;
	const { constructor } = prototype;
	return Function.prototype.toString.call(constructor).includes('[native code]') ? constructor.name : undefined;
}

function equals(a: unknown, b: unknown, state: IComparison): boolean {
	// If the values are strictly equal, return true
	if (a === b) return true;
	// Handle NaN special case - NaN should equal NaN for assertion purposes
	if (typeof a === 'number' && typeof b === 'number' && isNaN(a) && isNaN(b)) {
		return true;
	}
	// Null/undefined guards — all subsequent branches assume non-null objects.
	if (a === null || b === null || a === undefined || b === undefined) return false;
	if (typeof a !== typeof b) return false;
	if (typeof a !== 'object') return false;
	const aObj = a as Record<PropertyKey, unknown>;
	const bObj = b as Record<PropertyKey, unknown>;
	// Values of different built-in kinds (Date, Map, Array, plain object, ...) are never equal
	if (Object.prototype.toString.call(a) !== Object.prototype.toString.call(b)) return false;
	if (!isSameClass(a as object, b as object)) return false;

	let partners = state.assumed.get(aObj);
	if (partners === undefined) state.assumed.set(aObj, (partners = new Set()));
	if (partners.has(bObj)) return true;
	partners.add(bObj);
	state.trail.push([aObj, bObj]);

	// Errors also carry name, message and cause, which are not enumerable
	if (a instanceof Error) {
		const other = b as Error & { errors?: unknown };
		const own = a as Error & { errors?: unknown };
		if (a.name !== other.name || a.message !== other.message) return false;
		if (!equals(a.cause, other.cause, state) || !equals(own.errors, other.errors, state)) return false;
	}
	// Handle Date objects (two invalid dates are equal, like NaN)
	if (a instanceof Date && b instanceof Date) {
		return Object.is(a.getTime(), b.getTime());
	}
	// Maps and Sets ignore insertion order
	if (a instanceof Map && b instanceof Map) {
		return a.size === b.size && entriesMatch(a, b, state);
	}
	if (a instanceof Set && b instanceof Set) {
		return a.size === b.size && itemsMatch(a, b, state);
	}
	// Binary data
	if (ArrayBuffer.isView(a) || a instanceof ArrayBuffer) {
		return elementsMatch(a, b as ArrayBufferView | ArrayBuffer);
	}
	// Boxed primitives
	if (a instanceof Number || a instanceof String || a instanceof Boolean) {
		return Object.is(a.valueOf(), (b as typeof a).valueOf());
	}
	// The contents of these cannot be inspected
	if (a instanceof BigInt || a instanceof Symbol) {
		return a.valueOf() === (b as typeof a).valueOf();
	}
	if (a instanceof WeakMap || a instanceof WeakSet || a instanceof Promise) return false;
	// Handle RegExp objects
	if (a instanceof RegExp && b instanceof RegExp) {
		return a.toString() === b.toString();
	}
	// Handle arrays
	if (Array.isArray(a) && Array.isArray(b)) {
		if (a.length !== b.length) return false;
		// Compare each element in the arrays
		for (let i = 0; i < a.length; i++) {
			if (!equals(a[i], b[i], state)) return false;
		}
		return true;
	}
	// Compare object properties
	const keysA = Object.keys(aObj);
	const keysB = Object.keys(bObj);
	if (keysA.length !== keysB.length) return false;
	// Also compare symbol properties
	const symbolsA = Object.getOwnPropertySymbols(aObj);
	const symbolsB = Object.getOwnPropertySymbols(bObj);
	if (symbolsA.length !== symbolsB.length) return false;
	for (const key of keysA) {
		if (!Object.prototype.hasOwnProperty.call(bObj, key)) return false;
		if (!equals(aObj[key], bObj[key], state)) return false;
	}
	const symbolsBSet = new Set(symbolsB);
	for (const symbol of symbolsA) {
		if (!symbolsBSet.has(symbol)) return false;
		if (!equals(aObj[symbol], bObj[symbol], state)) return false;
	}
	return true;
}

// Matching greedily is enough, because deep equality is transitive.
function itemsMatch(a: Set<unknown>, b: Set<unknown>, state: IComparison): boolean {
	const unmatched = new Set(b);
	return [...a].every((item) => {
		if (unmatched.delete(item)) return true;
		for (const candidate of unmatched) {
			if (attempt(item, candidate, state)) return unmatched.delete(candidate);
		}
		return false;
	});
}

function entriesMatch(a: Map<unknown, unknown>, b: Map<unknown, unknown>, state: IComparison): boolean {
	const unmatched = new Map(b);
	return [...a].every(([key, value]) => {
		if (unmatched.has(key) && attempt(value, unmatched.get(key), state)) return unmatched.delete(key);
		for (const [otherKey, otherValue] of unmatched) {
			if (attempt(key, otherKey, state) && attempt(value, otherValue, state)) return unmatched.delete(otherKey);
		}
		return false;
	});
}

function elementsMatch(a: ArrayBufferView | ArrayBuffer, b: ArrayBufferView | ArrayBuffer): boolean {
	// Typed arrays are compared by element; DataViews and ArrayBuffers by byte.
	const elements = (value: ArrayBufferView | ArrayBuffer): ArrayLike<number | bigint> => {
		if (value instanceof ArrayBuffer) return new Uint8Array(value);
		if (value instanceof DataView) return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
		return value as unknown as ArrayLike<number | bigint>;
	};
	const left = elements(a);
	const right = elements(b);
	if (left.length !== right.length) return false;
	for (let i = 0; i < left.length; i++) {
		// Like the rest of ObjectEquals: NaN equals NaN, and -0 equals 0.
		if (left[i] !== right[i] && !Object.is(left[i], right[i])) return false;
	}
	return true;
}
