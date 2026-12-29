import { describe, it, expect } from 'vitest';

import { FilteredIterator } from '../src/index.js';

describe('FilteredIterator', () => {
	/**
	 * Helper function to convert async iterator to array for testing.
	 */
	const collectAsync = async <T>(iter: AsyncIterable<T>): Promise<T[]> => {
		const result: T[] = [];
		for await (const item of iter) {
			result.push(item);
		}
		return result;
	};

	/**
	 * Helper function to convert an array to an async iterable.
	 */
	async function* toAsyncIterable<T>(arr: T[]): AsyncGenerator<T> {
		for (const item of arr) yield item;
	}

	it('should pass through all events when args is empty object', async () => {
		const data = [{ id: 1 }, { id: 2 }, { id: 3 }];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), {}));
		expect(result).toEqual(data);
	});

	it('should pass through all events when args is undefined', async () => {
		const data = [{ id: 1 }, { id: 2 }, { id: 3 }];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), undefined));
		expect(result).toEqual(data);
	});

	it('should filter based on ObjectFilter validation with args', async () => {
		const data = [
			{ name: 'alice', age: 30 },
			{ name: 'bob', age: 25 },
			{ name: 'charlie', age: 35 },
		];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), { age: 30 }));
		expect(result).toEqual([{ name: 'alice', age: 30 }]);
	});

	it('should filter with multiple filter criteria', async () => {
		const data = [
			{ name: 'alice', age: 30, active: true },
			{ name: 'alice', age: 25, active: false },
			{ name: 'bob', age: 30, active: true },
		];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), { name: 'alice', age: 30 }));
		expect(result).toEqual([{ name: 'alice', age: 30, active: true }]);
	});

	it('should reject objects via validator callback', async () => {
		const data = [{ id: 1 }, { id: 2 }, { id: 3 }];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), {}, (obj) => obj.id !== 2));
		expect(result).toEqual([{ id: 1 }, { id: 3 }]);
	});

	it('should apply both validator and filter criteria', async () => {
		const data = [
			{ id: 1, status: 'active' },
			{ id: 2, status: 'inactive' },
			{ id: 3, status: 'active' },
		];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), { status: 'active' }, (obj) => obj.id !== 3));
		expect(result).toEqual([{ id: 1, status: 'active' }]);
	});

	it('should work with null/undefined in filter criteria', async () => {
		const data = [
			{ id: 1, value: null },
			{ id: 2, value: undefined },
			{ id: 3, value: 'test' },
		];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), { value: null }));
		expect(result).toEqual([{ id: 1, value: null }]);
	});

	it('should return empty array when all items are filtered out', async () => {
		const data = [{ id: 1 }, { id: 2 }, { id: 3 }];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), { id: 999 }));
		expect(result).toEqual([]);
	});

	it('should return empty array when validator rejects all items', async () => {
		const data = [{ id: 1 }, { id: 2 }, { id: 3 }];
		const result = await collectAsync(FilteredIterator(toAsyncIterable(data), {}, () => false));
		expect(result).toEqual([]);
	});

	it('should handle async iterator input correctly', async () => {
		const asyncGen = async function* () {
			yield { id: 1 };
			yield { id: 2 };
			yield { id: 3 };
		};
		const result = await collectAsync(FilteredIterator(asyncGen(), { id: 2 }));
		expect(result).toEqual([{ id: 2 }]);
	});
});
