import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

import { RunWithCompositeDeadline } from '../src/index.js';

describe('RunWithCompositeDeadline', () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.restoreAllMocks();
		vi.useRealTimers();
	});

	it('creates an overall controller and timeout handle', () => {
		const result = RunWithCompositeDeadline({
			perAttemptTimeoutMs: 5000,
			maxAttempts: 3,
			maxTotalBudgetMs: 20000,
		});

		expect(result.overallController).toBeInstanceOf(AbortController);
		expect(result.overallTimeoutHandle).toBeDefined();
		expect(typeof result.cleanup).toBe('function');

		result.cleanup();
	});

	it('calculates budget as (perAttempt × maxAttempts + 500), capped at maxTotalBudgetMs', () => {
		const result = RunWithCompositeDeadline({
			perAttemptTimeoutMs: 5000,
			maxAttempts: 3,
			maxTotalBudgetMs: 20000,
		});

		// Expected: min((5000 * 3 + 500), 20000) = min(15500, 20000) = 15500
		// The timeout should fire at 15500ms
		expect(result.overallController.signal.aborted).toBe(false);

		vi.advanceTimersByTime(15500);
		expect(result.overallController.signal.aborted).toBe(true);

		result.cleanup();
	});

	it('respects the cap when calculated budget exceeds maxTotalBudgetMs', () => {
		const result = RunWithCompositeDeadline({
			perAttemptTimeoutMs: 5000,
			maxAttempts: 5, // 5000 * 5 + 500 = 25500 > 20000
			maxTotalBudgetMs: 20000,
		});

		// Should be capped at 20000
		vi.advanceTimersByTime(20000);
		expect(result.overallController.signal.aborted).toBe(true);

		result.cleanup();
	});

	it('cleanup clears the timeout', () => {
		const result = RunWithCompositeDeadline({
			perAttemptTimeoutMs: 5000,
			maxAttempts: 3,
			maxTotalBudgetMs: 20000,
		});

		result.cleanup();
		// After cleanup, advancing time should not abort (timeout was cleared)
		vi.advanceTimersByTime(20000);
		expect(result.overallController.signal.aborted).toBe(false);
	});

	it('supports AbortSignal.any() composition with per-attempt signal', () => {
		const result = RunWithCompositeDeadline({
			perAttemptTimeoutMs: 5000,
			maxAttempts: 3,
			maxTotalBudgetMs: 20000,
		});

		// Create a per-attempt controller (simulating WithRetry's signal)
		const perAttemptController = new AbortController();
		const compositeSignal = AbortSignal.any([result.overallController.signal, perAttemptController.signal]);

		expect(compositeSignal.aborted).toBe(false);

		// Abort per-attempt first
		perAttemptController.abort();
		expect(compositeSignal.aborted).toBe(true);

		result.cleanup();
	});

	it('retains config for re-use', () => {
		const config = {
			perAttemptTimeoutMs: 5000,
			maxAttempts: 3,
			maxTotalBudgetMs: 20000,
		};

		const result = RunWithCompositeDeadline(config);

		expect(result.config).toEqual(config);
		expect(result.config.perAttemptTimeoutMs).toBe(5000);
		expect(result.config.maxAttempts).toBe(3);
		expect(result.config.maxTotalBudgetMs).toBe(20000);

		result.cleanup();
	});
});
