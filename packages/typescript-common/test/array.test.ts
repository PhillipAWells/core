import { describe, expect, it } from 'vitest';
import {
	ArrayChunk,
	ArrayCompact,
	ArrayContains,
	ArrayCountBy,
	ArrayDifference,
	ArrayFilter,
	ArrayFlatten,
	ArrayGroupBy,
	ArrayIntersection,
	ArrayPartition,
	ArrayRange,
	ArraySample,
	ArrayShuffle,
	ArraySortBy,
	ArrayZip,
	FilteredIterator,
	Unique,
} from '../src/index.js';

const none = null as unknown as never[];
const users = [
	{ id: 1, role: 'admin', profile: { city: 'Oslo' }, tags: ['a', 'b'] },
	{ id: 2, role: 'member', profile: { city: 'Rome' }, tags: ['c'] },
];

describe('ArrayChunk', () => {
	it('splits with a short last chunk', () => expect(ArrayChunk([1, 2, 3, 4, 5], 2)).toEqual([[1, 2], [3, 4], [5]]));
	it.each([0, -1, Number.NaN])('returns [] for size %s', (size) => expect(ArrayChunk([1, 2], size)).toEqual([]));
	it('returns [] for null', () => expect(ArrayChunk(none, 2)).toEqual([]));
});

describe('ArrayCompact, ArrayContains, Unique, ArrayFlatten', () => {
	it('removes only nullish values', () => expect(ArrayCompact([0, null, '', undefined, false])).toEqual([0, '', false]));
	it('compacts null to []', () => expect(ArrayCompact(none)).toEqual([]));
	it('tests a predicate', () => {
		expect(ArrayContains([1, 2, 3], (n) => n > 2)).toBe(true);
		expect(ArrayContains([1, 2, 3], (n) => n > 3)).toBe(false);
		expect(ArrayContains([] as number[], () => true)).toBe(false);
		expect(ArrayContains(none, () => true)).toBe(false);
	});
	it('deduplicates keeping first occurrence order', () => {
		expect(Unique([3, 1, 3, 2, 1])).toEqual([3, 1, 2]);
		expect(Unique(none)).toEqual([]);
	});
	it('flattens fully or to a depth', () => {
		expect(ArrayFlatten([1, [2, [3, [4]]]])).toEqual([1, 2, 3, 4]);
		expect(ArrayFlatten([1, [2, [3]]], 1)).toEqual([1, 2, [3]]);
		expect(ArrayFlatten(none)).toEqual([]);
	});
});

describe('grouping', () => {
	it('counts and groups by key', () => {
		expect(ArrayCountBy(['one', 'two', 'three'], (s) => s.length)).toEqual({ 3: 2, 5: 1 });
		expect(ArrayGroupBy(['one', 'two', 'three'], (s) => s.length)).toEqual({ 3: ['one', 'two'], 5: ['three'] });
		expect(ArrayCountBy(none, String)).toEqual({});
		expect(ArrayGroupBy(none, String)).toEqual({});
	});
	it('partitions', () => {
		expect(ArrayPartition([1, 2, 3, 4], (n) => n % 2 === 0)).toEqual([
			[2, 4],
			[1, 3],
		]);
		expect(ArrayPartition(none, () => true)).toEqual([[], []]);
	});
});

describe.each([
	['ArrayDifference', ArrayDifference, [{ id: 1 }]],
	['ArrayIntersection', ArrayIntersection, [{ id: 2 }]],
] as const)('%s with objects', (_name, operation, expected) => {
	const left = [{ id: 1 }, { id: 2 }];
	const right = [{ id: 2 }, { id: 3 }];
	it('uses keyFn', () => expect(operation(left, right, { keyFn: (x) => x.id })).toEqual(expected));
	it('uses a comparator', () => expect(operation(left, right, { comparator: (a, b) => a.id === b.id })).toEqual(expected));
	it('uses deep equality', () => expect(operation(left, right, { useDeepEqual: true })).toEqual(expected));
});

describe('set operations', () => {
	it('uses reference equality by default, also with empty options', () => {
		expect(ArrayDifference([1, 2, 3, 4], [2, 4])).toEqual([1, 3]);
		expect(ArrayDifference([1, 2], [2], {} as never)).toEqual([1]);
		expect(ArrayIntersection([1, 2, 3], [2, 3, 4])).toEqual([2, 3]);
		expect(ArrayIntersection([1, 2], [2], {} as never)).toEqual([2]);
	});
	it('handles missing and empty inputs', () => {
		const source = [1];
		expect(ArrayDifference(source, [])).toEqual([1]);
		expect(ArrayDifference(source, [])).not.toBe(source);
		expect(ArrayDifference(none, [1])).toEqual([]);
		expect(ArrayIntersection(none, [1])).toEqual([]);
		expect(ArrayIntersection([1], none)).toEqual([]);
	});
	it('iterates the shorter side for comparator and deep equality', () => {
		expect(ArrayIntersection([3, 2, 1], [1, 3], { useDeepEqual: true })).toEqual([1, 3]);
		expect(ArrayIntersection([3, 2, 1], [1, 3], { comparator: (a, b) => a === b })).toEqual([1, 3]);
	});
});

describe('ArrayFilter', () => {
	it('filters by predicate, property, nested path and array membership', () => {
		expect(ArrayFilter(users, (u) => u.id === 2)).toEqual([users[1]]);
		expect(ArrayFilter(users, { role: 'admin' })).toEqual([users[0]]);
		expect(ArrayFilter(users, { 'profile.city': 'Rome' })).toEqual([users[1]]);
		expect(ArrayFilter(users, { tags: 'b' })).toEqual([users[0]]);
		expect(ArrayFilter(none, {})).toEqual([]);
	});
});

describe('ArrayRange', () => {
	it.each([
		[0, 5, 1, [0, 1, 2, 3, 4]],
		[5, 0, -2, [5, 3, 1]],
		[0, 1, 0.25, [0, 0.25, 0.5, 0.75]],
		[0, 5, 0, []],
		[5, 0, 1, []],
		[0, 5, -1, []],
	])('ArrayRange(%s, %s, %s)', (start, end, step, expected) => expect(ArrayRange(start, end, step)).toEqual(expected));
	it('defaults the step to 1', () => expect(ArrayRange(1, 3)).toEqual([1, 2]));
});

describe('random helpers', () => {
	const zero = (): number => 0;
	it('samples one element', () => {
		expect(ArraySample([1, 2, 3], undefined as unknown as number, zero)).toEqual(1);
		expect([1, 2, 3]).toContain(ArraySample([1, 2, 3]));
		expect(ArraySample([])).toBeUndefined();
	});
	it('samples n without replacement and without mutating', () => {
		const source = [1, 2, 3];
		expect(ArraySample(source, 2, zero)).toEqual([1, 2]);
		expect(ArraySample(source, 10).sort()).toEqual(source);
		expect(ArraySample([] as number[], 2)).toEqual([]);
		expect(source).toEqual([1, 2, 3]);
	});
	it('shuffles a copy', () => {
		const source = [1, 2, 3];
		expect(ArrayShuffle(source, zero)).toEqual([2, 3, 1]);
		expect(ArrayShuffle(source).sort()).toEqual(source);
		expect(source).toEqual([1, 2, 3]);
		expect(ArrayShuffle(none)).toEqual([]);
	});
});

describe('ArraySortBy and ArrayZip', () => {
	it('sorts a copy in both directions', () => {
		const source = [2, 3, 1, 2];
		expect(ArraySortBy(source, (n) => n)).toEqual([1, 2, 2, 3]);
		expect(ArraySortBy(source, (n) => n, 'desc')).toEqual([3, 2, 2, 1]);
		expect(source).toEqual([2, 3, 1, 2]);
		expect(ArraySortBy(none, String)).toEqual([]);
	});
	it('zips to the shortest length', () => {
		expect(ArrayZip([1, 2, 3], ['a', 'b'])).toEqual([
			[1, 'a'],
			[2, 'b'],
		]);
		expect(ArrayZip()).toEqual([]);
		expect(ArrayZip([1], none)).toEqual([]);
	});
});

describe('FilteredIterator', () => {
	async function* source(): AsyncGenerator<{ n: number }> {
		yield { n: 1 };
		yield { n: 2 };
		yield { n: 3 };
	}
	const collect = async (iterator: AsyncIterable<{ n: number }>): Promise<number[]> => {
		const values: number[] = [];
		for await (const item of iterator) values.push(item.n);
		return values;
	};
	it('passes everything through without filters', async () => {
		expect(await collect(FilteredIterator(source()))).toEqual([1, 2, 3]);
		expect(await collect(FilteredIterator(source(), {}))).toEqual([1, 2, 3]);
	});
	it('applies the validator before the filter', async () => {
		expect(await collect(FilteredIterator(source(), { n: 2 }))).toEqual([2]);
		expect(await collect(FilteredIterator(source(), undefined, (x) => x.n > 1))).toEqual([2, 3]);
	});
});
