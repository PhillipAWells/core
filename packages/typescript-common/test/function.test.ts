import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Compose, Debounce, Memoize, Once, Pipe, Sleep, Throttle } from '../src/index.js';

describe('timed helpers', () => {
	beforeEach(() => {
		vi.useFakeTimers();
		vi.setSystemTime(10_000);
	});
	afterEach(() => vi.useRealTimers());

	it('debounces to the last call', () => {
		const fn = vi.fn();
		const debounced = Debounce(fn, 100);
		debounced(1);
		vi.advanceTimersByTime(99);
		debounced(2);
		vi.advanceTimersByTime(100);
		expect(fn.mock.calls).toEqual([[2]]);
	});
	it('cancels a pending debounce', () => {
		const fn = vi.fn();
		const debounced = Debounce(fn, 100);
		debounced();
		debounced.cancel();
		vi.advanceTimersByTime(200);
		expect(fn).not.toHaveBeenCalled();
	});
	it('throttles with a leading call and one trailing call using the latest arguments', () => {
		const fn = vi.fn();
		const throttled = Throttle(fn, 100);
		throttled(1);
		throttled(2);
		throttled(3);
		expect(fn.mock.calls).toEqual([[1]]);
		vi.advanceTimersByTime(100);
		expect(fn.mock.calls).toEqual([[1], [3]]);
	});
	it('runs immediately and drops the pending timer once the window has passed', () => {
		const fn = vi.fn();
		const throttled = Throttle(fn, 100);
		throttled(1);
		throttled(2);
		vi.setSystemTime(10_500);
		throttled(3);
		vi.advanceTimersByTime(500);
		expect(fn.mock.calls).toEqual([[1], [3]]);
	});
	it('sleeps for the given time', async () => {
		const done = vi.fn();
		const sleeping = Sleep(50).then(done);
		await vi.advanceTimersByTimeAsync(49);
		expect(done).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(1);
		await sleeping;
		expect(done).toHaveBeenCalled();
	});
});

describe('Memoize', () => {
	it('caches by serialized arguments', () => {
		const fn = vi.fn((a: number, b: number) => a + b);
		const memoized = Memoize(fn);
		expect(memoized(1, 2)).toBe(3);
		expect(memoized(1, 2)).toBe(3);
		expect(fn).toHaveBeenCalledTimes(1);
	});
	it('supports a key function and evicts the least recently used entry', () => {
		const fn = vi.fn((a: { id: number }) => a.id);
		const memoized = Memoize(fn, (a) => String(a.id), 1);
		memoized({ id: 1 });
		memoized({ id: 1 });
		memoized({ id: 2 });
		memoized({ id: 1 });
		expect(fn).toHaveBeenCalledTimes(3);
	});
});

describe('Once', () => {
	it('runs once, keeps this and returns the first result', () => {
		const fn = vi.fn(function (this: { base: number }, n: number) {
			return this.base + n;
		});
		const holder = { base: 10, run: Once(fn) };
		expect(holder.run(1)).toBe(11);
		expect(holder.run(2)).toBe(11);
		expect(fn).toHaveBeenCalledTimes(1);
	});
	it('rethrows the first error without retrying', () => {
		const error = new Error('nope');
		const fn = vi.fn(() => {
			throw error;
		});
		const once = Once(fn);
		expect(once).toThrow(error);
		expect(once).toThrow(error);
		expect(fn).toHaveBeenCalledTimes(1);
	});
});

describe('Compose and Pipe', () => {
	const double = (n: number): number => n * 2;
	const increment = (n: number): number => n + 1;
	it('applies right to left and left to right', () => {
		expect(Compose(double, increment)(3)).toBe(8);
		expect(Pipe(double, increment)(3)).toBe(7);
	});
	it('is the identity without functions', () => {
		expect(Compose()(3)).toBe(3);
		expect(Pipe()(3)).toBe(3);
	});
});
