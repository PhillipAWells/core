import { describe, expect, it, vi } from 'vitest';
import {
	CreateJsonCircularReplacer,
	DEFAULT_CACHED_OBJECT_MAX_SIZE,
	FilterObject,
	IsObject,
	MapObject,
	MapObjectCached,
	ObjectDiff,
	ObjectEquals,
	ObjectFilter,
	ObjectFilterCached,
	ObjectHasCircularReference,
	ObjectHash,
} from '../src/index.js';

const none = null as unknown as Record<string, unknown>;
const cycle = (): Record<string, unknown> => {
	const value: Record<string, unknown> = { a: 1 };
	value['self'] = value;
	return value;
};

describe('ObjectEquals', () => {
	const symbol = Symbol('s');
	it.each([
		[Number.NaN, Number.NaN],
		[new Date(5), new Date(5)],
		[/a/g, /a/g],
		[
			[1, [2]],
			[1, [2]],
		],
		[
			{ a: { b: 1 }, [symbol]: 1 },
			{ a: { b: 1 }, [symbol]: 1 },
		],
	])('treats %o and %o as equal', (a, b) => expect(ObjectEquals(a, b)).toBe(true));
	it.each([
		[1, '1'],
		[null, {}],
		['a', 'b'],
		[new Date(1), new Date(2)],
		[/a/, /b/],
		[[1], [1, 2]],
		[[1], [2]],
		[[1], { 0: 1 }],
		[{ a: 1 }, { b: 1 }],
		[{ a: 1 }, { a: 2 }],
		[{ a: 1 }, {}],
		[{ [symbol]: 1 }, {}],
		[{ [symbol]: 1 }, { [Symbol('s')]: 1 }],
		[{ [symbol]: 1 }, { [symbol]: 2 }],
	])('treats %o and %o as different', (a, b) => expect(ObjectEquals(a, b)).toBe(false));
});

describe('ObjectFilter', () => {
	const item = { name: 'Ann', score: Number.NaN, tags: ['x', 'Y'], nested: { a: 1, b: 2 }, list: [{ id: 1 }] };

	it.each<[Record<string, unknown>, boolean]>([
		[{}, true],
		[{ name: 'Ann' }, true],
		[{ name: 'ann' }, false],
		[{ missing: undefined }, false],
		[{ score: Number.NaN }, true],
		[{ name: (v: unknown) => v === 'Ann' }, true],
		[{ tags: 'x' }, true],
		[{ tags: ['Y', 'x'] }, true],
		[{ tags: ['z'] }, false],
		[{ nested: { a: 1 } }, true],
		[{ 'nested.b': 2 }, true],
		[{ 'nested.b': 3 }, false],
		[{ 'nested.c': 1 }, false],
		[{ list: { id: 1 } }, true],
		[{ list: [{ id: 1 }] }, true],
		[{ list: [{ id: 2 }] }, false],
	])('matches %o: %s', (filter, expected) => expect(ObjectFilter(item, filter)).toBe(expected));

	it('can ignore case', () => {
		const options = { caseInsensitiveStrings: true };
		expect(ObjectFilter(item, { name: 'ann' }, options)).toBe(true);
		expect(ObjectFilter(item, { tags: 'y' }, options)).toBe(true);
		expect(ObjectFilter(item, { tags: ['X'] }, options)).toBe(true);
	});
	it('can use deep equality and validate paths', () => {
		expect(ObjectFilter({ d: new Date(1) }, { d: new Date(1) })).toBe(true);
		expect(ObjectFilter({ v: 1n }, { v: 1n }, { useDeepEqual: true })).toBe(true);
		expect(ObjectFilter(item, { 'nested.__proto__': 1 }, { validatePaths: true })).toBe(false);
	});
});

describe('FilterObject and MapObject', () => {
	it('filters and maps own properties', () => {
		const source = Object.assign(Object.create({ inherited: 1 }) as object, { a: 1, b: 2 });
		expect(FilterObject(source, (key) => key !== ('a' as never))).toEqual({ b: 2 });
		expect(MapObject(source, (key, value) => `${String(key)}${String(value)}`)).toEqual({ a: 'a1', b: 'b2' });
		expect(FilterObject(none, () => true)).toEqual({});
		expect(MapObject(none, () => 1)).toEqual({});
	});
	it('checks for plain object-like values', () => {
		expect(IsObject({})).toBe(true);
		expect(IsObject([])).toBe(false);
		expect(IsObject(null)).toBe(false);
		expect(IsObject('x')).toBe(false);
	});
});

describe('cached variants', () => {
	it('caches filter results by filter and object', () => {
		const filter = ObjectFilterCached<{ a: number }>({ maxCacheSize: 2 });
		expect(filter({ a: 1 }, { a: 1 })).toBe(true);
		expect(filter({ a: 1 }, { a: 1 })).toBe(true);
		expect(filter({ a: 2 }, { a: 1 })).toBe(false);
		expect(filter(none as never, {})).toBe(false);
		expect(filter({ a: 1 }, none)).toBe(true);
		expect(DEFAULT_CACHED_OBJECT_MAX_SIZE).toBe(1000);
	});
	it('computes directly for circular objects and rethrows other hash errors', () => {
		const filter = ObjectFilterCached();
		expect(filter(cycle(), { a: 1 })).toBe(true);
		expect(() => filter({ n: 1n }, { a: 1 })).toThrow(/Cannot hash object/);
	});
	it('caches mapping results by mapper key', () => {
		const map = MapObjectCached<{ a: number }>();
		const mapper = vi.fn((_key: 'a', value: number) => value * 2);
		expect(map({ a: 1 }, mapper, 'double')).toEqual({ a: 2 });
		expect(map({ a: 1 }, mapper, 'double')).toEqual({ a: 2 });
		expect(map({ a: 1 }, mapper)).toEqual({ a: 2 });
		expect(mapper).toHaveBeenCalledTimes(2);
		expect(map(none as never, mapper)).toEqual({});
	});
	it('maps circular objects without caching and rethrows other hash errors', () => {
		const map = MapObjectCached<Record<string, unknown>>();
		expect(Object.keys(map(cycle(), () => 0))).toEqual(['a', 'self']);
		expect(() => map({ n: 1n }, () => 0)).toThrow(/Cannot hash object/);
	});
});

describe('ObjectHash', () => {
	it('is a stable 16 character hex string', () => {
		expect(ObjectHash({ a: 1 })).toMatch(/^[\da-f]{16}$/);
		expect(ObjectHash({ a: 1 })).toBe(ObjectHash({ a: 1 }));
		expect(ObjectHash({ a: 1 })).not.toBe(ObjectHash({ a: 2 }));
	});
	it('accepts a custom hash function', () => expect(ObjectHash([1], (data) => data)).toBe('[1]'));
	it('reports unhashable values', () => {
		expect(() => ObjectHash(cycle())).toThrow('circular references');
		expect(() => ObjectHash(1n)).toThrow('JSON.stringify failed');
		expect(() => ObjectHash(undefined)).toThrow('returned undefined');
	});
});

describe('ObjectDiff', () => {
	it('lists added, removed and changed keys', () => {
		expect(ObjectDiff({ a: 1, b: 2, c: [1] }, { b: 3, c: [1], d: 4 })).toEqual({
			added: { d: 4 },
			removed: { a: 1 },
			changed: { b: { from: 2, to: 3 } },
		});
	});
});

describe('circular references', () => {
	it('detects cycles but not shared references', () => {
		const shared = {};
		const list: unknown[] = [];
		list.push(list);
		expect(ObjectHasCircularReference(cycle())).toBe(true);
		expect(ObjectHasCircularReference(list)).toBe(true);
		expect(ObjectHasCircularReference({ a: shared, b: [shared, shared] })).toBe(false);
		expect(ObjectHasCircularReference(1)).toBe(false);
	});
	it('replaces only back references when stringifying', () => {
		const shared = { x: 1 };
		const value = { a: shared, b: shared, loop: cycle() };
		expect(JSON.parse(JSON.stringify(value, CreateJsonCircularReplacer()))).toEqual({
			a: { x: 1 },
			b: { x: 1 },
			loop: { a: 1, self: '[Circular]' },
		});
		expect(JSON.stringify(cycle(), CreateJsonCircularReplacer('*'))).toBe('{"a":1,"self":"*"}');
	});
});
