import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Debounce, KeyedThrottle, Sleep, Throttle, WithRetry } from '../src/index.js';

const LIMIT = 2 ** 31 - 1;
const LONG = LIMIT * 2 + 1000;

describe('delays beyond the timer range', () => {
	beforeEach(() => {
		vi.useFakeTimers();
		vi.setSystemTime(1_000_000);
	});
	afterEach(() => vi.useRealTimers());

	it('Sleep waits the whole delay', async () => {
		const done = vi.fn();
		void Sleep(LONG).then(done);
		await vi.advanceTimersByTimeAsync(LONG - 1);
		expect(done).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(1);
		expect(done).toHaveBeenCalledOnce();
	});

	it('Sleep(Infinity) ends only when aborted', async () => {
		const controller = new AbortController();
		const settled = vi.fn();
		const sleeping = Sleep(Infinity, controller.signal).then(settled, settled);
		await vi.advanceTimersByTimeAsync(LIMIT * 3);
		expect(settled).not.toHaveBeenCalled();
		controller.abort(new Error('stop'));
		await sleeping;
		expect(settled).toHaveBeenCalledWith(new Error('stop'));
		expect(vi.getTimerCount()).toBe(0);
	});

	it.each([-1, Number.NaN, '5' as unknown as number])('Sleep rejects %s', async (ms) => {
		await expect(Sleep(ms)).rejects.toThrow('Sleep ms');
	});

	it('Debounce waits the whole delay', () => {
		const call = vi.fn();
		const debounced = Debounce(call, LONG);
		debounced();
		vi.advanceTimersByTime(LONG - 1);
		expect(call).not.toHaveBeenCalled();
		vi.advanceTimersByTime(1);
		expect(call).toHaveBeenCalledOnce();
		debounced();
		vi.advanceTimersByTime(LIMIT);
		debounced.cancel();
		expect(vi.getTimerCount()).toBe(0);
	});

	it.each([LONG, Infinity])('Throttle and KeyedThrottle call at once, then hold for %s', (ms) => {
		const single = vi.fn();
		const keyed = vi.fn();
		const throttled = Throttle(single, ms);
		const byKey = KeyedThrottle(keyed, ms);
		for (let i = 0; i < 2; i++) {
			throttled();
			byKey('a');
		}
		vi.advanceTimersByTime(LONG - 1);
		expect(single).toHaveBeenCalledTimes(1);
		expect(keyed).toHaveBeenCalledTimes(1);
		vi.advanceTimersByTime(1);
		expect(single).toHaveBeenCalledTimes(ms === LONG ? 2 : 1);
		expect(keyed).toHaveBeenCalledTimes(ms === LONG ? 2 : 1);
		throttled.cancel();
		byKey.cancel();
	});

	it('WithRetry waits the whole delay and the whole timeout', async () => {
		const call = vi.fn(() => Promise.reject(new Error('x')));
		const retried = WithRetry(call, { maxRetries: 1, initialDelay: LONG, maxDelay: Infinity, jitterFactor: 0 }).catch(() => 'failed');
		await vi.advanceTimersByTimeAsync(LONG - 1);
		expect(call).toHaveBeenCalledTimes(1);
		await vi.advanceTimersByTimeAsync(1);
		expect(await retried).toBe('failed');
		expect(call).toHaveBeenCalledTimes(2);

		const settled = vi.fn();
		const timed = WithRetry(() => new Promise(() => {}), { maxRetries: 0, timeoutMs: LONG }).catch(settled);
		await vi.advanceTimersByTimeAsync(LONG - 1);
		expect(settled).not.toHaveBeenCalled();
		await vi.advanceTimersByTimeAsync(1);
		await timed;
		expect(settled).toHaveBeenCalledOnce();
	});
});
