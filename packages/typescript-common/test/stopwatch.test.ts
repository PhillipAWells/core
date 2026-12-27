import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BaseError, Stopwatch, StopwatchEntry, StopwatchError } from '../src/index.js';

beforeEach(() => {
	vi.useFakeTimers();
	vi.setSystemTime(1000);
});
afterEach(() => vi.useRealTimers());
const advance = (ms: number): void => void vi.advanceTimersByTime(ms);

describe('Stopwatch', () => {
	it('is empty until started', () => {
		const watch = new Stopwatch();
		expect([watch.Running, watch.Stopped, watch.First, watch.Latest, watch.PausedAt]).toEqual([
			false,
			false,
			undefined,
			undefined,
			undefined,
		]);
		expect(watch.Elapsed.TotalMilliseconds).toBe(0);
		expect([watch.Stop(), watch.Pause(), watch.Resume()]).toEqual([undefined, undefined, undefined]);
	});
	it('can start immediately and does not start twice', () => {
		const watch = new Stopwatch(true);
		advance(10);
		expect(watch.Start()).toBe(watch.First);
		expect(watch.Entries).toHaveLength(1);
		expect(watch.Running).toBe(true);
		expect(watch.Elapsed.TotalMilliseconds).toBe(10);
	});
	it('stops once and then cannot resume', () => {
		const watch = new Stopwatch(true);
		advance(100);
		const stopped = watch.Stop();
		advance(100);
		expect(watch.Stop()).toBe(stopped);
		expect([watch.Stopped, watch.Running, watch.PausedAt, watch.Elapsed.TotalMilliseconds]).toEqual([true, false, 1100, 100]);
		expect(() => watch.Resume()).toThrow(StopwatchError);
	});
	it('pauses and resumes', () => {
		const watch = new Stopwatch(true);
		advance(50);
		expect(watch.Pause()).toBe(watch.First);
		advance(50);
		expect(watch.Elapsed.TotalMilliseconds).toBe(50);
		expect(watch.Running).toBe(false);
		expect(watch.Resume()?.timestamp).toBe(1100);
		expect(watch.Elapsed.TotalMilliseconds).toBe(100);
		expect(watch.Resume()).toBeUndefined();
	});
	it('records clicks and laps, then resets', () => {
		const watch = new Stopwatch();
		expect(watch.Lap().TotalMilliseconds).toBe(0);
		advance(30);
		expect(watch.Lap().TotalMilliseconds).toBe(30);
		advance(20);
		const click = watch.Click();
		expect([click.Elapsed.TotalMilliseconds, click.ElapsedTotal.TotalMilliseconds]).toEqual([20, 50]);
		expect(watch.Times).toHaveLength(3);
		expect(watch.Times).not.toBe(watch.Times);
		watch.Reset();
		expect([watch.Times, watch.Stopped]).toEqual([[], false]);
		expect([click.Elapsed.TotalMilliseconds, click.ElapsedTotal.TotalMilliseconds]).toEqual([0, 0]);
	});
});

describe('StopwatchEntry and StopwatchError', () => {
	it('reports no elapsed time without a stopwatch', () => {
		const entry = new StopwatchEntry(5);
		expect([entry.timestamp, entry.Elapsed.TotalMilliseconds, entry.ElapsedTotal.TotalMilliseconds]).toEqual([5, 0, 0]);
		expect(new StopwatchEntry(5, new Stopwatch()).Elapsed.TotalMilliseconds).toBe(0);
	});
	it('always carries the STOPWATCH_ERROR code', () => {
		const error = new StopwatchError('x', { code: 'other' });
		expect(error).toBeInstanceOf(BaseError);
		expect(error.Code).toBe('STOPWATCH_ERROR');
		expect(new StopwatchError('y').name).toBe('StopwatchError');
	});
});
