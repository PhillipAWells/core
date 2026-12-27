import { afterEach, describe, expect, it, vi } from 'vitest';

import {
	CircuitBreaker,
	KeyedThrottle,
	LRUCache,
	Once,
	RetryTimeoutError,
	RunWithCompositeDeadline,
	Sleep,
	WithRetry,
} from '../src/index.js';

afterEach(() => {
	vi.restoreAllMocks();
	vi.useRealTimers();
});

function deferred(): { promise: Promise<void>; resolve: () => void; reject: (error: Error) => void } {
	let resolve!: () => void;
	let reject!: (error: Error) => void;
	const promise = new Promise<void>((res, rej) => {
		resolve = res;
		reject = rej;
	});
	return { promise, resolve, reject };
}

const never = (): Promise<never> => new Promise<never>(() => {});

describe('KeyedThrottle arguments', () => {
	it('passes the key to fn, then the other arguments, on leading and trailing calls', () => {
		vi.useFakeTimers();
		const seen: [string, number][] = [];
		const touch = KeyedThrottle((id: string, size: number) => seen.push([id, size]), 100);
		touch('a', 1);
		touch('a', 2);
		touch('b', 3);
		vi.advanceTimersByTime(100);
		expect(seen).toEqual([
			['a', 1],
			['b', 3],
			['a', 2],
		]);
	});
});

describe('CircuitBreaker and calls that are out of date', () => {
	it('ignores a success that started before the circuit opened', async () => {
		const breaker = new CircuitBreaker({ failureThreshold: 1, resetTimeoutMs: 0 });
		const slow = deferred();
		const pending = breaker.Execute(() => slow.promise);
		await expect(breaker.Execute(() => Promise.reject(new Error('down')))).rejects.toThrow('down');
		expect(breaker.State).toBe('halfOpen');
		slow.resolve();
		await pending;
		expect(breaker.State).toBe('halfOpen');
	});

	it('ignores a failure that started before Reset()', async () => {
		const breaker = new CircuitBreaker({ failureThreshold: 1 });
		const slow = deferred();
		const pending = breaker.Execute(() => slow.promise);
		breaker.Reset();
		slow.reject(new Error('late'));
		await expect(pending).rejects.toThrow('late');
		expect(breaker.State).toBe('closed');
	});
});

describe('WithRetry timeouts', () => {
	it('keeps the process alive while an attempt is awaited', async () => {
		const spy = vi.spyOn(globalThis, 'setTimeout');
		const running = WithRetry(never, { timeoutMs: 20, maxRetries: 0 }).catch((error: unknown) => error);
		const handles = spy.mock.results.map((result) => result.value as { hasRef(): boolean });
		expect(handles.map((handle) => handle.hasRef())).toEqual([true]);
		expect(await running).toBeInstanceOf(RetryTimeoutError);
	});

	it.each(['rejects', 'resolves'])('reports a timeout when fn %s as soon as it is aborted', async (how) => {
		const attempt = (signal: AbortSignal): Promise<string> =>
			new Promise((resolve, reject) => {
				signal.addEventListener('abort', () => (how === 'rejects' ? reject(new Error('cooperative')) : resolve('partial')));
			});
		await expect(WithRetry(attempt, { timeoutMs: 20, maxRetries: 0 })).rejects.toBeInstanceOf(RetryTimeoutError);
	});
});

describe('WithRetry signal', () => {
	const reason = new Error('stop');

	it('does not call fn when already aborted', async () => {
		const fn = vi.fn(never);
		await expect(WithRetry(fn, { signal: AbortSignal.abort(reason) })).rejects.toBe(reason);
		expect(fn).not.toHaveBeenCalled();
	});

	it('ends a backoff wait and bypasses the fallback', async () => {
		const controller = new AbortController();
		const fn = vi.fn(() => Promise.reject(new Error('down')));
		const running = WithRetry(fn, { signal: controller.signal, initialDelay: 60_000, fallback: 'spare' as never });
		await Sleep(10);
		controller.abort(reason);
		await expect(running).rejects.toBe(reason);
		expect(fn).toHaveBeenCalledTimes(1);
	});

	it.each([undefined, 60_000])('ends the running attempt and aborts its signal (timeoutMs %s)', async (timeoutMs) => {
		const controller = new AbortController();
		let seen: AbortSignal | undefined;
		const running = WithRetry(
			(signal) => {
				seen = signal;
				return never();
			},
			{ signal: controller.signal, timeoutMs },
		);
		controller.abort(reason);
		await expect(running).rejects.toBe(reason);
		expect(seen?.aborted).toBe(true);
	});

	it('keeps the budget of RunWithCompositeDeadline', async () => {
		vi.useFakeTimers();
		const deadline = RunWithCompositeDeadline({ perAttemptTimeoutMs: 50, maxAttempts: 5, maxTotalBudgetMs: 120 });
		let attempts = 0;
		let outcome: unknown;
		void WithRetry(
			() => {
				attempts++;
				return never();
			},
			{ timeoutMs: 50, maxRetries: 4, initialDelay: 10, jitterFactor: 0, signal: deadline.overallController.signal },
		).catch((error: unknown) => (outcome = error));
		await vi.advanceTimersByTimeAsync(120);
		expect(outcome).toBe(deadline.overallController.signal.reason);
		expect(attempts).toBe(2);
		deadline.cleanup();
	});
});

describe('LRUCache onEvict', () => {
	it('cannot push the cache over capacity by calling set()', () => {
		const cache: LRUCache<string, number> = new LRUCache<string, number>(2, {
			onEvict: (key) => {
				if (key === 'a') cache.set('x', 0);
			},
		});
		cache.set('a', 1);
		cache.set('b', 2);
		cache.set('c', 3);
		expect(cache.size).toBe(2);
	});

	it('does not lose the new value when it throws', () => {
		const cache = new LRUCache<string, number>(1, {
			onEvict: () => {
				throw new Error('teardown');
			},
		});
		cache.set('a', 1);
		expect(() => cache.set('b', 2)).toThrow('teardown');
		expect(cache.get('b')).toBe(2);
		expect(cache.size).toBe(1);
	});

	it('is told about an expired entry that is overwritten', () => {
		vi.useFakeTimers();
		const onEvict = vi.fn();
		const cache = new LRUCache<string, number>(2, { onEvict });
		cache.set('a', 1, 10);
		vi.advanceTimersByTime(10);
		cache.set('a', 2);
		expect(onEvict.mock.calls).toEqual([['a', 1]]);
		expect(cache.get('a')).toBe(2);
	});
});

describe('Sleep with a second argument that is not a signal', () => {
	it('can be passed to Array.prototype.map', async () => {
		const sleep = Sleep as (ms: number, other?: unknown) => Promise<void>;
		await expect(Promise.all([1, 2].map(sleep))).resolves.toEqual([undefined, undefined]);
	});
});

describe('Once with retryOnError and a thenable', () => {
	it('calls then only once', async () => {
		let runs = 0;
		const lazy = {
			then(resolve: (value: number) => void): void {
				runs++;
				resolve(runs);
			},
		};
		const load = Once(() => lazy as PromiseLike<number>, { retryOnError: true });
		expect([await load(), await load()]).toEqual([1, 1]);
		expect(runs).toBe(1);
	});
});
