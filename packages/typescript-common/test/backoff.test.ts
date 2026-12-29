import type { IBackoffOptions } from '../src/index.js';

import { describe, it, expect } from 'vitest';

import { ComputeBackoffDelay } from '../src/index.js';

const BASE: IBackoffOptions = {
	initialDelay: 100,
	maxDelay: 1000,
	backoffMultiplier: 2,
	backoffStrategy: 'exponential',
	jitterFactor: 0,
};

describe('ComputeBackoffDelay', () => {
	it('grows exponentially', () => {
		expect([0, 1, 2, 3].map((a) => ComputeBackoffDelay(a, BASE))).toEqual([100, 200, 400, 800]);
	});

	it('grows linearly', () => {
		const opts = { ...BASE, backoffStrategy: 'linear' as const };
		expect([0, 1, 2].map((a) => ComputeBackoffDelay(a, opts))).toEqual([100, 200, 300]);
	});

	it('caps at maxDelay', () => {
		expect(ComputeBackoffDelay(10, BASE)).toBe(1000);
	});

	it('applies jitter deterministically', () => {
		const opts = { ...BASE, jitterFactor: 0.5 };
		expect(ComputeBackoffDelay(0, opts, () => 1)).toBe(150);
		expect(ComputeBackoffDelay(0, opts, () => 0)).toBe(50);
		expect(ComputeBackoffDelay(0, opts, () => 0.5)).toBe(100);
	});

	it('does not call random when jitter is disabled', () => {
		let calls = 0;
		ComputeBackoffDelay(0, BASE, () => {
			calls++;
			return 0.5;
		});
		expect(calls).toBe(0);
	});

	it('floors fractional results and never returns negative', () => {
		expect(ComputeBackoffDelay(0, { ...BASE, initialDelay: 10.9 })).toBe(10);
		expect(ComputeBackoffDelay(0, { ...BASE, jitterFactor: 1 }, () => 0)).toBe(0);
	});

	it('defaults to Math.random', () => {
		const delay = ComputeBackoffDelay(0, { ...BASE, jitterFactor: 0.2 });
		expect(delay).toBeGreaterThanOrEqual(80);
		expect(delay).toBeLessThanOrEqual(120);
	});
});
