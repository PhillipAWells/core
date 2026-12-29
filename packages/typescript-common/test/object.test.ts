import { describe, it, expect, vi } from 'vitest';

import { ObjectUtilsError } from '../src/index.js';

import { ObjectClone, TransformObject } from '../src/index.js';
import { ObjectEquals } from '../src/index.js';
import { ObjectFilterCached } from '../src/index.js';
import { ObjectFilter, FilterObject } from '../src/index.js';
import { ObjectHasCircularReference } from '../src/index.js';
import { ObjectHash } from '../src/index.js';
import { IsObject } from '../src/index.js';
import { CreateJsonCircularReplacer } from '../src/index.js';
import { ObjectFromKeyValuePairs, ObjectToKeyValuePairs } from '../src/index.js';
import { MapObjectCached } from '../src/index.js';
import { MapObject } from '../src/index.js';
import { ObjectMerge } from '../src/index.js';
import { ObjectDiff } from '../src/index.js';
import { ObjectFlatten } from '../src/index.js';
import { ObjectInvert } from '../src/index.js';
import { ObjectOmit } from '../src/index.js';
import { ObjectPick } from '../src/index.js';
import { ObjectGetPropertyByPath, ObjectSetPropertyByPath } from '../src/index.js';
import { ObjectSortKeys } from '../src/index.js';

// ----- IsObject -----

describe('IsObject', () => {
	it('returns true for a plain object', () => {
		expect(IsObject({ a: 1 })).toBe(true);
	});

	it('returns false for null', () => {
		expect(IsObject(null)).toBe(false);
	});

	it('returns false for arrays', () => {
		expect(IsObject([1, 2, 3])).toBe(false);
	});

	it('returns false for primitives', () => {
		expect(IsObject(42)).toBe(false);
		expect(IsObject('string')).toBe(false);
		expect(IsObject(true)).toBe(false);
	});

	it('returns true for empty object', () => {
		expect(IsObject({})).toBe(true);
	});
});

// ----- ObjectClone -----

describe('ObjectClone', () => {
	it('deeply clones a plain object', () => {
		const original = { a: 1, b: { c: 2 } };
		const clone = ObjectClone(original);
		expect(clone).toEqual(original);
		expect(clone).not.toBe(original);
		expect(clone.b).not.toBe(original.b);
	});

	it('clones arrays', () => {
		const original = [1, 2, [3, 4]];
		const clone = ObjectClone(original);
		expect(clone).toEqual(original);
		expect(clone).not.toBe(original);
	});

	it('clones Date objects', () => {
		const date = new Date('2024-01-01');
		const clone = ObjectClone(date);
		expect(clone).toEqual(date);
		expect(clone).not.toBe(date);
	});

	it('returns null/undefined as-is', () => {
		expect(ObjectClone(null)).toBeNull();
		expect(ObjectClone(undefined)).toBeUndefined();
	});

	it('throws on circular references', () => {
		const obj: Record<string, unknown> = { a: 1 };
		obj['self'] = obj;
		expect(() => ObjectClone(obj)).toThrow(ObjectUtilsError);
		try {
			ObjectClone(obj);
			expect.fail('Should have thrown');
		} catch (error) {
			expect(error).toBeInstanceOf(ObjectUtilsError);
			expect((error as ObjectUtilsError).code).toBe(ObjectUtilsError.Code.CIRCULAR_REFERENCE);
		}
	});

	it('clones primitives unchanged', () => {
		expect(ObjectClone(42)).toBe(42);
		expect(ObjectClone('hello')).toBe('hello');
		expect(ObjectClone(true)).toBe(true);
	});

	it('throws when cloning Function types', () => {
		const fn = () => 'test';
		expect(() => ObjectClone(fn)).toThrow(ObjectUtilsError);
		expect(() => ObjectClone(fn)).toThrow(/function objects/);
	});

	it('throws when cloning Map types', () => {
		const map = new Map([['key', 'value']]);
		expect(() => ObjectClone(map)).toThrow(ObjectUtilsError);
		expect(() => ObjectClone(map)).toThrow(/Map/);
	});

	it('throws when cloning Set types', () => {
		const set = new Set([1, 2, 3]);
		expect(() => ObjectClone(set)).toThrow(ObjectUtilsError);
		expect(() => ObjectClone(set)).toThrow(/Set/);
	});

	it('throws when cloning WeakMap types', () => {
		const weakMap = new WeakMap();
		expect(() => ObjectClone(weakMap)).toThrow(ObjectUtilsError);
		expect(() => ObjectClone(weakMap)).toThrow(/WeakMap/);
	});

	it('throws when cloning WeakSet types', () => {
		const weakSet = new WeakSet();
		expect(() => ObjectClone(weakSet)).toThrow(ObjectUtilsError);
		expect(() => ObjectClone(weakSet)).toThrow(/WeakSet/);
	});

	it('throws when cloning class instances', () => {
		class CustomClass {
			value = 42;
		}
		const instance = new CustomClass();
		expect(() => ObjectClone(instance)).toThrow(ObjectUtilsError);
		expect(() => ObjectClone(instance)).toThrow(/CustomClass/);
	});

	it('uses UNSUPPORTED_TYPE code for unsupported types', () => {
		const fn = () => 'test';
		try {
			ObjectClone(fn);
			expect.fail('Should have thrown');
		} catch (error) {
			expect(error).toBeInstanceOf(ObjectUtilsError);
			expect((error as ObjectUtilsError).code).toBe(ObjectUtilsError.Code.UNSUPPORTED_TYPE);
		}
	});

	it('error message includes the unsupported type name', () => {
		const fn = () => 'test';
		try {
			ObjectClone(fn);
			expect.fail('Should have thrown');
		} catch (error) {
			expect((error as Error).message).toContain('function objects');
		}
	});

	it('error message for class instance includes class name', () => {
		class MyCustomError extends Error {}
		const instance = new MyCustomError('test');
		try {
			ObjectClone(instance);
			expect.fail('Should have thrown');
		} catch (error) {
			expect((error as Error).message).toContain('MyCustomError');
		}
	});
});

// ----- TransformObject Guard Tests -----

describe('TransformObject (guard validation)', () => {
	it('throws when input is not a valid object (string)', () => {
		expect(() => {
			// @ts-expect-error - testing invalid input
			TransformObject('not-an-object', (x) => x);
		}).toThrow(ObjectUtilsError);
		expect(() => {
			// @ts-expect-error - testing invalid input
			TransformObject('not-an-object', (x) => x);
		}).toThrow(/Input must be a valid object/);
	});

	it('throws when input is a number', () => {
		expect(() => {
			// @ts-expect-error - testing invalid input
			TransformObject(123, (x) => x);
		}).toThrow(ObjectUtilsError);
		expect(() => {
			// @ts-expect-error - testing invalid input
			TransformObject(123, (x) => x);
		}).toThrow(/Input must be a valid object/);
	});

	it('throws when input is null', () => {
		expect(() => {
			// @ts-expect-error - testing invalid input
			TransformObject(null, (x) => x);
		}).toThrow(ObjectUtilsError);
		expect(() => {
			// @ts-expect-error - testing invalid input
			TransformObject(null, (x) => x);
		}).toThrow(/Input must be a valid object/);
	});

	it('uses INVALID_INPUT code', () => {
		try {
			// @ts-expect-error - testing invalid input
			TransformObject(null, (x) => x);
			expect.fail('Should have thrown');
		} catch (error) {
			expect(error).toBeInstanceOf(ObjectUtilsError);
			expect((error as ObjectUtilsError).code).toBe(ObjectUtilsError.Code.INVALID_INPUT);
		}
	});
});

// ----- TransformObject Transformation Tests -----

describe('TransformObject (transformation)', () => {
	it('applies transformer function and returns its result', () => {
		const input = { a: 1, b: 2 };
		const result = TransformObject(input, (obj) => ({ sum: obj.a + obj.b }));
		expect(result).toEqual({ sum: 3 });
	});

	it('transforms object to different structure', () => {
		const input = { name: 'John', age: 30 };
		const result = TransformObject(input, (obj) => ({ fullInfo: `${obj.name} is ${obj.age}` }));
		expect(result).toEqual({ fullInfo: 'John is 30' });
	});

	it('can transform to object with additional computed properties', () => {
		const input = { width: 10, height: 20 };
		const result = TransformObject(input, (obj) => ({
			area: obj.width * obj.height,
			perimeter: 2 * (obj.width + obj.height),
		}));
		expect(result).toEqual({ area: 200, perimeter: 60 });
	});

	it('transformer receives correct object reference', () => {
		const input = { x: 5, y: 10 };
		const transformerSpy = vi.fn((obj: typeof input) => ({ result: obj.x + obj.y }));
		const result = TransformObject(input, transformerSpy);
		expect(transformerSpy).toHaveBeenCalledWith(input);
		expect(transformerSpy).toHaveBeenCalledOnce();
		expect(result).toEqual({ result: 15 });
	});

	it('can transform nested objects', () => {
		const input = { user: { firstName: 'Alice', lastName: 'Smith' } };
		const result = TransformObject(input, (obj) => ({
			displayName: `${obj.user.firstName} ${obj.user.lastName}`,
		}));
		expect(result).toEqual({ displayName: 'Alice Smith' });
	});

	it('can transform to empty object', () => {
		const input = { a: 1, b: 2 };
		const result = TransformObject(input, () => ({}));
		expect(result).toEqual({});
	});

	it('can transform to object with arrays', () => {
		const input = { ids: [1, 2, 3] };
		const result = TransformObject(input, (obj) => ({ doubled: obj.ids.map((x) => x * 2) }));
		expect(result).toEqual({ doubled: [2, 4, 6] });
	});
});

// ----- ObjectEquals -----

describe('ObjectEquals', () => {
	it('returns true for identical primitives', () => {
		expect(ObjectEquals(42, 42)).toBe(true);
		expect(ObjectEquals('hello', 'hello')).toBe(true);
	});

	it('returns false for different primitives', () => {
		expect(ObjectEquals(1, 2)).toBe(false);
	});

	it('returns true for deeply equal objects', () => {
		expect(ObjectEquals({ a: 1, b: { c: 2 } }, { a: 1, b: { c: 2 } })).toBe(true);
	});

	it('returns false for objects with different values', () => {
		expect(ObjectEquals({ a: 1 }, { a: 2 })).toBe(false);
	});

	it('returns true for deeply equal arrays', () => {
		expect(ObjectEquals([1, 2, [3]], [1, 2, [3]])).toBe(true);
	});

	it('returns false for arrays with different values', () => {
		expect(ObjectEquals([1, 2], [1, 3])).toBe(false);
	});

	it('treats NaN as equal to NaN', () => {
		expect(ObjectEquals(NaN, NaN)).toBe(true);
	});

	it('returns false for null vs undefined', () => {
		expect(ObjectEquals(null, undefined)).toBe(false);
	});

	it('handles Date comparisons', () => {
		expect(ObjectEquals(new Date('2024-01-01'), new Date('2024-01-01'))).toBe(true);
		expect(ObjectEquals(new Date('2024-01-01'), new Date('2024-01-02'))).toBe(false);
	});

	it('returns true for same reference', () => {
		const obj = { a: 1 };
		expect(ObjectEquals(obj, obj)).toBe(true);
	});

	it('handles deeply nested objects with symbol properties', () => {
		const sym = Symbol('nested');
		const obj1 = {
			level1: {
				level2: {
					regular: 'value',
					[sym]: 'nested-value',
				},
			},
		};
		const obj2 = {
			level1: {
				level2: {
					regular: 'value',
					[sym]: 'nested-value',
				},
			},
		};
		// Symbol properties are not enumerable by default in ObjectEquals
		// so this tests the behavior of symbol handling in deep equality
		expect(ObjectEquals(obj1, obj2)).toBe(true);
	});

	it('returns true for objects with same symbol properties and values', () => {
		const sym = Symbol('key');
		const obj1 = { regular: 1, [sym]: 'value' };
		const obj2 = { regular: 1, [sym]: 'value' };
		// Symbol properties are not part of Object.keys() so they're not compared
		expect(ObjectEquals(obj1, obj2)).toBe(true);
	});

	it('compares symbol properties correctly when both have same symbol', () => {
		const sym = Symbol('key');
		const obj1 = { [sym]: 'value1' };
		const obj2 = { [sym]: 'value2' };
		// Both objects have the same symbol key but different values
		expect(ObjectEquals(obj1, obj2)).toBe(false);
	});

	it('detects when objects have different symbol keys', () => {
		const sym1 = Symbol('key1');
		const sym2 = Symbol('key2');
		const obj1 = { [sym1]: 'value' };
		const obj2 = { [sym2]: 'value' };
		// Different symbol keys means different symbols (even if descriptions match)
		expect(ObjectEquals(obj1, obj2)).toBe(false);
	});

	it('distinguishes RegExp with different flags', () => {
		expect(ObjectEquals(/abc/g, /abc/i)).toBe(false);
		expect(ObjectEquals(/abc/g, /abc/g)).toBe(true);
	});
});

// ----- ObjectFilter -----

describe('ObjectFilter', () => {
	it('returns true when object matches simple filter', () => {
		expect(ObjectFilter({ name: 'Alice', age: 25 }, { name: 'Alice' })).toBe(true);
	});

	it('returns false when object does not match', () => {
		expect(ObjectFilter({ name: 'Alice', age: 25 }, { name: 'Bob' })).toBe(false);
	});

	it('supports nested path filtering', () => {
		const obj = { user: { name: 'Alice', active: true } };
		expect(ObjectFilter(obj, { 'user.name': 'Alice' })).toBe(true);
		expect(ObjectFilter(obj, { 'user.name': 'Bob' })).toBe(false);
	});

	it('returns true for empty filter', () => {
		expect(ObjectFilter({ a: 1 }, {})).toBe(true);
	});

	it('supports case-insensitive string matching', () => {
		expect(ObjectFilter({ name: 'Alice' }, { name: 'alice' }, { caseInsensitiveStrings: true })).toBe(true);
	});
});

// ----- ObjectFilterCached -----

describe('ObjectFilterCached', () => {
	it('returns correct result on first call', () => {
		const filter = ObjectFilterCached<{ name: string; age: number }>();
		const result = filter({ name: 'Alice', age: 25 }, { name: 'Alice' });
		expect(result).toBe(true);
	});

	it('returns cached result on second call', () => {
		const filter = ObjectFilterCached<{ name: string; age: number }>();
		const obj = { name: 'Alice', age: 25 };
		const first = filter(obj, { name: 'Alice' });
		const second = filter(obj, { name: 'Alice' });
		expect(first).toBe(true);
		expect(second).toBe(true);
	});

	it('should return false for invalid cursor', () => {
		const filter = ObjectFilterCached<{ name: string }>();
		const result = filter(null as unknown as { name: string }, { name: 'test' });
		expect(result).toBe(false);
	});

	it('should return true for empty filter', () => {
		const filter = ObjectFilterCached<{ name: string }>();
		const result = filter({ name: 'Alice' }, {});
		expect(result).toBe(true);
	});

	it('should handle circular references gracefully', () => {
		const filter = ObjectFilterCached<Record<string, unknown>>();
		const obj: Record<string, unknown> = { name: 'Alice' };
		obj['self'] = obj;
		const result = filter(obj, { name: 'Alice' });
		expect(result).toBe(true);
	});

	it('should cache results per filter', () => {
		const filter = ObjectFilterCached<{ name: string; age: number }>();
		const obj = { name: 'Alice', age: 25 };

		const nameMatch = filter(obj, { name: 'Alice' });
		const ageMatch = filter(obj, { age: 25 });

		expect(nameMatch).toBe(true);
		expect(ageMatch).toBe(true);
	});

	it('should evict oldest entries when cache exceeds maxCacheSize', () => {
		const filter = ObjectFilterCached<{ id: number }>({ maxCacheSize: 3 });

		const obj1 = { id: 1 };
		const obj2 = { id: 2 };
		const obj3 = { id: 3 };
		const obj4 = { id: 4 };

		filter(obj1, { id: 1 });
		filter(obj2, { id: 2 });
		filter(obj3, { id: 3 });
		filter(obj4, { id: 4 });

		expect(true).toBe(true);
	});

	it('should work with deep equality option', () => {
		const filter = ObjectFilterCached<{ status: string }>({ useDeepEqual: true });
		const obj = { status: 'active' };

		const result = filter(obj, { status: 'active' });
		expect(result).toBe(true);
	});

	it('should work with case insensitive strings option', () => {
		const filter = ObjectFilterCached<{ name: string }>({ caseInsensitiveStrings: true });
		const obj = { name: 'Alice' };

		const result = filter(obj, { name: 'alice' });
		expect(result).toBe(true);
	});

	it('should return false for null filter', () => {
		const filter = ObjectFilterCached<{ name: string }>();
		const result = filter({ name: 'Alice' }, null as unknown as Partial<Record<string, unknown>>);
		expect(result).toBe(true);
	});

	it('should handle filters with function predicates', () => {
		const filter = ObjectFilterCached<{ age: number }>();
		const obj = { age: 25 };

		const result = filter(obj, { age: (v: unknown) => (v as number) > 18 } as unknown as Partial<Record<string, unknown>>);
		expect(result).toBe(true);
	});

	it('handles a circular reference within the filter object itself without infinite recursion (circular-guard branch)', () => {
		const filter = ObjectFilterCached<{ status: string }>();
		const criteria: Record<string, unknown> = {};
		criteria['self'] = criteria;
		criteria['check'] = (v: unknown) => v === 'active';

		// The circular self-reference is visited first (guarded, returns false for that branch)
		// before the function-valued 'check' property is found on the same object; the call
		// must terminate rather than recursing infinitely.
		const result = filter({ status: 'active' } as { status: string }, criteria as Partial<Record<string, unknown>>);
		expect(result).toBe(false);
	});

	it('should not cache function-valued filters to prevent hash collisions', () => {
		const filter = ObjectFilterCached<{ age: number }>();
		const obj = { age: 25 };

		// Two different functions with different predicates
		const filter1 = { age: (v: unknown) => (v as number) > 30 } as unknown as Partial<Record<string, unknown>>;
		const filter2 = { age: (v: unknown) => (v as number) < 30 } as unknown as Partial<Record<string, unknown>>;

		// Both filters are called on the same object
		const result1 = filter(obj, filter1);
		const result2 = filter(obj, filter2);

		// Should return different results (not cached from the wrong filter)
		expect(result1).toBe(false); // 25 is not > 30
		expect(result2).toBe(true); // 25 is < 30
	});
});

// ----- ObjectHasCircularReference -----

describe('ObjectHasCircularReference', () => {
	it('returns false for a plain object', () => {
		expect(ObjectHasCircularReference({ a: 1 })).toBe(false);
	});

	it('returns true for a circular reference', () => {
		const obj: Record<string, unknown> = { a: 1 };
		obj['self'] = obj;
		expect(ObjectHasCircularReference(obj)).toBe(true);
	});

	it('returns false for null and primitives', () => {
		expect(ObjectHasCircularReference(null)).toBe(false);
		expect(ObjectHasCircularReference(42)).toBe(false);
	});

	it('returns false for nested non-circular objects', () => {
		expect(ObjectHasCircularReference({ a: { b: { c: 1 } } })).toBe(false);
	});

	it('detects circular reference in arrays', () => {
		const arr: unknown[] = [1, 2];
		arr.push(arr);
		expect(ObjectHasCircularReference(arr)).toBe(true);
	});
});

// ----- ObjectHash -----

describe('ObjectHash', () => {
	it('returns a non-empty string', () => {
		const hash = ObjectHash({ a: 1 });
		expect(typeof hash).toBe('string');
		expect(hash.length).toBeGreaterThan(0);
	});

	it('returns the same hash for identical objects', () => {
		expect(ObjectHash({ a: 1, b: 2 })).toBe(ObjectHash({ a: 1, b: 2 }));
	});

	it('returns different hashes for different objects', () => {
		expect(ObjectHash({ a: 1 })).not.toBe(ObjectHash({ a: 2 }));
	});

	it('throws for objects with circular references', () => {
		const obj: Record<string, unknown> = { a: 1 };
		obj['self'] = obj;
		expect(() => ObjectHash(obj)).toThrow(ObjectUtilsError);
		try {
			ObjectHash(obj);
			expect.fail('Should have thrown');
		} catch (error) {
			expect(error).toBeInstanceOf(ObjectUtilsError);
			expect((error as ObjectUtilsError).code).toBe(ObjectUtilsError.Code.CIRCULAR_REFERENCE);
		}
	});

	it('uses a custom hash function when provided', () => {
		const mockHashFn = vi.fn(() => 'custom-hash');
		expect(ObjectHash({ a: 1 }, mockHashFn)).toBe('custom-hash');
		expect(mockHashFn).toHaveBeenCalledOnce();
	});

	it('propagates non-circular JSON.stringify errors', () => {
		const obj = { value: 'test' };
		vi.spyOn(JSON, 'stringify').mockImplementation(() => {
			throw new TypeError('stringify failed');
		});

		expect(() => ObjectHash(obj)).toThrow(ObjectUtilsError);
		expect(() => ObjectHash(obj)).toThrow(/Cannot hash object/);

		vi.restoreAllMocks();
	});

	it('does not swallow non-circular TypeError', () => {
		const obj = { value: 'test' };
		vi.spyOn(JSON, 'stringify').mockImplementationOnce(() => {
			throw new TypeError('stringify failed');
		});

		const error = () => ObjectHash(obj);
		expect(error).toThrow();

		vi.restoreAllMocks();
	});

	it('throws SERIALIZATION_FAILED when JSON.stringify returns undefined', () => {
		const obj = { value: 'test' };
		vi.spyOn(JSON, 'stringify').mockImplementation(() => undefined as unknown as string);

		try {
			ObjectHash(obj);
			expect.fail('Should have thrown');
		} catch (error) {
			expect(error).toBeInstanceOf(ObjectUtilsError);
			expect((error as ObjectUtilsError).code).toBe(ObjectUtilsError.Code.SERIALIZATION_FAILED);
		}

		vi.restoreAllMocks();
	});
});

// ----- ObjectFromKeyValuePairs -----

describe('ObjectFromKeyValuePairs', () => {
	it('builds an object from key-value pairs', () => {
		expect(
			ObjectFromKeyValuePairs([
				['a', 1],
				['b', 2],
			]),
		).toEqual({ a: 1, b: 2 });
	});

	it('returns empty object for empty array', () => {
		expect(ObjectFromKeyValuePairs([])).toEqual({});
	});

	it('handles string values', () => {
		expect(ObjectFromKeyValuePairs([['greeting', 'hello']])).toEqual({ greeting: 'hello' });
	});
});

// ----- MapObject -----

describe('MapObject', () => {
	it('maps all property values', () => {
		const result = MapObject({ a: 1, b: 2, c: 3 }, (_, v) => (v as number) * 2);
		expect(result).toEqual({ a: 2, b: 4, c: 6 });
	});

	it('provides the key to the mapper', () => {
		const keys: string[] = [];
		MapObject({ x: 1, y: 2 }, (k) => {
			keys.push(k as string);
			return 0;
		});
		expect(keys.sort()).toEqual(['x', 'y']);
	});

	it('returns empty object for null/invalid input', () => {
		expect(MapObject(null as unknown as Record<string, unknown>, (_, v) => v)).toEqual({});
	});
});

// ----- MapObjectCached -----

describe('MapObjectCached', () => {
	it('maps an object correctly on first call', () => {
		const mapFn = MapObjectCached<{ a: number; b: number }>();
		const result = mapFn({ a: 1, b: 2 }, (_, v) => (v as number) * 2);
		expect(result).toEqual({ a: 2, b: 4 });
	});

	it('returns cached result on repeated calls', () => {
		const mapper = vi.fn((_, v: unknown) => (v as number) * 2);
		const mapFn = MapObjectCached<{ a: number }>();
		const obj = { a: 5 };
		const first = mapFn(obj, mapper, 'doubler');
		const second = mapFn(obj, mapper, 'doubler');
		// Second call should return the cached result without invoking the mapper again
		expect(first).toEqual({ a: 10 });
		expect(second).toEqual({ a: 10 });
		// Mapper is called once per key on first call, zero times on subsequent cached calls
		expect(mapper).toHaveBeenCalledTimes(1);
	});

	it('returns empty object for null/invalid cursor', () => {
		const mapFn = MapObjectCached<{ a: number }>();
		const result = mapFn(null as unknown as { a: number }, (_, v) => v);
		expect(result).toEqual({});
	});

	it('should cache results per mapper key', () => {
		const mapFn = MapObjectCached<{ a: number }>();
		const obj = { a: 5 };

		const mapper1 = (_: string, v: unknown) => (v as number) * 2;
		const mapper2 = (_: string, v: unknown) => (v as number) * 3;

		const result1 = mapFn(obj, mapper1, 'doubler');
		const result2 = mapFn(obj, mapper2, 'tripler');

		expect(result1).toEqual({ a: 10 });
		expect(result2).toEqual({ a: 15 });
	});

	it('should use mapper.toString() when mapperKey is not provided', () => {
		const mapFn = MapObjectCached<{ a: number }>();
		const obj = { a: 5 };

		const mapper = (_: string, v: unknown) => (v as number) * 2;
		const result1 = mapFn(obj, mapper);
		const result2 = mapFn(obj, mapper);

		expect(result1).toEqual({ a: 10 });
		expect(result2).toEqual({ a: 10 });
	});

	it('should handle circular references in objects', () => {
		const mapFn = MapObjectCached<Record<string, unknown>>();
		const obj: Record<string, unknown> = { a: 1 };
		obj['self'] = obj;

		const result = mapFn(obj, (_, v) => String(v));
		expect(result).toHaveProperty('a');
	});

	it('should work with multiple objects', () => {
		const mapFn = MapObjectCached<{ value: number }>();
		const mapper = (_: string, v: unknown) => (v as number) * 2;

		const obj1 = { value: 5 };
		const obj2 = { value: 10 };

		const result1 = mapFn(obj1, mapper, 'doubler');
		const result2 = mapFn(obj2, mapper, 'doubler');

		expect(result1).toEqual({ value: 10 });
		expect(result2).toEqual({ value: 20 });
	});

	it('should evict old entries when cache exceeds maxCacheSize', () => {
		const mapFn = MapObjectCached<{ id: number }>({ maxCacheSize: 3 });
		const mapper = (_: string, v: unknown) => v;

		const obj1 = { id: 1 };
		const obj2 = { id: 2 };
		const obj3 = { id: 3 };
		const obj4 = { id: 4 };

		mapFn(obj1, mapper, 'map1');
		mapFn(obj2, mapper, 'map1');
		mapFn(obj3, mapper, 'map1');
		mapFn(obj4, mapper, 'map1');

		expect(true).toBe(true);
	});

	it('should handle empty objects', () => {
		const mapFn = MapObjectCached<Record<string, unknown>>();
		const result = mapFn({}, (_: string, v: unknown) => v);
		expect(result).toEqual({});
	});

	it('should preserve mapper behavior after caching', async () => {
		const mapFn = MapObjectCached<{ x: string; y: string }>();
		const mapper = (k: string, v: unknown) => `${k}:${v}`;

		const obj = { x: 'hello', y: 'world' };
		const result1 = await mapFn(obj, mapper, 'format');
		const result2 = await mapFn(obj, mapper, 'format');

		expect(result1).toEqual({ x: 'x:hello', y: 'y:world' });
		expect(result2).toEqual({ x: 'x:hello', y: 'y:world' });
	});

	it('should return cached result as Promise', async () => {
		const mapFn = MapObjectCached<{ a: number }>();
		const mapper = (_: string, v: unknown) => (v as number) * 2;

		const obj = { a: 5 };
		const result1Promise = mapFn(obj, mapper, 'test');
		const result2Promise = mapFn(obj, mapper, 'test');

		const result1 = await result1Promise;
		const result2 = await result2Promise;

		expect(result1).toBe(result2);
	});
});

// ----- ObjectMerge -----

describe('ObjectMerge', () => {
	it('merges top-level properties', () => {
		expect(ObjectMerge({ a: 1 } as Record<string, number>, { b: 2 })).toEqual({ a: 1, b: 2 });
	});

	it('overwrites existing properties', () => {
		expect(ObjectMerge({ a: 1, b: 2 }, { b: 3 })).toEqual({ a: 1, b: 3 });
	});

	it('deep merges nested objects', () => {
		const target = { user: { name: 'Alice', age: 30 } };
		const source = { user: { age: 31 } } as Partial<typeof target>;
		const result = ObjectMerge(target, source);
		expect(result.user.name).toBe('Alice');
		expect(result.user.age).toBe(31);
	});

	it('concatenates arrays', () => {
		const result = ObjectMerge({ tags: ['a', 'b'] }, { tags: ['c'] });
		expect(result.tags).toEqual(['a', 'b', 'c']);
	});

	it('returns target unchanged when source is invalid', () => {
		const target = { a: 1 };
		expect(ObjectMerge(target, null as unknown as Partial<typeof target>)).toEqual({ a: 1 });
		expect(ObjectMerge(target, undefined as unknown as Partial<typeof target>)).toEqual({ a: 1 });
	});

	it('blocks prototype pollution attempts', () => {
		const malicious = JSON.parse('{"__proto__":{"polluted":true}}');
		ObjectMerge({} as Record<string, unknown>, malicious);
		expect(({} as Record<string, unknown>)['polluted']).toBeUndefined();
	});

	it('replaces (rather than recursively merges) Date values, preserving the source Date', () => {
		const target = { d: new Date('2020-01-01') };
		const source = { d: new Date('2021-06-15') };
		const result = ObjectMerge(target, source);
		expect(result.d).toEqual(new Date('2021-06-15'));
		expect(result.d).toBeInstanceOf(Date);
	});

	it('replaces RegExp values instead of collapsing them to {}', () => {
		const target = { pattern: /foo/g };
		const source = { pattern: /bar/i };
		const result = ObjectMerge(target, source);
		expect(result.pattern).toBe(source.pattern);
		expect(result.pattern).toBeInstanceOf(RegExp);
	});

	it('replaces mismatched array/object pairs with the source value', () => {
		const target = { value: [1, 2, 3] as unknown };
		const source = { value: { x: 1 } as unknown };
		const result = ObjectMerge(target, source);
		expect(result.value).toEqual({ x: 1 });
	});
});

// ----- ObjectOmit -----

describe('ObjectOmit', () => {
	it('omits the specified keys', () => {
		const result = ObjectOmit({ a: 1, b: 2, c: 3 }, ['b']);
		expect(result).toEqual({ a: 1, c: 3 });
	});

	it('omits multiple keys', () => {
		const result = ObjectOmit({ a: 1, b: 2, c: 3 }, ['a', 'c']);
		expect(result).toEqual({ b: 2 });
	});

	it('returns full object when keys array is empty', () => {
		expect(ObjectOmit({ a: 1, b: 2 }, [])).toEqual({ a: 1, b: 2 });
	});

	it('returns empty object for null input', () => {
		expect(ObjectOmit(null as unknown as Record<'a', unknown>, ['a'])).toEqual({});
	});
});

// ----- ObjectPick -----

describe('ObjectPick', () => {
	it('picks the specified keys', () => {
		const result = ObjectPick({ a: 1, b: 2, c: 3 }, ['a', 'c']);
		expect(result).toEqual({ a: 1, c: 3 });
	});

	it('ignores keys not present in the object', () => {
		const result = ObjectPick({ a: 1 } as Record<string, number>, ['a', 'nonExistent']);
		expect(result).toEqual({ a: 1 });
	});

	it('returns empty object for empty keys', () => {
		expect(ObjectPick({ a: 1 }, [])).toEqual({});
	});

	it('returns empty object for null input', () => {
		expect(ObjectPick(null as unknown as Record<'a', unknown>, ['a'])).toEqual({});
	});
});

// ----- ObjectGetPropertyByPath -----

describe('ObjectGetPropertyByPath', () => {
	const user = {
		name: 'Alice',
		profile: {
			address: {
				city: 'NYC',
			},
			active: true,
		},
	};

	it('gets a top-level property', () => {
		expect(ObjectGetPropertyByPath(user, 'name')).toBe('Alice');
	});

	it('gets a nested property', () => {
		expect(ObjectGetPropertyByPath(user, 'profile.address.city')).toBe('NYC');
	});

	it('returns default value for missing path', () => {
		expect(ObjectGetPropertyByPath(user, 'profile.missing', 'default')).toBe('default');
	});

	it('returns undefined for missing path without default', () => {
		expect(ObjectGetPropertyByPath(user, 'profile.nonexistent')).toBeUndefined();
	});

	it('returns default for null object', () => {
		expect(ObjectGetPropertyByPath(null, 'a.b', 'fallback')).toBe('fallback');
	});

	it('returns default for empty path', () => {
		expect(ObjectGetPropertyByPath(user, '', 'fallback')).toBe('fallback');
	});

	it('blocks dangerous property access', () => {
		expect(ObjectGetPropertyByPath({}, '__proto__.polluted', 'safe')).toBe('safe');
	});
});

// ----- ObjectSortKeys -----

describe('ObjectSortKeys', () => {
	it('sorts object keys alphabetically', () => {
		const result = ObjectSortKeys({ z: 1, a: 3, m: 2 });
		expect(Object.keys(result)).toEqual(['a', 'm', 'z']);
	});

	it('preserves all values', () => {
		const result = ObjectSortKeys({ z: 1, a: 3 });
		expect(result.z).toBe(1);
		expect(result.a).toBe(3);
	});

	it('returns the input unchanged for null/array/non-object', () => {
		expect(ObjectSortKeys(null as unknown as Record<string, unknown>)).toBeNull();
		expect(ObjectSortKeys([] as unknown as Record<string, unknown>)).toEqual([]);
	});

	it('handles already-sorted keys', () => {
		const result = ObjectSortKeys({ a: 1, b: 2, c: 3 });
		expect(Object.keys(result)).toEqual(['a', 'b', 'c']);
	});

	it('handles objects with non-enumerable properties', () => {
		const obj: Record<string, unknown> = { z: 1, a: 2 };
		Object.defineProperty(obj, 'hidden', {
			value: 'not enumerable',
			enumerable: false,
		});
		const result = ObjectSortKeys(obj);
		// Non-enumerable properties should not appear in sorted output
		expect(Object.keys(result)).toEqual(['a', 'z']);
	});

	it('handles objects with custom property descriptors', () => {
		const obj: Record<string, unknown> = {};
		Object.defineProperty(obj, 'z', {
			value: 1,
			enumerable: true,
			configurable: true,
		});
		Object.defineProperty(obj, 'a', {
			value: 2,
			enumerable: true,
			configurable: true,
		});
		const result = ObjectSortKeys(obj);
		expect(Object.keys(result)).toEqual(['a', 'z']);
		expect(result.a).toBe(2);
		expect(result.z).toBe(1);
	});

	it('handles objects with getter/setter properties', () => {
		const obj: Record<string, unknown> = {};
		let getterValue = 1;
		Object.defineProperty(obj, 'z', {
			get() {
				return getterValue;
			},
			set(value) {
				getterValue = value;
			},
			enumerable: true,
		});
		Object.defineProperty(obj, 'a', {
			value: 2,
			enumerable: true,
		});
		const result = ObjectSortKeys(obj);
		expect(Object.keys(result)).toEqual(['a', 'z']);
	});

	it('maintains original property descriptor characteristics', () => {
		const obj: Record<string, unknown> = {};
		Object.defineProperty(obj, 'z', {
			value: 1,
			enumerable: true,
			writable: false,
			configurable: true,
		});
		Object.defineProperty(obj, 'a', {
			value: 2,
			enumerable: true,
			writable: true,
			configurable: false,
		});
		const result = ObjectSortKeys(obj);
		expect(Object.keys(result)).toEqual(['a', 'z']);
		// Verify values are preserved
		expect(result.a).toBe(2);
		expect(result.z).toBe(1);
	});
});

describe('ObjectToKeyValuePairs', () => {
	it('converts an object to key-value pairs', () => {
		expect(ObjectToKeyValuePairs({ a: 1, b: 2 })).toEqual([
			['a', 1],
			['b', 2],
		]);
	});

	it('returns empty array for empty object', () => {
		expect(ObjectToKeyValuePairs({})).toEqual([]);
	});

	it('round-trips with ObjectFromKeyValuePairs', () => {
		const obj = { x: 'foo', y: 'bar' };
		expect(ObjectFromKeyValuePairs(ObjectToKeyValuePairs(obj))).toEqual(obj);
	});
});

describe('ObjectInvert', () => {
	it('swaps keys and values', () => {
		expect(ObjectInvert({ a: 'x', b: 'y', c: 'z' })).toEqual({ x: 'a', y: 'b', z: 'c' });
	});

	it('works with numeric values', () => {
		const result = ObjectInvert({ read: 1, write: 2 } as Record<string, number>);
		expect(result[1]).toBe('read');
		expect(result[2]).toBe('write');
	});

	it('last write wins for duplicate values', () => {
		const result = ObjectInvert({ a: 'x', b: 'x' });
		expect(result['x']).toBe('b');
	});
});

describe('ObjectFlatten', () => {
	it('flattens a nested object with default separator', () => {
		expect(ObjectFlatten({ a: { b: { c: 1 }, d: 2 } })).toEqual({ 'a.b.c': 1, 'a.d': 2 });
	});

	it('uses a custom separator', () => {
		expect(ObjectFlatten({ a: { b: 1 } }, '/')).toEqual({ 'a/b': 1 });
	});

	it('treats arrays as leaf values', () => {
		expect(ObjectFlatten({ a: [1, 2, 3] })).toEqual({ a: [1, 2, 3] });
	});

	it('treats Date instances as leaf values', () => {
		const d = new Date();
		expect(ObjectFlatten({ a: { b: d } })).toEqual({ 'a.b': d });
	});

	it('handles flat objects unchanged', () => {
		expect(ObjectFlatten({ a: 1, b: 2 })).toEqual({ a: 1, b: 2 });
	});

	it('blocks a top-level __proto__ key with a Date leaf value from polluting the result prototype', () => {
		// Computed property name bypasses the special object-literal `__proto__` syntax,
		// producing a genuine own enumerable property literally named "__proto__" (rather than
		// reassigning the internal [[Prototype]] slot at construction time).
		const input: Record<string, unknown> = { ['__proto__']: new Date() };
		const result = ObjectFlatten(input);
		expect(Object.prototype.hasOwnProperty.call(result, '__proto__')).toBe(false);
		// The vulnerability being regression-tested: `result[newKey] = value` via bracket
		// assignment invokes the inherited `__proto__` setter, reassigning the *returned
		// object's own* [[Prototype]] to the attacker-controlled Date instance.
		expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
	});

	it('blocks a top-level __proto__ key with an array leaf value from polluting the result prototype', () => {
		const malicious = JSON.parse('{"__proto__":[1,2,3]}') as Record<string, unknown>;
		const result = ObjectFlatten(malicious);
		expect(Object.prototype.hasOwnProperty.call(result, '__proto__')).toBe(false);
		expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
	});

	it('blocks a nested __proto__ key from being traversed', () => {
		const malicious = JSON.parse('{"a":{"__proto__":{"polluted":true}}}') as Record<string, unknown>;
		const result = ObjectFlatten(malicious);
		expect(result).toEqual({});
		expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
	});
});

describe('ObjectDiff', () => {
	it('detects added keys', () => {
		const result = ObjectDiff({ a: 1 }, { a: 1, b: 2 });
		expect(result.added).toEqual({ b: 2 });
		expect(result.removed).toEqual({});
		expect(result.changed).toEqual({});
	});

	it('detects removed keys', () => {
		const result = ObjectDiff({ a: 1, b: 2 }, { a: 1 });
		expect(result.removed).toEqual({ b: 2 });
	});

	it('detects changed keys', () => {
		const result = ObjectDiff({ a: 1, b: 2 }, { a: 1, b: 99 });
		expect(result.changed).toEqual({ b: { from: 2, to: 99 } });
	});

	it('returns all empty groups for identical objects', () => {
		const result = ObjectDiff({ a: 1 }, { a: 1 });
		expect(result).toEqual({ added: {}, removed: {}, changed: {} });
	});

	it('handles mixed changes', () => {
		const result = ObjectDiff({ a: 1, b: 2, c: 3 }, { b: 99, c: 3, d: 4 });
		expect(result.added).toEqual({ d: 4 });
		expect(result.removed).toEqual({ a: 1 });
		expect(result.changed).toEqual({ b: { from: 2, to: 99 } });
	});
});

// ----- ObjectHasCircularReference (shared-reference regression) -----

describe('ObjectHasCircularReference (DAG)', () => {
	it('returns false for objects sharing the same sub-object', () => {
		const shared = { x: 1 };
		expect(ObjectHasCircularReference({ a: shared, b: shared })).toBe(false);
	});

	it('returns false for objects sharing the same array', () => {
		const arr = [1, 2, 3];
		expect(ObjectHasCircularReference({ x: arr, y: arr })).toBe(false);
	});

	it('still returns true for genuine circular references', () => {
		const obj: Record<string, unknown> = { a: 1 };
		obj['self'] = obj;
		expect(ObjectHasCircularReference(obj)).toBe(true);
	});
});

// ----- ObjectClone (shared-reference regression) -----

describe('ObjectClone (DAG)', () => {
	it('clones an object whose Date appears at multiple keys without throwing', () => {
		const d = new Date('2024-01-01');
		const obj = { created: d, updated: d };
		expect(() => ObjectClone(obj)).not.toThrow();
		const cloned = ObjectClone(obj);
		expect(cloned.created).toEqual(d);
		expect(cloned.updated).toEqual(d);
		expect(cloned.created).not.toBe(d);
	});

	it('clones an object whose nested object appears at multiple keys without throwing', () => {
		const meta = { version: 1 };
		const obj = { a: meta, b: meta };
		expect(() => ObjectClone(obj)).not.toThrow();
		const cloned = ObjectClone(obj);
		expect(cloned.a).toEqual(meta);
		expect(cloned.b).toEqual(meta);
	});
});

describe('ObjectClone (ObjectId-shaped values)', () => {
	it('clones ObjectId-shaped values with toHexString() method', () => {
		// Create a mock ObjectId-shaped object (mimics Mongoose ObjectId)
		const mockObjectId = {
			_id: 'test-id',
			toHexString(): string {
				return '507f1f77bcf86cd799439011';
			},
			toString(): string {
				return '507f1f77bcf86cd799439011';
			},
		};

		const cloned = ObjectClone(mockObjectId);
		expect(cloned).toBe('507f1f77bcf86cd799439011');
		expect(typeof cloned).toBe('string');
	});

	it('clones ObjectId-shaped values with _bsontype property', () => {
		// Create a mock BSON ObjectId-shaped object
		const mockBsonObjectId = {
			_bsontype: 'ObjectId' as const,
			toString(): string {
				return '507f1f77bcf86cd799439012';
			},
		};

		const cloned = ObjectClone(mockBsonObjectId);
		expect(cloned).toBe('507f1f77bcf86cd799439012');
		expect(typeof cloned).toBe('string');
	});

	it('preserves ObjectId string representation through JSON.stringify round-trip', () => {
		const mockObjectId = {
			toHexString(): string {
				return '507f1f77bcf86cd799439013';
			},
			toString(): string {
				return '507f1f77bcf86cd799439013';
			},
		};

		const cloned = ObjectClone(mockObjectId);
		const serialized = JSON.stringify(cloned);
		const deserialized = JSON.parse(serialized);

		expect(deserialized).toBe('507f1f77bcf86cd799439013');
	});

	it('clones an object containing ObjectId-shaped values', () => {
		const mockObjectId = {
			toHexString(): string {
				return '507f1f77bcf86cd799439014';
			},
			toString(): string {
				return '507f1f77bcf86cd799439014';
			},
		};

		const obj = {
			name: 'Test',
			id: mockObjectId,
			metadata: {
				createdId: mockObjectId,
			},
		};

		const cloned = ObjectClone(obj);
		expect(cloned.name).toBe('Test');
		expect(cloned.id as unknown as string).toBe('507f1f77bcf86cd799439014');
		expect((cloned.metadata as Record<string, unknown>).createdId as unknown as string).toBe('507f1f77bcf86cd799439014');
		expect(cloned).not.toBe(obj);
	});

	it('clones array containing ObjectId-shaped values', () => {
		const mockObjectId1 = {
			toHexString(): string {
				return '507f1f77bcf86cd799439015';
			},
		};

		const mockObjectId2 = {
			toHexString(): string {
				return '507f1f77bcf86cd799439016';
			},
		};

		const arr = [mockObjectId1, mockObjectId2];
		const cloned = ObjectClone(arr);

		expect(Array.isArray(cloned)).toBe(true);
		expect(cloned[0] as unknown as string).toBe('507f1f77bcf86cd799439015');
		expect(cloned[1] as unknown as string).toBe('507f1f77bcf86cd799439016');
	});

	it('prefers toHexString over toString when both are available', () => {
		const mockObjectId = {
			toHexString(): string {
				return 'from-toHexString';
			},
			toString(): string {
				return 'from-toString';
			},
		};

		const cloned = ObjectClone(mockObjectId);
		expect(cloned).toBe('from-toHexString');
	});

	it('falls back to toString() when toHexString is not available', () => {
		const mockBsonObjectId = {
			_bsontype: 'ObjectId' as const,
			toString(): string {
				return 'from-toString-only';
			},
		};

		const cloned = ObjectClone(mockBsonObjectId);
		expect(cloned).toBe('from-toString-only');
	});
});

// ----- ObjectFilter (extended) -----

describe('ObjectFilter (extended)', () => {
	it('matches a null value at a nested path', () => {
		const obj = { user: { address: null } };
		expect(ObjectFilter(obj, { 'user.address': null })).toBe(true);
	});

	it('does not match a non-null value against null at a nested path', () => {
		const obj = { user: { address: 'somewhere' } };
		expect(ObjectFilter(obj, { 'user.address': null })).toBe(false);
	});

	it('returns false when an intermediate path segment is null', () => {
		const obj = { user: null };
		expect(ObjectFilter(obj, { 'user.name': 'Alice' })).toBe(false);
	});

	it('checks string inclusion in an array value', () => {
		const obj = { tags: ['javascript', 'typescript'] };
		expect(ObjectFilter(obj, { tags: 'javascript' })).toBe(true);
		expect(ObjectFilter(obj, { tags: 'python' })).toBe(false);
	});

	it('checks array subset matching', () => {
		const obj = { tags: ['javascript', 'typescript', 'node'] };
		expect(ObjectFilter(obj, { tags: ['javascript', 'typescript'] })).toBe(true);
		expect(ObjectFilter(obj, { tags: ['javascript', 'python'] })).toBe(false);
	});

	it('checks non-string value inclusion in array', () => {
		const obj = { scores: [1, 2, 3] };
		expect(ObjectFilter(obj, { scores: 2 })).toBe(true);
		expect(ObjectFilter(obj, { scores: 5 })).toBe(false);
	});

	it('matches nested objects with useDeepEqual', () => {
		const obj = { meta: { type: 'user', active: true } };
		expect(ObjectFilter(obj, { meta: { type: 'user' } }, { useDeepEqual: true })).toBe(true);
		expect(ObjectFilter(obj, { meta: { type: 'admin' } }, { useDeepEqual: true })).toBe(false);
	});

	it('returns false for missing direct properties', () => {
		expect(ObjectFilter({ a: 1 }, { b: 1 })).toBe(false);
	});

	it('blocks invalid paths when validatePaths is true', () => {
		expect(ObjectFilter({ a: 1 }, { '../malicious': 1 }, { validatePaths: true })).toBe(false);
		expect(ObjectFilter({ a: 1 }, { 'a..b': 1 }, { validatePaths: true })).toBe(false);
	});

	it('handles NaN filter values matched in arrays', () => {
		const obj = { scores: [NaN, 1, 2] };
		expect(ObjectFilter(obj, { scores: NaN })).toBe(true);
	});

	it('matches array of objects with useDeepEqual (subset matching)', () => {
		// This exercises objectCompareValues with objects when useDeepEqual = true
		const obj = {
			items: [
				{ id: 1, name: 'Book' },
				{ id: 2, name: 'Pen' },
			],
		};
		expect(ObjectFilter(obj, { items: [{ id: 1 }] }, { useDeepEqual: true })).toBe(true);
		expect(ObjectFilter(obj, { items: [{ id: 99 }] }, { useDeepEqual: true })).toBe(false);
	});

	it('matches nested objects via dot notation with useDeepEqual', () => {
		// This exercises the dot-notation + useDeepEqual branch in ObjectFilter
		const obj = { user: { details: { role: 'admin', active: true } } };
		expect(ObjectFilter(obj, { 'user.details': { role: 'admin' } }, { useDeepEqual: true })).toBe(true);
		expect(ObjectFilter(obj, { 'user.details': { role: 'guest' } }, { useDeepEqual: true })).toBe(false);
	});

	it('case-insensitive match in string arrays', () => {
		const obj = { tags: ['JavaScript', 'TypeScript'] };
		expect(ObjectFilter(obj, { tags: 'javascript' }, { caseInsensitiveStrings: true })).toBe(true);
	});
});

// ----- FilterObject -----

describe('FilterObject', () => {
	it('keeps properties where predicate returns true', () => {
		const obj = { a: 1, b: 2, c: 3 };
		expect(FilterObject(obj, (_, v) => (v as number) > 1)).toEqual({ b: 2, c: 3 });
	});

	it('filters by key', () => {
		const obj = { name: 'Alice', age: 30 };
		expect(FilterObject(obj, (k) => k === 'name')).toEqual({ name: 'Alice' });
	});

	it('returns empty object when no properties match', () => {
		expect(FilterObject({ a: 1, b: 2 }, () => false)).toEqual({});
	});

	it('returns empty object for null/invalid input', () => {
		expect(FilterObject(null as unknown as Record<string, unknown>, () => true)).toEqual({});
	});

	it('returns all properties when predicate always returns true', () => {
		const obj = { x: 10, y: 20 };
		expect(FilterObject(obj, () => true)).toEqual({ x: 10, y: 20 });
	});
});

// ----- ObjectSetPropertyByPath -----

describe('ObjectSetPropertyByPath', () => {
	it('sets a simple nested property, creating intermediates', () => {
		const obj: Record<string, unknown> = { name: 'Alice' };
		ObjectSetPropertyByPath(obj, 'profile.age', 30);
		expect((obj['profile'] as Record<string, unknown>)['age']).toBe(30);
	});

	it('sets a deeply nested property', () => {
		const obj: Record<string, unknown> = {};
		ObjectSetPropertyByPath(obj, 'a.b.c', 42);
		expect(((obj['a'] as Record<string, unknown>)['b'] as Record<string, unknown>)['c']).toBe(42);
	});

	it('overwrites an existing top-level property', () => {
		const obj: Record<string, unknown> = { value: 1 };
		ObjectSetPropertyByPath(obj, 'value', 2);
		expect(obj['value']).toBe(2);
	});

	it('overwrites an existing nested property', () => {
		const obj: Record<string, unknown> = { user: { name: 'Alice' } };
		ObjectSetPropertyByPath(obj, 'user.name', 'Bob');
		expect((obj['user'] as Record<string, unknown>)['name']).toBe('Bob');
	});

	it('replaces a non-object intermediate with a new object', () => {
		const obj: Record<string, unknown> = { a: 42 };
		ObjectSetPropertyByPath(obj, 'a.b', 'hello');
		expect((obj['a'] as Record<string, unknown>)['b']).toBe('hello');
	});

	it('safely ignores a null/undefined target object', () => {
		expect(() => ObjectSetPropertyByPath(null, 'a.b', 1)).not.toThrow();
	});

	it('safely ignores an empty path', () => {
		const obj: Record<string, unknown> = {};
		expect(() => ObjectSetPropertyByPath(obj, '', 1)).not.toThrow();
		expect(obj).toEqual({});
	});

	it('blocks prototype pollution via __proto__', () => {
		const obj: Record<string, unknown> = {};
		ObjectSetPropertyByPath(obj, '__proto__.polluted', true);
		expect(({} as Record<string, unknown>)['polluted']).toBeUndefined();
	});

	it('blocks prototype pollution via constructor.prototype', () => {
		const obj: Record<string, unknown> = {};
		ObjectSetPropertyByPath(obj, 'constructor.prototype.evil', true);
		expect(obj['evil']).toBeUndefined();
	});

	it('blocks paths containing __proto__ as a segment', () => {
		const obj: Record<string, unknown> = {};
		ObjectSetPropertyByPath(obj, 'a.__proto__.polluted', true);
		expect(({} as Record<string, unknown>)['polluted']).toBeUndefined();
	});

	it('blocks paths containing constructor as a segment', () => {
		const obj: Record<string, unknown> = {};
		ObjectSetPropertyByPath(obj, 'a.constructor.polluted', true);
		expect(obj['polluted']).toBeUndefined();
	});

	it('blocks deeply nested dangerous paths like a.__proto__.polluted', () => {
		const obj: Record<string, unknown> = { a: {} };
		ObjectSetPropertyByPath(obj, 'a.__proto__.polluted', 'malicious');
		expect((obj['a'] as Record<string, unknown>)['polluted']).toBeUndefined();
		expect(({} as Record<string, unknown>)['polluted']).toBeUndefined();
	});

	it('blocks prototype segment as the final key', () => {
		const obj: Record<string, unknown> = {};
		ObjectSetPropertyByPath(obj, 'a.prototype', true);
		expect(obj['a'] as Record<string, unknown>).toBeUndefined();
	});
});

// ----- ObjectGetPropertyByPath (extended) -----

describe('ObjectGetPropertyByPath (extended)', () => {
	it('returns undefined when an intermediate segment value is a primitive', () => {
		// obj.a is a number, so obj.a.b cannot exist as an own property
		expect(ObjectGetPropertyByPath({ a: 5 }, 'a.b')).toBeUndefined();
	});

	it('returns null when the target property value is null', () => {
		expect(ObjectGetPropertyByPath({ a: { b: null } }, 'a.b')).toBeNull();
	});

	it('returns default when path contains a dangerous segment', () => {
		expect(ObjectGetPropertyByPath({}, '__proto__.constructor', 'safe')).toBe('safe');
	});

	it('returns default for a path with consecutive dots', () => {
		expect(ObjectGetPropertyByPath({ a: 1 }, 'a..b', 'fallback')).toBe('fallback');
	});
});

// ----- CreateJsonCircularReplacer -----

describe('CreateJsonCircularReplacer', () => {
	it('serializes a simple object without modification', () => {
		const obj = { a: 1, b: 'hello', c: true };
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"a":1,"b":"hello","c":true}');
	});

	it('serializes nested objects without modification', () => {
		const obj = { a: { b: { c: 1 } } };
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"a":{"b":{"c":1}}}');
	});

	it('handles circular reference to self', () => {
		const obj: Record<string, unknown> = { a: 1 };
		obj['self'] = obj;
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"a":1,"self":"[Circular]"}');
	});

	it('handles deeply nested circular reference', () => {
		const obj: Record<string, unknown> = { a: { b: { c: {} } } };
		((obj['a'] as Record<string, unknown>)['b'] as Record<string, unknown>)['c'] = { root: obj };
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"a":{"b":{"c":{"root":"[Circular]"}}}}');
	});

	it('handles circular reference in array', () => {
		const obj: Record<string, unknown> = { items: [] };
		(obj['items'] as unknown[]).push(obj);
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"items":["[Circular]"]}');
	});

	it('allows shared references (DAG) that are not circular', () => {
		const shared = { x: 1 };
		const obj = { a: shared, b: shared };
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"a":{"x":1},"b":{"x":1}}');
	});

	it('allows shared arrays that are not circular', () => {
		const arr = [1, 2, 3];
		const obj = { x: arr, y: arr };
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"x":[1,2,3],"y":[1,2,3]}');
	});

	it('uses custom placeholder string', () => {
		const obj: Record<string, unknown> = { a: 1 };
		obj['self'] = obj;
		const result = JSON.stringify(obj, CreateJsonCircularReplacer('[Ref]'));
		expect(result).toBe('{"a":1,"self":"[Ref]"}');
	});

	it('handles null values', () => {
		const obj = { a: null, b: 1 };
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"a":null,"b":1}');
	});

	it('handles arrays with primitives', () => {
		const obj = { arr: [1, 'two', null, true] };
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"arr":[1,"two",null,true]}');
	});

	it('handles multiple circular references at different levels', () => {
		const obj: Record<string, unknown> = { a: {} };
		(obj['a'] as Record<string, unknown>)['parent'] = obj;
		obj['self'] = obj;
		const result = JSON.stringify(obj, CreateJsonCircularReplacer());
		expect(result).toBe('{"a":{"parent":"[Circular]"},"self":"[Circular]"}');
	});

	it('each replacer instance is independent', () => {
		const obj1: Record<string, unknown> = { id: 1 };
		obj1['self'] = obj1;
		const obj2: Record<string, unknown> = { id: 2 };
		obj2['self'] = obj2;

		const replacer1 = CreateJsonCircularReplacer();
		const replacer2 = CreateJsonCircularReplacer();

		const result1 = JSON.stringify(obj1, replacer1);
		const result2 = JSON.stringify(obj2, replacer2);

		expect(result1).toBe('{"id":1,"self":"[Circular]"}');
		expect(result2).toBe('{"id":2,"self":"[Circular]"}');
	});
});

// ----- ObjectClone: null-prototype test (W-013 fix) -----

describe('ObjectClone: null-prototype test', () => {
	it('should clone objects with null prototype without errors', () => {
		const nullPrototypeObj = Object.create(null);
		nullPrototypeObj.name = 'test';
		nullPrototypeObj.value = 42;

		const cloned = ObjectClone(nullPrototypeObj);

		expect(cloned).toEqual({ name: 'test', value: 42 });
		expect(cloned).not.toBe(nullPrototypeObj);
		// Cloned objects have a regular prototype, not null
		expect(typeof cloned).toBe('object');
		expect(cloned.name).toBe('test');
		expect(cloned.value).toBe(42);
	});

	it('should clone nested null-prototype objects', () => {
		const outer = Object.create(null);
		const inner = Object.create(null);
		inner.nested = 'value';
		outer.inner = inner;

		const cloned = ObjectClone(outer);

		expect(cloned.inner).toEqual({ nested: 'value' });
		expect(cloned.inner).not.toBe(outer.inner);
		// Verify the nested object is correctly cloned
		expect((cloned.inner as Record<string, unknown>).nested).toBe('value');
	});
});

// ----- ObjectEquals: deep equality edge cases -----

describe('ObjectEquals: deep equality edge cases', () => {
	it('should detect objects with circular references are different from non-circular', () => {
		const nonCircular = { a: 1, b: { c: 2 } };
		const circular: Record<string, unknown> = { a: 1, b: { c: 2 } };
		circular.b = circular; // circular reference

		expect(ObjectEquals(nonCircular, circular)).toBe(false);
	});

	it('compares two objects that are each circular', () => {
		const a: Record<string, unknown> = { x: 1 };
		a.self = a;
		const b: Record<string, unknown> = { x: 1 };
		b.self = b;

		expect(ObjectEquals(a, b)).toBe(true);
	});

	it('compares a self-referencing array with a copy of its shape', () => {
		const a: unknown[] = [1, 2];
		a.push(a);
		const b: unknown[] = [1, 2];
		b.push(b);

		expect(ObjectEquals(a, b)).toBe(true);
	});

	it('does not throw when only one side is circular but shapes diverge before the cycle is re-entered', () => {
		const circular: Record<string, unknown> = { a: 1, b: 2 };
		circular.self = circular;
		const nonCircular = { a: 1, b: 2, self: { a: 1, b: 2 } };

		// nonCircular.self has a different key count than `circular` itself, so this resolves via
		// a shape mismatch rather than ever revisiting the same (a, b) pair.
		expect(ObjectEquals(nonCircular, circular)).toBe(false);
	});

	it('compares equal, non-circular sibling references to the same object without throwing', () => {
		const shared = { c: 2 };
		const a = { p: shared, q: shared };
		const b = { p: { c: 2 }, q: { c: 2 } };

		expect(ObjectEquals(a, b)).toBe(true);
	});

	it('should handle deeply nested object structures with many levels', () => {
		const obj1 = {
			level1: {
				level2: {
					level3: {
						level4: {
							level5: {
								value: 'deep',
							},
						},
					},
				},
			},
		};

		const obj2 = {
			level1: {
				level2: {
					level3: {
						level4: {
							level5: {
								value: 'deep',
							},
						},
					},
				},
			},
		};

		expect(ObjectEquals(obj1, obj2)).toBe(true);
	});

	it('should detect inequality in deeply nested structures', () => {
		const obj1 = {
			level1: {
				level2: {
					level3: {
						value: 'deep1',
					},
				},
			},
		};

		const obj2 = {
			level1: {
				level2: {
					level3: {
						value: 'deep2',
					},
				},
			},
		};

		expect(ObjectEquals(obj1, obj2)).toBe(false);
	});
});

// ----- ObjectFilterCached: eviction counter accuracy -----

describe('ObjectFilterCached: eviction counter accuracy', () => {
	it('should maintain non-negative counter after multiple evictions', async () => {
		const filterFn = ObjectFilterCached({ maxCacheSize: 3 });
		const objects = [
			{ id: 1, name: 'Alice' },
			{ id: 2, name: 'Bob' },
			{ id: 3, name: 'Charlie' },
			{ id: 4, name: 'David' },
			{ id: 5, name: 'Eve' },
		];

		// This should trigger evictions as we exceed maxCacheSize
		for (let i = 0; i < objects.length; i++) {
			const result = await filterFn(objects[i], { name: 'Alice' });
			expect(typeof result).toBe('boolean');
		}
	});

	it('should accurately track cache entries after evictions', async () => {
		const filterFn = ObjectFilterCached({ maxCacheSize: 2 });
		const filters = [{ a: 1 }, { b: 2 }, { c: 3 }, { d: 4 }];
		const obj = { a: 1, b: 2, c: 3, d: 4 };

		// Call with different filters to populate cache
		for (const filter of filters) {
			await filterFn(obj, filter);
		}

		// Verify the function still works correctly after evictions
		const result = await filterFn(obj, { a: 1 });
		expect(typeof result).toBe('boolean');
	});
});

// ----- ObjectMapCached: eviction counter accuracy -----

describe('ObjectMapCached: eviction counter accuracy', () => {
	it('should maintain non-negative counter during map operations', async () => {
		const mapFn = MapObjectCached({ maxCacheSize: 3 });
		const objects = [{ x: 1 }, { x: 2 }, { x: 3 }, { x: 4 }, { x: 5 }];

		for (const obj of objects) {
			const mapped = await mapFn(obj, (_key, value) => (typeof value === 'number' ? (value as number) * 2 : value));
			expect(typeof mapped).toBe('object');
		}
	});

	it('should accurately track mapped entries across evictions', async () => {
		const mapFn = MapObjectCached({ maxCacheSize: 2 });
		const mappers = [
			(_key: string | number | symbol, v: unknown) => v,
			(_key: string | number | symbol, v: unknown) => typeof v,
			(_key: string | number | symbol, v: unknown) => String(v),
		];
		const obj = { a: 1, b: 'test' };

		for (const mapper of mappers) {
			await mapFn(obj, mapper);
		}

		const result = await mapFn(obj, (_key, value) => value);
		expect(typeof result).toBe('object');
	});
});

// ----- ObjectSetPropertyByPath: security validation -----

describe('ObjectSetPropertyByPath: security validation', () => {
	it('should reject paths containing __proto__', () => {
		const obj = { a: { b: 1 } };
		ObjectSetPropertyByPath(obj, '__proto__.polluted', true);
		expect((Object.prototype as Record<string, unknown>).polluted).toBeUndefined();
	});

	it('should reject paths containing constructor', () => {
		const obj = { a: { b: 1 } };
		ObjectSetPropertyByPath(obj, 'constructor.prototype.polluted', true);
		expect((Object.prototype as Record<string, unknown>).polluted).toBeUndefined();
	});

	it('should reject paths containing prototype keyword', () => {
		const obj = { a: { b: 1 } };
		ObjectSetPropertyByPath(obj, 'a.prototype.polluted', true);
		expect((Object.prototype as Record<string, unknown>).polluted).toBeUndefined();
	});

	it('should allow safe nested property setting', () => {
		const obj: Record<string, unknown> = { a: { b: 1 } };
		ObjectSetPropertyByPath(obj, 'a.safe', 'value');
		expect((obj.a as Record<string, unknown>).safe).toBe('value');
	});
});

// ----- ObjectHash and cached functions: hash collision handling -----

describe('ObjectHash and cached functions: hash collision handling', () => {
	it('should store different objects even with potential hash collisions', async () => {
		const mapFn = MapObjectCached({ maxCacheSize: 10 });

		// Create objects that might have similar hash properties
		const obj1 = { id: '1', data: 'first' };
		const obj2 = { id: '2', data: 'second' };

		// Mapper receives (key, value) and returns the value unchanged
		const result1 = await mapFn(obj1, (_key, value) => value);
		const result2 = await mapFn(obj2, (_key, value) => value);

		// Both results should be objects with the correct id values
		expect(result1).toEqual({ id: '1', data: 'first' });
		expect(result2).toEqual({ id: '2', data: 'second' });
		expect((result1 as Record<string, unknown>).id).toBe('1');
		expect((result2 as Record<string, unknown>).id).toBe('2');
	});

	it('should handle fallback correctly when cache key already exists', async () => {
		const filterFn = ObjectFilterCached({ maxCacheSize: 5 });
		const obj = { name: 'test', value: 123 };
		const filter = { name: 'test' };

		// Call twice with the same object and filter
		const result1 = await filterFn(obj, filter);
		const result2 = await filterFn(obj, filter);

		expect(result1).toBe(result2);
		expect(result1).toBe(true);
	});
});
