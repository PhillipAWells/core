import { describe, expect, it } from 'vitest';
import {
	ObjectClone,
	ObjectFlatten,
	ObjectFromKeyValuePairs,
	ObjectInvert,
	ObjectMerge,
	ObjectOmit,
	ObjectPick,
	ObjectSortKeys,
	ObjectToKeyValuePairs,
	TransformObject,
} from '../src/index.js';

const none = null as unknown as Record<string, unknown>;

describe('ObjectClone', () => {
	it('deep copies arrays, dates and plain objects', () => {
		const source = { a: [1, { b: 2 }], d: new Date(0), n: null, u: undefined, big: 1n };
		const copy = ObjectClone(source);
		expect(copy).toEqual(source);
		expect(copy.a).not.toBe(source.a);
		expect(copy.d).not.toBe(source.d);
	});
	it('allows shared references and null-prototype objects', () => {
		const shared = { x: 1 };
		const bare = Object.assign(Object.create(null) as object, { k: shared });
		expect(ObjectClone([shared, shared, bare])).toEqual([{ x: 1 }, { x: 1 }, { k: { x: 1 } }]);
	});
	it('drops dangerous keys and symbol properties', () => {
		const copy = ObjectClone({ prototype: 1, ok: 2, [Symbol('s')]: 3 });
		expect(Reflect.ownKeys(copy)).toEqual(['ok']);
	});
	it('throws on cycles', () => {
		const loop: unknown[] = [];
		loop.push(loop);
		expect(() => ObjectClone(loop)).toThrow(/Circular reference/);
	});
	it.each([
		[new Map(), 'Map'],
		[new (class Thing {})(), 'Thing'],
		[() => 1, 'function'],
		[Symbol('s'), 'symbol'],
	])('rejects unsupported values', (value, type) => expect(() => ObjectClone(value)).toThrow(`${type} objects are not supported`));
});

describe('TransformObject', () => {
	it('applies the transformer', () => expect(TransformObject({ a: 1 }, (o) => ({ b: o.a }))).toEqual({ b: 1 }));
	it('rejects non-objects', () => expect(() => TransformObject(none, (o) => o)).toThrow(/valid object/));
});

describe('ObjectMerge', () => {
	it('merges deeply, concatenates arrays and leaves the target alone', () => {
		const target = { a: { b: 1, c: [1] }, d: 1 };
		expect(ObjectMerge(target, { a: { b: 2, c: [2] } })).toEqual({ a: { b: 2, c: [1, 2] }, d: 1 });
		expect(target).toEqual({ a: { b: 1, c: [1] }, d: 1 });
	});
	it('ignores dangerous source keys', () => {
		const merged = ObjectMerge<Record<string, unknown>>({}, JSON.parse('{"__proto__":{"p":1},"ok":1}') as object);
		expect(Object.keys(merged)).toEqual(['ok']);
		expect(({} as { p?: number }).p).toBeUndefined();
	});
	it('returns the target for invalid input', () => {
		const target = { a: 1 };
		expect(ObjectMerge(target, none)).toBe(target);
		expect(ObjectMerge(none, target)).toBeNull();
	});
});

describe('shape helpers', () => {
	it('flattens with a separator, keeping arrays and dates', () => {
		const date = new Date(0);
		expect(ObjectFlatten({ a: { b: { c: 1 } }, d: [1], e: date, f: null })).toEqual({ 'a.b.c': 1, d: [1], e: date, f: null });
		expect(ObjectFlatten({ a: { b: 1 } }, '/')).toEqual({ 'a/b': 1 });
	});
	it('inverts keys and values', () => expect(ObjectInvert({ a: 'x', b: 'y' })).toEqual({ x: 'a', y: 'b' }));
	it('picks and omits', () => {
		const source = { a: 1, b: 2 };
		expect(ObjectPick(source, ['a', 'z' as 'a'])).toEqual({ a: 1 });
		expect(ObjectOmit(source, ['a'])).toEqual({ b: 2 });
		expect(source).toEqual({ a: 1, b: 2 });
		expect(ObjectPick(none, ['a'])).toEqual({});
		expect(ObjectOmit(none, ['a'])).toEqual({});
	});
	it('sorts keys and keeps non-enumerable properties', () => {
		const source = { b: 2, C: 3, a: 1 };
		Object.defineProperty(source, 'hidden', { value: 4, enumerable: false });
		const sorted = ObjectSortKeys(source);
		expect(Object.keys(sorted)).toEqual(['C', 'a', 'b']);
		expect((sorted as unknown as { hidden: number }).hidden).toBe(4);
	});
	it('returns non-objects unchanged from ObjectSortKeys', () => {
		const list = [2, 1] as unknown as Record<string, unknown>;
		expect(ObjectSortKeys(list)).toBe(list);
		expect(ObjectSortKeys(none)).toBeNull();
	});
	it('converts to and from pairs without prototype pollution', () => {
		const built = ObjectFromKeyValuePairs([
			['__proto__', 1],
			['a', 2],
		]);
		expect(ObjectToKeyValuePairs(built)).toEqual([
			['__proto__', 1],
			['a', 2],
		]);
		expect(Object.getPrototypeOf(built)).toBe(Object.prototype);
	});
});
