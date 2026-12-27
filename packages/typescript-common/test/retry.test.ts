import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { WithRetry } from '../src/index.js';

beforeEach(() => {
	vi.useFakeTimers();
	// Math.random() of 0.5 means no jitter.
	vi.spyOn(Math, 'random').mockReturnValue(0.5);
});
afterEach(() => {
	vi.useRealTimers();
	vi.restoreAllMocks();
});

const failing = (times: number): (() => Promise<string>) => {
	let calls = 0;
	return vi.fn(async () => {
		if (calls++ < times) throw new Error(`fail ${calls}`);
		return 'ok';
	});
};

describe('WithRetry', () => {
	it('returns the first success without waiting', async () => {
		await expect(WithRetry(failing(0))).resolves.toBe('ok');
	});
	it('backs off exponentially up to the cap', async () => {
		const fn = failing(3);
		const result = WithRetry(fn, { initialDelay: 100, maxDelay: 300 });
		for (const [delay, calls] of [
			[100, 2],
			[200, 3],
			[300, 4],
		] as const) {
			await vi.advanceTimersByTimeAsync(delay - 1);
			expect(fn).toHaveBeenCalledTimes(calls - 1);
			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(calls);
		}
		await expect(result).resolves.toBe('ok');
	});
	it('throws the last error after the retries are used up', async () => {
		const result = expect(WithRetry(failing(10), { maxRetries: 2 })).rejects.toThrow('fail 3');
		await vi.runAllTimersAsync();
		await result;
	});
	it('wraps non-Error rejections when retries are exhausted', async () => {
		await expect(WithRetry(() => Promise.reject('text'), { maxRetries: 0 })).rejects.toEqual(new Error('text'));
	});
	it('rethrows the original value when onError declines', async () => {
		const onError = vi.fn().mockResolvedValue(false);
		await expect(WithRetry(() => Promise.reject('raw'), { onError })).rejects.toBe('raw');
		expect(onError).toHaveBeenCalledWith('raw', expect.objectContaining({ maxRetries: 3 }), 0);
	});
	it('never calls the function for a negative retry count', async () => {
		await expect(WithRetry(failing(0), { maxRetries: -1 })).rejects.toThrow(
			'WithRetry maxRetries must be a non-negative integer, received -1',
		);
	});
});
