// Behaviour that changed in 4.0.0, with guards for what must keep working.
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
	ObjectHasCircularReference,
	StringEquals,
	BaseError,
	ArrayChunk,
	ArrayCountBy,
	ArrayFlatten,
	ArrayGroupBy,
	ArrayIntersection,
	ArrayRange,
	ArraySample,
	CountOccurrences,
	ElapsedTime,
	FilterObject,
	FormatString,
	IsHexString,
	IsInputSafe,
	JSON_DATE_SCHEMA,
	LRUCache,
	MapObject,
	MapObjectCached,
	Memoize,
	ObjectClone,
	ObjectDiff,
	ObjectEquals,
	ObjectFilter,
	ObjectFilterCached,
	ObjectFlatten,
	ObjectInvert,
	ObjectMerge,
	ObjectPick,
	ObjectSortKeys,
	PadString,
	SanitizeJsonSchema,
	SanitizePropertyKey,
	Stopwatch,
	TruncateString,
	type TTimeElapsedFormats,
	WithRetry,
} from '../src/index.js';

const INVALID = [-1, 1.5, Number.NaN];
const prototypeKeyed = (value: unknown): Record<string, unknown> => JSON.parse(`{"__proto__":${JSON.stringify(value)}}`);

afterEach(() => vi.useRealTimers());

describe('ArrayRange', () => {
	it.each([
		[0, 9, 4, [0, 4, 8]],
		[9, 0, -4, [9, 5, 1]],
		[0, -9, -4, [0, -4, -8]],
		[0, 1, 0.3, [0, 0.3, 0.6, 0.8999999999999999]],
		[1, 0, -0.3, [1, 0.7, 0.4, 0.10000000000000009]],
	])('ArrayRange(%s, %s, %s) stops short of the end', (start, end, step, expected) => {
		expect(ArrayRange(start, end, step)).toEqual(expected);
	});
	it('does not add the end value because of floating-point noise', () => {
		expect(ArrayRange(1, 1.3, 0.1)).toHaveLength(3);
		expect(ArrayRange(0, 0.3, 0.1)).toHaveLength(3);
		expect(ArrayRange(-1.3, -1, 0.1)).toHaveLength(3);
	});
	it('rejects an infinite range', () => expect(() => ArrayRange(0, Infinity)).toThrow(/infinite/));
});

describe('invalid sizes and counts throw', () => {
	it.each(INVALID)('%s', async (value) => {
		const message = /must be a non-negative integer|at least 1/;
		expect(() => ArraySample([1, 2, 3], value)).toThrow(message);
		expect(() => ArraySample([], value)).toThrow(message);
		expect(() => ArrayChunk([1, 2, 3], value)).toThrow(message);
		expect(() => ArrayFlatten([1], value)).toThrow(message);
		expect(() => new LRUCache(value)).toThrow(message);
		expect(() => PadString('a', value)).toThrow(message);
		expect(() => TruncateString('abc', value)).toThrow(message);
		expect(() => IsInputSafe('abc', value)).toThrow(message);
		expect(() => ElapsedTime.Format(1000, 'concise', { maxUnits: value })).toThrow(message);
		expect(() => new ElapsedTime(1000).HoursPadded(value)).toThrow(message);
		await expect(WithRetry(async () => 1, { maxRetries: value })).rejects.toThrow(message);
	});
	it('keeps infinity as "no limit"', () => {
		expect(ArrayChunk([1, 2], Infinity)).toEqual([[1, 2]]);
		expect(ArrayChunk([], Infinity)).toEqual([]);
		expect(new LRUCache(Infinity).size).toBe(0);
	});
});

describe('LRUCache with undefined', () => {
	it('evicts an undefined key', () => {
		const cache = new LRUCache<number | undefined, number>(1);
		cache.set(undefined, 1);
		cache.set(2, 2);
		expect([cache.size, cache.has(undefined)]).toEqual([1, false]);
	});
	it('refreshes an undefined value when read', () => {
		const cache = new LRUCache<string, number | undefined>(2);
		cache.set('a', undefined);
		cache.set('b', 2);
		cache.get('a');
		cache.set('c', 3);
		expect([cache.has('a'), cache.has('b')]).toEqual([true, false]);
	});
});

describe('any key is an ordinary key', () => {
	const keys = ['constructor', '__proto__', 'toString', 'constructor'];
	it('groups and counts', () => {
		const counts = ArrayCountBy(keys, (key) => key);
		const groups = ArrayGroupBy(keys, (key) => key);
		expect(Object.entries(counts)).toEqual([
			['constructor', 2],
			['__proto__', 1],
			['toString', 1],
		]);
		expect(Object.keys(groups)).toEqual(['constructor', '__proto__', 'toString']);
		expect(Object.getPrototypeOf(groups)).toBe(Object.prototype);
	});
	it('keeps __proto__ as an own property without changing prototypes', () => {
		const source = prototypeKeyed({ polluted: 1 });
		const results: object[] = [
			MapObject(source, (_key, value) => value),
			FilterObject(source, () => true),
			ObjectPick(source, ['__proto__']),
			ObjectInvert({ x: '__proto__' }),
			ObjectSortKeys(source),
			ObjectDiff({}, source).added,
		];
		for (const result of results) {
			expect(Object.hasOwn(result, '__proto__')).toBe(true);
			expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
		}
	});
	it('does not read inherited members as format parameters', () => {
		expect(FormatString('{constructor} {toString}', {})).toBe('{constructor} {toString}');
		expect(ElapsedTime.Format(61_000, 'constructor' as TTimeElapsedFormats)).toBe('1 min 1 sec');
	});
});

describe('checks apply to the value actually used', () => {
	it.each(['  __proto__ ', ' constructor', 'prototype\n'])('SanitizePropertyKey(%j)', (key) => {
		expect(SanitizePropertyKey(key)).toBeUndefined();
	});
	it('clones a plain object with an own constructor property, without that property', () => {
		expect(ObjectClone({ constructor: 1, a: 2 })).toEqual({ a: 2 });
	});
	it('rejects non-strings', () => {
		expect(IsHexString(123 as unknown as string)).toBe(false);
		expect(CountOccurrences('aaa', [] as unknown as string)).toBe(0);
		expect(CountOccurrences(['a'] as unknown as string, 'a')).toBe(0);
	});
});

describe('ObjectMerge with non-plain objects', () => {
	it('takes them whole from the source', () => {
		class Point {
			constructor(public x = 1) {}
		}
		const source = { date: new Date(1), map: new Map([[1, 2]]), set: new Set([1]), point: new Point(2), list: { a: 1 }, plain: [1] };
		const merged = ObjectMerge<Record<string, unknown>>(
			{ date: new Date(0), map: new Map([[3, 4]]), set: new Set([2]), point: new Point(), list: [1], plain: { b: 1 } },
			source,
		);
		for (const key of ['date', 'map', 'set', 'point'] as const) expect(merged[key]).toBe(source[key]);
		// Plain objects and arrays are copies without dangerous keys
		expect(merged).toMatchObject({ list: { a: 1 }, plain: [1] });
	});
});

describe('cached filter and map', () => {
	it('does not share results between different functions', () => {
		const filter = ObjectFilterCached<{ a: number }>();
		expect(filter({ a: 1 }, { a: (v: unknown) => v === 1 })).toBe(true);
		expect(filter({ a: 1 }, { a: (v: unknown) => v === 2 })).toBe(false);
		let base = 1;
		const make = (): ((key: 'a', value: number) => number) => {
			const captured = base++;
			return (_key, value) => value + captured;
		};
		const map = MapObjectCached<{ a: number }>();
		expect(map({ a: 1 }, make())).toEqual({ a: 2 });
		expect(map({ a: 1 }, make())).toEqual({ a: 3 });
	});
	it('does not share results between objects that only look alike as JSON', () => {
		const filter = ObjectFilterCached<Record<string, unknown>>();
		expect(filter({ a: Number.NaN }, { a: null })).toBe(false);
		expect(filter({ a: null }, { a: null })).toBe(true);
		expect(filter({ a: Number.NaN }, { a: null })).toBe(false);
		const map = MapObjectCached<Record<string, unknown>>();
		const kind = (_key: string, value: unknown): string => Object.prototype.toString.call(value);
		expect(map({ a: new Date(0) }, kind)).toEqual({ a: '[object Date]' });
		expect(map({ a: new Date(0).toISOString() }, kind)).toEqual({ a: '[object String]' });
	});
	it('computes class instances every time', () => {
		class Counter {
			public value = 0;
			declare public readonly next: number;
			constructor() {
				// An own getter, as criteria only match own properties
				Object.defineProperty(this, 'next', { enumerable: true, get: () => ++this.value });
			}
		}
		const filter = ObjectFilterCached<Counter>();
		const counter = new Counter();
		expect(filter(counter, { next: 1 })).toBe(true);
		expect(filter(new Counter(), { next: 1 })).toBe(true);
		expect(filter(counter, { next: 1 })).toBe(false);
	});
	it('memoizes by function identity and distinguishes values JSON merges', () => {
		const memoized = Memoize((value: unknown) => (typeof value === 'function' ? (value as () => unknown)() : String(value)));
		expect(memoized(() => 'a')).toBe('a');
		expect(memoized(() => 'b')).toBe('b');
		expect(memoized(undefined)).toBe('undefined');
		expect(memoized(null)).toBe('null');
		expect(memoized(Number.NaN)).toBe('NaN');
	});
});

describe('ObjectEquals by kind', () => {
	it.each([
		['maps', new Map([[1, 2]]), new Map()],
		['map values', new Map([[1, 2]]), new Map([[1, 3]])],
		['sets', new Set([1]), new Set([2])],
		['date and object', new Date(), {}],
		['regexp and object', /a/, {}],
		['typed arrays', new Uint8Array([1]), new Uint8Array([2])],
		['typed array kinds', new Uint8Array([1]), new Int8Array([1])],
		['buffers', new Uint8Array([1]).buffer, new Uint8Array([2]).buffer],
		['data views', new DataView(new Uint8Array([1]).buffer), new DataView(new Uint8Array([2]).buffer)],
		['boxed numbers', new Number(1), new Number(2)],
		['weak maps', new WeakMap(), new WeakMap()],
	])('tells %s apart', (_name, a, b) => expect(ObjectEquals(a, b)).toBe(false));
	it('matches maps and sets deeply in any order', () => {
		expect(
			ObjectEquals(
				new Map([
					[{ k: 1 }, [1]],
					[{ k: 2 }, [2]],
				]),
				new Map([
					[{ k: 2 }, [2]],
					[{ k: 1 }, [1]],
				]),
			),
		).toBe(true);
		expect(ObjectEquals(new Set([{ a: 1 }, 2]), new Set([2, { a: 1 }]))).toBe(true);
		expect(ObjectEquals(new Date(Number.NaN), new Date(Number.NaN))).toBe(true);
		expect(ObjectEquals(new Float64Array([Number.NaN]), new Float64Array([Number.NaN]))).toBe(true);
	});
	it('compares built-in filter values instead of matching any object', () => {
		expect(ObjectFilter({ d: new Date(1) }, { d: new Date(2) })).toBe(false);
		expect(ObjectFilter({ d: new Date(1) }, { d: new Date(1) })).toBe(true);
	});
	it('keeps built-ins as values when flattening', () => {
		const value = { m: new Map(), s: new Set(), r: /a/ };
		expect(ObjectFlatten(value)).toEqual(value);
	});
	it('keeps the first array items in deep intersections', () => {
		const first = [{ id: 1 }, { id: 2 }, { id: 3 }];
		const result = ArrayIntersection(first, [{ id: 3 }, { id: 1 }], { useDeepEqual: true });
		expect(result).toHaveLength(2);
		expect(result[0]).toBe(first[0]);
		expect(result[1]).toBe(first[2]);
	});
});

describe('JSON_DATE_SCHEMA', () => {
	it.each(['junk', 'foo 1', '1', '2024', '2024-02-30', '2024-13-01', '2024-01-01T25:00:00Z', 'March 1, 2024'])('rejects %j', (text) => {
		expect(JSON_DATE_SCHEMA.safeParse(text).success).toBe(false);
	});
	it.each(['2024-02-29', '2024-01-15T10:30Z', '2024-01-15 10:30:00.123456+05:30', '+010000-01-01T00:00:00.000Z'])('accepts %j', (text) => {
		expect(JSON_DATE_SCHEMA.parse(text)).toBeInstanceOf(Date);
	});
});

describe('Stopwatch', () => {
	const start = (): Stopwatch => {
		vi.useFakeTimers();
		vi.setSystemTime(0);
		return new Stopwatch(true);
	};
	it('leaves paused time out of every measurement', () => {
		const watch = start();
		vi.setSystemTime(10);
		watch.Pause();
		vi.setSystemTime(50);
		watch.Pause();
		vi.setSystemTime(110);
		const resumed = watch.Resume()!;
		expect([watch.Elapsed.TotalMilliseconds, resumed.ElapsedTotal.TotalMilliseconds]).toEqual([10, 10]);
		vi.setSystemTime(115);
		expect(watch.Lap().TotalMilliseconds).toBe(5);
		expect(watch.Elapsed.TotalMilliseconds).toBe(15);
		watch.Reset();
		watch.Start();
		vi.setSystemTime(120);
		expect(watch.Elapsed.TotalMilliseconds).toBe(5);
	});
	it('can be stopped while paused, after which it cannot resume', () => {
		const watch = start();
		vi.setSystemTime(10);
		watch.Pause();
		vi.setSystemTime(30);
		const stop = watch.Stop()!;
		expect([watch.Stopped, watch.Elapsed.TotalMilliseconds, stop.ElapsedTotal.TotalMilliseconds]).toEqual([true, 10, 10]);
		expect(watch.Times).toHaveLength(2);
		expect(() => watch.Resume()).toThrow(/stopped/);
	});
	it('does not move the stop time when paused afterwards', () => {
		const watch = start();
		vi.setSystemTime(10);
		watch.Stop();
		vi.setSystemTime(20);
		watch.Pause();
		expect(watch.PausedAt).toBe(10);
	});
});

describe('ElapsedTime', () => {
	it.each<[number, TTimeElapsedFormats, string]>([
		[3_605_000, 'time', '1:00'],
		[3_600_000, 'time', '1:00'],
		[90_000, 'time', '0:01'],
		[93_780_000, 'time', '26:03'],
		[3_605_000, 'timeWithSeconds', '1:00:05'],
		[5_000, 'timeWithSeconds', '0:00:05'],
		[0, 'timeWithSeconds', '0:00:00'],
		[-65_000, 'time', '-0:01'],
	])('%s as %s is %s', (ms, format, expected) => expect(ElapsedTime.Format(ms, format)).toBe(expected));
	it('applies string labels to clock formats', () => {
		expect(ElapsedTime.Format(3_660_000, 'time', { unitLabels: { hour: 'h', minute: 'm' } })).toBe('1h1m');
	});
	it('applies custom labels in long', () => {
		expect(ElapsedTime.Format(1000, 'long', { unitLabels: { second: 'x' } })).toBe('1 x');
		expect(ElapsedTime.Format(62_000, 'long', { unitLabels: { second: (n) => `s${n}` } })).toBe('1 minute 2 s2');
		expect(ElapsedTime.Format(61_000, 'long', { unitLabels: { minute: ' minutos' } })).toBe('1 minutos 1 second');
		expect(ElapsedTime.Format(0, 'long', { unitLabels: { second: 's' } })).toBe('0 s');
	});
	it.each<[TTimeElapsedFormats, string]>([
		['concise', '1 M 1s'],
		['short', '1 M 1sec'],
		['medium', '1 M 1 sec'],
	])('uses the default label for units missing from custom labels in %s', (format, expected) => {
		expect(ElapsedTime.Format(61_000, format, { unitLabels: { minute: 'M' } })).toBe(expected);
	});
	it('takes maxUnits 0 as no limit of its own', () => expect(ElapsedTime.Format(1000, 'long', { maxUnits: 0 })).toBe('1 second'));
});

describe('PadString', () => {
	it('never exceeds the requested length', () => {
		expect(PadString('a', 4, 'xy')).toBe('axyx');
		expect(PadString('a', 4, 'xy', false)).toBe('xyxa');
	});
});

describe('ObjectMerge dangerous keys', () => {
	const hostile = () => JSON.parse('{"a":{"__proto__":{"p":1},"constructor":2,"list":[{"prototype":3,"k":1}]}}') as object;
	it('drops them from nested source objects without a target counterpart', () => {
		expect(ObjectMerge({}, hostile())).toStrictEqual({ a: { list: [{ k: 1 }] } });
		expect(ObjectMerge({ a: { list: [] } }, hostile())).toStrictEqual({ a: { list: [{ k: 1 }] } });
		expect(ObjectMerge<object>([1], [{ constructor: 2, k: 1 }])).toStrictEqual([1, { k: 1 }]);
	});
	it('does not spread a non-plain top-level target', () => {
		const date = new Date(0);
		expect(ObjectMerge<object>(date, {})).toStrictEqual({});
		expect(ObjectMerge<object>(date, new Date(5))).toEqual(new Date(5));
		expect(ObjectMerge<object>(new Map([['a', 1]]), { b: 2 })).toStrictEqual({ b: 2 });
	});
	it('ends on cycles', () => {
		const target: Record<string, unknown> = {};
		target.self = target;
		const source: Record<string, unknown> = { list: [] as unknown[] };
		source.self = source;
		(source.list as unknown[]).push(source);
		const merged = ObjectMerge(target, source) as { self: unknown; list: [{ list: unknown }] };
		expect(merged.self).toBe(merged);
		expect(merged.list[0].list).toBe(merged.list);
	});
});

describe('WithRetry delays', () => {
	afterEach(() => {
		vi.useRealTimers();
		vi.restoreAllMocks();
	});
	it.each([
		['with jitter', { initialDelay: 1000, maxDelay: 1000 }, 1000],
		['with no initial delay', { initialDelay: 0, backoffMultiplier: 1e308 }, 0],
	])('stays within the limit %s', async (_name, config, expected) => {
		vi.spyOn(Math, 'random').mockReturnValue(1);
		const timer = vi.spyOn(globalThis, 'setTimeout').mockImplementation(((done: () => void) => done()) as never);
		await expect(WithRetry(() => Promise.reject(new Error('x')), { ...config, maxRetries: 3 })).rejects.toThrow('x');
		expect(timer.mock.calls.at(-1)![1]).toBe(expected);
	});
	it('splits a delay beyond the timer range instead of shortening it', async () => {
		const timer = vi.spyOn(globalThis, 'setTimeout').mockImplementation(((done: () => void) => done()) as never);
		await expect(
			WithRetry(() => Promise.reject(new Error('x')), { initialDelay: 2 ** 32, maxDelay: Infinity, maxRetries: 1, jitterFactor: 0 }),
		).rejects.toThrow('x');
		expect(timer.mock.calls.map((call) => call[1])).toEqual([2 ** 31 - 1, 2 ** 31 - 1, 2]);
	});

	it.each([
		{ initialDelay: -1 },
		{ initialDelay: Number.NaN },
		{ initialDelay: Infinity },
		{ maxDelay: -1 },
		{ maxDelay: Number.NaN },
		{ maxDelay: '5' as never },
		{ backoffMultiplier: -2 },
		{ backoffMultiplier: Infinity },
	])('rejects %o', async (config) => {
		const fn = vi.fn(() => Promise.resolve(1));
		await expect(WithRetry(fn, config)).rejects.toThrow('non-negative number');
		expect(fn).not.toHaveBeenCalled();
	});
});

describe('ObjectEquals cycles, errors and classes', () => {
	const ring = (value: number) => {
		const node: Record<string, unknown> = { value };
		node.self = node;
		node.set = new Set([node]);
		node.map = new Map([[node, node]]);
		return node;
	};
	it('compares cyclic structures', () => {
		expect(ObjectEquals(ring(1), ring(1))).toBe(true);
		expect(ObjectEquals(ring(1), ring(2))).toBe(false);
	});
	it('forgets the assumptions of a failed match', () => {
		const pair = (first: number, second: number) => new Set([{ n: first }, { n: second }]);
		expect(ObjectEquals([pair(1, 2), pair(3, 4)], [pair(2, 1), pair(4, 3)])).toBe(true);
		expect(ObjectEquals(pair(1, 2), pair(2, 3))).toBe(false);
	});
	it('compares errors by name, message and cause', () => {
		expect(ObjectEquals(new Error('a'), new Error('a'))).toBe(true);
		expect(ObjectEquals(new Error('a'), new Error('b'))).toBe(false);
		expect(ObjectEquals(new Error('a', { cause: 1 }), new Error('a', { cause: 2 }))).toBe(false);
		expect(ObjectEquals(Object.assign(new Error('a'), { name: 'X' }), new Error('a'))).toBe(false);
		expect(ObjectEquals(new AggregateError([1], 'a'), new AggregateError([2], 'a'))).toBe(false);
		expect(ObjectEquals(new BaseError('a', { code: 'x' }), new BaseError('a', { code: 'y' }))).toBe(false);
	});
	it('tells classes apart', () => {
		class A {
			k = 1;
		}
		class B {
			k = 1;
		}
		expect(ObjectEquals(new A(), new A())).toBe(true);
		expect(ObjectEquals(new A(), new B())).toBe(false);
		expect(ObjectEquals(new A(), { k: 1 })).toBe(false);
		expect(ObjectEquals(Object.assign(Object.create(null), { k: 1 }), { k: 1 })).toBe(true);
	});
	it('accepts built-ins of another realm', async () => {
		const { runInNewContext } = await import('node:vm');
		expect(ObjectEquals(runInNewContext('[1, new Date(0)]'), [1, new Date(0)])).toBe(true);
	});
});

describe('remaining argument handling', () => {
	it('finds cycles inside maps and sets', () => {
		const set = new Set<unknown>();
		set.add({ set });
		const map = new Map<unknown, unknown>();
		map.set('a', [map]);
		const shared = {};
		expect(ObjectHasCircularReference(set)).toBe(true);
		expect(ObjectHasCircularReference(map)).toBe(true);
		expect(ObjectHasCircularReference([new Set([shared]), new Map([[shared, shared]])])).toBe(false);
	});
	it('compares non-strings without case', () => {
		expect(StringEquals(1 as never, '1', true)).toBe(false);
		expect(StringEquals(null as never, null as never, true)).toBe(true);
		expect(StringEquals(undefined as never, 'a', true)).toBe(false);
	});
	it.each([
		[Number.NaN, 5, 1],
		[0, Number.NaN, 1],
		[0, 5, Number.NaN],
	])('rejects ArrayRange(%s, %s, %s)', (start, end, step) => expect(() => ArrayRange(start, end, step)).toThrow('must be numbers'));
	it.each([Number.NaN, Infinity, -Infinity])('rejects ElapsedTime of %s', (value) => {
		expect(() => new ElapsedTime(value)).toThrow('finite number');
		expect(() => {
			new ElapsedTime(0).TotalMilliseconds = value;
		}).toThrow('finite number');
	});
	it('drops dangerous keys from JSON schemas', () => {
		const schema = JSON.parse('{"__proto__":1,"constructor":2,"properties":{"prototype":{},"name":{}}}') as object;
		expect(SanitizeJsonSchema(schema)).toStrictEqual({ properties: { name: {} } });
	});
});
