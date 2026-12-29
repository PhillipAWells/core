import { afterEach, describe, expect, it, vi } from 'vitest';
import { CircuitBreaker, ComputeBackoffDelay, LRUCache, RunWithCompositeDeadline, WithRetry } from '../src/index.js';

const backoff = { initialDelay: 100, maxDelay: 150, backoffMultiplier: 2, backoffStrategy: 'exponential', jitterFactor: 0.5 } as const;

describe('resilience helper validation', () => {
	afterEach(() => vi.useRealTimers());

	it('never exceeds maxDelay, jitter included', () => {
		expect(ComputeBackoffDelay(5, backoff, () => 1)).toBe(150);
		expect(ComputeBackoffDelay(5, backoff, () => 0)).toBe(75);
	});

	it('keeps a zero or unlimited delay usable', () => {
		expect(ComputeBackoffDelay(5000, { ...backoff, initialDelay: 0 })).toBe(0);
		expect(ComputeBackoffDelay(5000, { ...backoff, maxDelay: Infinity, jitterFactor: 0 })).toBe(Number.MAX_SAFE_INTEGER);
	});

	it.each(['initialDelay', 'maxDelay', 'backoffMultiplier', 'jitterFactor'] as const)('rejects an invalid %s', async (name) => {
		for (const value of [-1, Number.NaN]) {
			expect(() => ComputeBackoffDelay(0, { ...backoff, [name]: value })).toThrow(name);
			await expect(WithRetry(async () => 1, { [name]: value })).rejects.toThrow(name);
		}
	});

	it('rejects an invalid timeoutMs and accepts Infinity', async () => {
		await expect(WithRetry(async () => 1, { timeoutMs: -1 })).rejects.toThrow('timeoutMs');
		await expect(WithRetry(async (signal) => signal.aborted, { timeoutMs: Infinity })).resolves.toBe(false);
	});

	it('rejects invalid circuit breaker options', () => {
		expect(() => new CircuitBreaker({ failureThreshold: Number.NaN })).toThrow('failureThreshold');
		expect(() => new CircuitBreaker({ successThreshold: 1.5 })).toThrow('successThreshold');
		expect(() => new CircuitBreaker({ resetTimeoutMs: -1 })).toThrow('resetTimeoutMs');
	});

	it('rejects invalid composite deadline values and waits out a long budget', () => {
		vi.useFakeTimers();
		const config = { perAttemptTimeoutMs: Infinity, maxAttempts: 2, maxTotalBudgetMs: Infinity };
		expect(() => RunWithCompositeDeadline({ ...config, maxAttempts: Number.NaN })).toThrow('maxAttempts');
		const deadline = RunWithCompositeDeadline(config);
		vi.advanceTimersByTime(2 ** 32);
		expect(deadline.overallController.signal.aborted).toBe(false);
		expect(deadline.overallTimeoutHandle).toBeDefined();
		deadline.cleanup();
		expect(vi.getTimerCount()).toBe(0);

		const finite = RunWithCompositeDeadline({ ...config, perAttemptTimeoutMs: 2 ** 31, maxAttempts: 1 });
		vi.advanceTimersByTime(2 ** 31 + 499);
		expect(finite.overallController.signal.aborted).toBe(false);
		vi.advanceTimersByTime(1);
		expect(finite.overallController.signal.aborted).toBe(true);
	});

	it('rejects a negative or NaN cache ttl', () => {
		expect(() => new LRUCache(1, { ttlMs: Number.NaN })).toThrow('ttlMs');
		expect(() => new LRUCache<string, number>(1).set('a', 1, -1)).toThrow('ttlMs');
	});
});
