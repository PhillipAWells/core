import type { IBackoffOptions } from '../src/index.js';

import { readFileSync } from 'node:fs';
import { describe, it, expect } from 'vitest';

import { ComputeBackoffDelay, WithRetry } from '../src/index.js';

interface ICase {
	name: string;
	strategy: IBackoffOptions['backoffStrategy'];
	initialMs: number;
	maxMs: number;
	multiplier: number;
	jitter: number;
	attempt: number;
	random: number;
	expectedMs: number;
}

const { cases } = JSON.parse(readFileSync(new URL('../../../testdata/vectors/backoff.json', import.meta.url), 'utf8')) as {
	cases: ICase[];
};

const BASE: IBackoffOptions = {
	initialDelay: 100,
	maxDelay: 1000,
	backoffMultiplier: 2,
	backoffStrategy: 'exponential',
	jitterFactor: 0.5,
};

describe('backoff vectors', () => {
	it.each(cases)('$name', ({ strategy, initialMs, maxMs, multiplier, jitter, attempt, random, expectedMs }) => {
		if (strategy !== 'exponential' && strategy !== 'linear') throw new Error(`unknown strategy ${String(strategy)}`);
		const options = {
			initialDelay: initialMs,
			maxDelay: maxMs,
			backoffMultiplier: multiplier,
			backoffStrategy: strategy,
			jitterFactor: jitter,
		};
		expect(ComputeBackoffDelay(attempt, options, () => random)).toBe(expectedMs);
	});
});

describe('backoff option limits', () => {
	it.each([Number.NaN, Infinity, -Infinity, undefined as unknown as number])('reads a random value of %s as the midpoint', (value) => {
		expect(ComputeBackoffDelay(0, BASE, () => value)).toBe(100);
	});

	it.each([
		['jitterFactor', { jitterFactor: 1.01 }],
		['jitterFactor', { jitterFactor: -0.1 }],
		['jitterFactor', { jitterFactor: Number.NaN }],
		['jitterFactor', { jitterFactor: '0.5' as unknown as number }],
		['backoffMultiplier', { backoffMultiplier: 0.99 }],
		['backoffMultiplier', { backoffMultiplier: 0 }],
	])('rejects a bad %s: %o', async (name, bad) => {
		expect(() => ComputeBackoffDelay(0, { ...BASE, ...bad })).toThrow(name);
		let calls = 0;
		const run = WithRetry(async () => ++calls, bad);
		await expect(run).rejects.toThrow(name);
		expect(calls).toBe(0);
	});

	it('accepts the limits', () => {
		expect(ComputeBackoffDelay(0, { ...BASE, jitterFactor: 1, backoffMultiplier: 1 }, () => 1)).toBe(200);
	});

	it.each([0, 0.5, -2, Number.NaN, Infinity, -Infinity])('ignores a multiplier of %s on the linear curve', async (backoffMultiplier) => {
		expect(ComputeBackoffDelay(2, { ...BASE, jitterFactor: 0, backoffStrategy: 'linear', backoffMultiplier })).toBe(300);
		await expect(WithRetry(async () => 1, { backoffStrategy: 'linear', backoffMultiplier })).resolves.toBe(1);
	});
});
