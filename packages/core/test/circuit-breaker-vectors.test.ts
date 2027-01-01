import type { TCircuitState } from '../src/index.js';

import { readFileSync } from 'node:fs';
import { describe, it, expect, vi, afterEach } from 'vitest';

import { CircuitBreaker, CircuitOpenError } from '../src/index.js';

interface IStep {
	atMs: number;
	operation: 'start' | 'succeed' | 'fail' | 'cancel' | 'recordSuccess' | 'recordFailure' | 'reset' | 'state' | 'canExecute';
	call?: string;
	expected: TCircuitState | 'admitted' | 'rejected' | boolean;
}

interface ICase {
	name: string;
	config: { failureThreshold: number; resetTimeoutMs: number; successThreshold: number; maxHalfOpenProbes: number | null };
	steps: IStep[];
}

const { cases } = JSON.parse(readFileSync(new URL('../../../testdata/vectors/circuit-breaker.json', import.meta.url), 'utf8')) as {
	cases: ICase[];
};

interface IPending {
	resolve: () => void;
	reject: (reason: Error) => void;
	controller: AbortController;
	done: Promise<unknown>;
}

/** Starts a call that stays pending until the test settles it. */
function start(breaker: CircuitBreaker): IPending | undefined {
	const controller = new AbortController();
	let settle: Pick<IPending, 'resolve' | 'reject'> | undefined;
	const done = breaker
		.Execute(
			() =>
				new Promise<void>((resolve, reject) => {
					settle = { resolve, reject };
				}),
			controller.signal,
		)
		.catch((error: unknown) => error);
	return settle && { ...settle, controller, done };
}

describe('circuit breaker vectors', () => {
	afterEach(() => {
		vi.useRealTimers();
	});

	it.each(cases)('$name', async ({ config, steps }) => {
		vi.useFakeTimers({ now: 0 });
		const breaker = new CircuitBreaker({ ...config, maxHalfOpenProbes: config.maxHalfOpenProbes ?? Infinity });
		const calls = new Map<string, IPending>();

		let now = 0;
		for (const [index, { atMs, operation, call, expected }] of steps.entries()) {
			vi.advanceTimersByTime(atMs - now);
			now = atMs;
			let actual: IStep['expected'] | undefined;
			switch (operation) {
				case 'start': {
					const pending = start(breaker);
					if (pending) calls.set(call!, pending);
					actual = pending ? 'admitted' : 'rejected';
					break;
				}
				case 'succeed':
				case 'fail':
				case 'cancel': {
					const pending = calls.get(call!)!;
					if (operation === 'succeed') pending.resolve();
					else if (operation === 'fail') pending.reject(new Error('failed'));
					else pending.controller.abort();
					await pending.done;
					break;
				}
				case 'recordSuccess':
					breaker.RecordSuccess();
					break;
				case 'recordFailure':
					breaker.RecordFailure();
					break;
				case 'reset':
					breaker.Reset();
					break;
				case 'canExecute':
					actual = breaker.CanExecute;
					break;
				case 'state':
					break;
				default:
					throw new Error(`unknown operation ${String(operation)}`);
			}
			expect(actual ?? breaker.State, `step ${index}: ${operation} ${call ?? ''}`).toBe(expected);
		}
	});
});

describe('half-open probes', () => {
	afterEach(() => {
		vi.useRealTimers();
	});

	const halfOpen = (): CircuitBreaker => {
		const breaker = new CircuitBreaker({ failureThreshold: 1, resetTimeoutMs: 0, successThreshold: 2 });
		breaker.RecordFailure();
		return breaker;
	};

	it('refuses further calls without running them', async () => {
		const breaker = halfOpen();
		const probe = start(breaker)!;
		const fn = vi.fn(async () => 1);
		await expect(breaker.Execute(fn)).rejects.toBeInstanceOf(CircuitOpenError);
		expect(fn).not.toHaveBeenCalled();
		probe.resolve();
		await probe.done;
		await expect(breaker.Execute(fn)).resolves.toBe(1);
		expect(breaker.State).toBe('closed');
	});

	it.each([false, true])('counts a synchronous throw as a failure (with a signal: %s)', async (withSignal) => {
		vi.useFakeTimers({ now: 0 });
		const breaker = new CircuitBreaker({ failureThreshold: 1, resetTimeoutMs: 10 });
		breaker.RecordFailure();
		vi.advanceTimersByTime(10);
		const fail = (): Promise<never> => {
			throw new Error('sync');
		};
		await expect(breaker.Execute(fail, withSignal ? new AbortController().signal : undefined)).rejects.toThrow('sync');
		expect(breaker.State).toBe('open');
	});

	it('records a rejection on abort as a failure when no signal was given to Execute', async () => {
		vi.useFakeTimers({ now: 0 });
		const breaker = new CircuitBreaker({ failureThreshold: 1, resetTimeoutMs: 10 });
		breaker.RecordFailure();
		vi.advanceTimersByTime(10);
		await expect(breaker.Execute(async () => AbortSignal.abort().throwIfAborted())).rejects.toThrow();
		expect(breaker.State).toBe('open');
	});

	it('gives up with the reason of the signal, even when fn rejects on the same abort', async () => {
		const breaker = halfOpen();
		const controller = new AbortController();
		const call = breaker.Execute(
			() =>
				new Promise<never>((_resolve, reject) => {
					controller.signal.addEventListener('abort', () => reject(new Error('from fn')));
				}),
			controller.signal,
		);
		controller.abort(new Error('gave up'));
		await expect(call).rejects.toThrow('gave up');
		expect(breaker.State).toBe('halfOpen');
		expect(breaker.CanExecute).toBe(true);
	});

	it.each([
		['returns a promise that has resolved', () => Promise.resolve(1)],
		['returns a promise that has rejected', () => Promise.reject(new Error('from fn'))],
		[
			'throws',
			(): Promise<never> => {
				throw new Error('from fn');
			},
		],
	])('rejects and records nothing when fn aborts the signal and %s', async (_name, settle) => {
		const breaker = new CircuitBreaker({ failureThreshold: 1, resetTimeoutMs: 0 });
		breaker.RecordFailure();
		const controller = new AbortController();
		const call = breaker.Execute(() => {
			controller.abort(new Error('gave up'));
			return settle();
		}, controller.signal);
		await expect(call).rejects.toThrow('gave up');
		expect(breaker.State).toBe('halfOpen');
		expect(breaker.CanExecute).toBe(true);
	});

	it('does not run fn or take a slot when the signal has already aborted', async () => {
		const breaker = halfOpen();
		const fn = vi.fn(async () => 1);
		await expect(breaker.Execute(fn, AbortSignal.abort(new Error('early')))).rejects.toThrow('early');
		expect(fn).not.toHaveBeenCalled();
		expect(breaker.CanExecute).toBe(true);
	});

	it.each([0, -1, 1.5, Number.NaN, -Infinity])('rejects maxHalfOpenProbes %s', (value) => {
		expect(() => new CircuitBreaker({ maxHalfOpenProbes: value })).toThrow('maxHalfOpenProbes');
	});

	it.each(['failureThreshold', 'successThreshold'] as const)('rejects a %s of 0, a negative or Infinity', (name) => {
		for (const value of [0, -1, Infinity, -Infinity]) {
			expect(() => new CircuitBreaker({ [name]: value })).toThrow(name);
		}
	});
});

describe('clock', () => {
	afterEach(() => {
		vi.useRealTimers();
		vi.unstubAllGlobals();
	});

	it('ignores changes of the system clock', () => {
		vi.useFakeTimers({ now: 1_000_000 });
		const breaker = new CircuitBreaker({ failureThreshold: 1, resetTimeoutMs: 1000 });
		breaker.RecordFailure();
		vi.setSystemTime(9_000_000);
		expect(breaker.State).toBe('open');
		vi.setSystemTime(0);
		vi.advanceTimersByTime(999);
		expect(breaker.State).toBe('open');
		vi.advanceTimersByTime(1);
		expect(breaker.State).toBe('halfOpen');
	});

	it('uses Date.now in a runtime without performance', () => {
		vi.useFakeTimers({ now: 0 });
		vi.stubGlobal('performance', undefined);
		const breaker = new CircuitBreaker({ failureThreshold: 1, resetTimeoutMs: 1000 });
		breaker.RecordFailure();
		vi.setSystemTime(999);
		expect(breaker.State).toBe('open');
		vi.setSystemTime(1000);
		expect(breaker.State).toBe('halfOpen');
	});
});
