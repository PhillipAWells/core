import { describe, it, expect, vi, afterEach } from 'vitest';

import { ObjectUtilsError } from '../src/index.js';

import { ObjectClone } from '../src/index.js';
import { ObjectEquals } from '../src/index.js';
import { ObjectFilterCached } from '../src/index.js';
import { ObjectFilter } from '../src/index.js';
import { ObjectHash } from '../src/index.js';
import { ObjectMerge } from '../src/index.js';
import { ObjectSetPropertyByPath } from '../src/index.js';
import { SanitizePropertyKey } from '../src/index.js';
import { ObjectSortKeys } from '../src/index.js';
import { StableStringify } from '../src/index.js';

afterEach(() => {
	vi.restoreAllMocks();
});

describe('SanitizePropertyKey: padded dangerous keys', () => {
	it.each(['  __proto__  ', '\t constructor ', ' prototype'])('rejects %j', (key) => {
		expect(SanitizePropertyKey(key)).toBeUndefined();
	});

	it('still trims a safe key', () => {
		expect(SanitizePropertyKey('  user.name  ')).toBe('user.name');
	});
});

describe('ObjectMerge: class-instance target', () => {
	class Foo {
		public constructor(public a: number) {}
	}

	it('returns a Foo copy and leaves the original instance unmodified', () => {
		const original = new Foo(1);
		const snapshot = { ...original };

		const merged = ObjectMerge(original, { b: 2 } as unknown as Partial<Foo>) as Foo & { b?: number };

		expect(merged).not.toBe(original);
		expect(Object.getPrototypeOf(merged)).toBe(Foo.prototype);
		expect(merged.a).toBe(1);
		expect(merged.b).toBe(2);
		expect(original).toEqual(snapshot);
		expect('b' in original).toBe(false);
	});

	it('does not alias nested plain values of the instance', () => {
		class Holder {
			public inner = { x: 1 };
		}
		const original = new Holder();
		const merged = ObjectMerge(original, {});

		expect(merged.inner).not.toBe(original.inner);
		expect(merged.inner).toEqual({ x: 1 });
	});

	it('treats a plain object with an own constructor property as plain (copy, not mutation)', () => {
		const target = { constructor: 'x', a: 1 } as Record<string, unknown>;
		const merged = ObjectMerge(target, { b: 2 });

		expect(merged).not.toBe(target);
		expect(merged).toEqual({ a: 1, b: 2 });
		expect(target).toEqual({ constructor: 'x', a: 1 });
	});
});

describe('ObjectClone: own constructor property', () => {
	it('clones a plain object with an own constructor property (key dropped)', () => {
		expect(ObjectClone({ constructor: 'x', a: 1 } as Record<string, unknown>)).toEqual({ a: 1 });
	});
});

describe('ObjectFilter: Date values', () => {
	it('does not match different Dates', () => {
		expect(ObjectFilter({ d: new Date(1) }, { d: new Date(2) })).toBe(false);
	});

	it('matches equal Dates', () => {
		expect(ObjectFilter({ d: new Date(1) }, { d: new Date(1) })).toBe(true);
	});

	it('compares Dates nested inside objects', () => {
		expect(ObjectFilter({ o: { d: new Date(1) } }, { o: { d: new Date(1) } })).toBe(true);
		expect(ObjectFilter({ o: { d: new Date(1) } }, { o: { d: new Date(2) } })).toBe(false);
	});

	it('does not match a Date against a non-Date', () => {
		expect(ObjectFilter({ d: new Date(1) }, { d: {} })).toBe(false);
	});
});

describe('ObjectFilterCached: non-JSON values never share cache entries', () => {
	it('keeps {a: undefined} and {} filters apart in either order', () => {
		const cursor = { a: 1 };
		const withUndefined = { a: undefined };

		const f1 = ObjectFilterCached<{ a: number }>();
		expect(f1(cursor, {})).toBe(true);
		expect(f1(cursor, withUndefined)).toBe(false);

		const f2 = ObjectFilterCached<{ a: number }>();
		expect(f2(cursor, withUndefined)).toBe(false);
		expect(f2(cursor, {})).toBe(true);
	});

	it('keeps {a: NaN} and {a: null} filters apart in either order', () => {
		const cursor = { a: Number.NaN };

		const f1 = ObjectFilterCached<{ a: number }>();
		expect(f1(cursor, { a: Number.NaN })).toBe(true);
		expect(f1(cursor, { a: null })).toBe(false);

		const f2 = ObjectFilterCached<{ a: number }>();
		expect(f2(cursor, { a: null })).toBe(false);
		expect(f2(cursor, { a: Number.NaN })).toBe(true);
	});

	it('keeps cursors with NaN, Infinity or undefined apart from null cursors', () => {
		const f = ObjectFilterCached<Record<string, unknown>>();
		expect(f({ a: null }, { a: null })).toBe(true);
		expect(f({ a: Number.NaN }, { a: null })).toBe(false);
		expect(f({ a: Infinity }, { a: null })).toBe(false);
		expect(f({ a: undefined }, { a: null })).toBe(false);
		expect(f({ a: null }, { a: null })).toBe(true);
	});
});

describe('ObjectEquals: Map, Set, boxed primitives, invalid Dates', () => {
	it('distinguishes Maps by content', () => {
		expect(ObjectEquals(new Map([[1, 2]]), new Map())).toBe(false);
		expect(ObjectEquals(new Map([[1, 2]]), new Map([[1, 3]]))).toBe(false);
		expect(ObjectEquals(new Map([[1, 2]]), new Map([[1, 2]]))).toBe(true);
	});

	it('compares Map object keys by SameValueZero and values deeply', () => {
		const key = {};
		expect(ObjectEquals(new Map([[key, { a: 1 }]]), new Map([[key, { a: 1 }]]))).toBe(true);
		expect(ObjectEquals(new Map([[key, { a: 1 }]]), new Map([[{}, { a: 1 }]]))).toBe(true);
		expect(ObjectEquals(new Map([[Number.NaN, 1]]), new Map([[Number.NaN, 1]]))).toBe(true);
	});

	it('compares Sets by members', () => {
		expect(ObjectEquals(new Set([1, 2]), new Set([2, 1]))).toBe(true);
		expect(ObjectEquals(new Set([1]), new Set())).toBe(false);
		expect(ObjectEquals(new Set([1]), new Set([2]))).toBe(false);
		const member = {};
		expect(ObjectEquals(new Set([member]), new Set([member]))).toBe(true);
		expect(ObjectEquals(new Set([member]), new Set([{}]))).toBe(true);
	});

	it('never equates a Map with a Set or a plain object', () => {
		expect(ObjectEquals(new Map(), new Set())).toBe(false);
		expect(ObjectEquals(new Set(), new Map())).toBe(false);
		expect(ObjectEquals(new Map(), {})).toBe(false);
		expect(ObjectEquals({}, new Set())).toBe(false);
	});

	it('compares boxed primitives by value', () => {
		expect(ObjectEquals(new Number(1), new Number(2))).toBe(false);

		expect(ObjectEquals(new Number(1), new Number(1))).toBe(true);

		expect(ObjectEquals(new String('a'), new String('a'))).toBe(true);

		expect(ObjectEquals(new String('a'), new String('b'))).toBe(false);

		expect(ObjectEquals(new Number(1), new Boolean(true))).toBe(false);
	});

	it('treats two invalid Dates as equal', () => {
		expect(ObjectEquals(new Date(Number.NaN), new Date(Number.NaN))).toBe(true);
		expect(ObjectEquals(new Date(Number.NaN), new Date(0))).toBe(false);
	});

	it('compares circular input', () => {
		const a: Record<string, unknown> = {};
		a.self = a;
		const b: Record<string, unknown> = {};
		b.self = b;
		expect(ObjectEquals(a, b)).toBe(true);
	});

	it('compares circular values held inside Map values', () => {
		const a = new Map<string, unknown>();
		a.set('self', a);
		const b = new Map<string, unknown>();
		b.set('self', b);
		expect(ObjectEquals(a, b)).toBe(true);
	});
});

describe('ObjectSortKeys: own __proto__ key', () => {
	it('keeps an own __proto__ key without changing the prototype', () => {
		const input = JSON.parse('{"b":1,"__proto__":2,"a":3}') as Record<string, unknown>;
		const result = ObjectSortKeys(input);

		expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
		expect(Object.prototype.hasOwnProperty.call(result, '__proto__')).toBe(true);
		expect(Object.keys(result)).toEqual(['__proto__', 'a', 'b']);
		expect(Object.getOwnPropertyDescriptor(result, '__proto__')?.value).toBe(2);
	});
});

describe('StableStringify: sparse arrays', () => {
	it('serializes holes as null and yields valid JSON', () => {
		// eslint-disable-next-line no-sparse-arrays
		const out = StableStringify([1, , 3]);
		expect(out).toBe('[1,null,3]');
		expect(JSON.parse(out!)).toEqual([1, null, 3]);
	});
});

describe('ObjectHash: circular detection independent of message text', () => {
	it('throws CIRCULAR_REFERENCE even when the engine message differs', () => {
		const obj: Record<string, unknown> = { a: 1 };
		obj.self = obj;
		// The validation schema of the error is compiled on first use, which needs JSON.stringify
		new ObjectUtilsError('warm-up', { cause: new Error('warm-up') });
		vi.spyOn(JSON, 'stringify').mockImplementation(() => {
			throw new TypeError('totally different wording');
		});

		try {
			ObjectHash(obj);
			expect.fail('should have thrown');
		} catch (error) {
			expect(error).toBeInstanceOf(ObjectUtilsError);
			expect((error as ObjectUtilsError).Code).toBe(ObjectUtilsError.Code.CIRCULAR_REFERENCE);
		}
	});

	it('still reports SERIALIZATION_FAILED for a BigInt', () => {
		try {
			ObjectHash({ n: BigInt(1) });
			expect.fail('should have thrown');
		} catch (error) {
			expect(error).toBeInstanceOf(ObjectUtilsError);
			expect((error as ObjectUtilsError).Code).toBe(ObjectUtilsError.Code.SERIALIZATION_FAILED);
		}
	});
});

describe('ObjectSetPropertyByPath: inherited intermediates', () => {
	it('writes an own copy instead of mutating a prototype-held object', () => {
		const proto = { shared: {} as Record<string, unknown> };
		const obj = Object.create(proto) as Record<string, unknown>;

		ObjectSetPropertyByPath(obj, 'shared.x', 1);

		expect(proto.shared).toEqual({});
		expect(Object.prototype.hasOwnProperty.call(obj, 'shared')).toBe(true);
		expect((obj.shared as Record<string, unknown>).x).toBe(1);
	});

	it('reuses own intermediates', () => {
		const obj = { a: { b: 1 } } as Record<string, unknown>;
		const inner = obj.a;

		ObjectSetPropertyByPath(obj, 'a.c', 2);

		expect(obj.a).toBe(inner);
		expect(inner).toEqual({ b: 1, c: 2 });
	});
});
