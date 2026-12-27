import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

import { CircuitBreaker, CircuitOpenError } from '../src/index.js';

describe('CircuitBreaker', () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.useRealTimers();
	});

	const make = () => new CircuitBreaker({ failureThreshold: 3, resetTimeoutMs: 1000, successThreshold: 2 });

	it('starts closed with defaults', () => {
		const breaker = new CircuitBreaker();
		expect(breaker.State).toBe('closed');
		expect(breaker.CanExecute).toBe(true);
	});

	it('opens after failureThreshold failures', () => {
		const breaker = make();
		breaker.RecordFailure();
		breaker.RecordFailure();
		expect(breaker.State).toBe('closed');
		breaker.RecordFailure();
		expect(breaker.State).toBe('open');
		expect(breaker.CanExecute).toBe(false);
	});

	it('resets the failure count on success while closed', () => {
		const breaker = make();
		breaker.RecordFailure();
		breaker.RecordFailure();
		breaker.RecordSuccess();
		breaker.RecordFailure();
		breaker.RecordFailure();
		expect(breaker.State).toBe('closed');
	});

	it('half-opens after resetTimeoutMs', () => {
		const breaker = make();
		for (let i = 0; i < 3; i++) breaker.RecordFailure();
		vi.advanceTimersByTime(999);
		expect(breaker.State).toBe('open');
		vi.advanceTimersByTime(1);
		expect(breaker.State).toBe('halfOpen');
		expect(breaker.CanExecute).toBe(true);
	});

	it('closes after successThreshold half-open successes', () => {
		const breaker = make();
		for (let i = 0; i < 3; i++) breaker.RecordFailure();
		vi.advanceTimersByTime(1000);
		breaker.RecordSuccess();
		expect(breaker.State).toBe('halfOpen');
		breaker.RecordSuccess();
		expect(breaker.State).toBe('closed');
	});

	it('reopens on a half-open failure and restarts the timeout', () => {
		const breaker = make();
		for (let i = 0; i < 3; i++) breaker.RecordFailure();
		vi.advanceTimersByTime(1000);
		breaker.RecordFailure();
		expect(breaker.State).toBe('open');
		vi.advanceTimersByTime(500);
		expect(breaker.State).toBe('open');
		vi.advanceTimersByTime(500);
		expect(breaker.State).toBe('halfOpen');
	});

	it('ignores failures recorded while open', () => {
		const breaker = make();
		for (let i = 0; i < 3; i++) breaker.RecordFailure();
		breaker.RecordFailure();
		vi.advanceTimersByTime(1000);
		expect(breaker.State).toBe('halfOpen');
	});

	it('Reset closes the circuit', () => {
		const breaker = make();
		for (let i = 0; i < 3; i++) breaker.RecordFailure();
		breaker.Reset();
		expect(breaker.State).toBe('closed');
		breaker.RecordFailure();
		expect(breaker.State).toBe('closed');
	});

	describe('Execute', () => {
		it('returns the result and records success', async () => {
			const breaker = make();
			await expect(breaker.Execute(async () => 42)).resolves.toBe(42);
		});

		it('records failures and rethrows', async () => {
			const breaker = make();
			const fail = async (): Promise<never> => {
				throw new Error('boom');
			};
			for (let i = 0; i < 3; i++) {
				await expect(breaker.Execute(fail)).rejects.toThrow('boom');
			}
			expect(breaker.State).toBe('open');
		});

		it('rejects with CircuitOpenError while open without calling fn', async () => {
			const breaker = make();
			for (let i = 0; i < 3; i++) breaker.RecordFailure();
			const fn = vi.fn(async () => 1);
			const error = await breaker.Execute(fn).catch((e: unknown) => e);
			expect(error).toBeInstanceOf(CircuitOpenError);
			expect((error as CircuitOpenError).Code).toBe('CIRCUIT_OPEN');
			expect(fn).not.toHaveBeenCalled();
		});
	});
});
