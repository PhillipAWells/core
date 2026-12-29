import { describe, it, expect, vi } from 'vitest';

import { Once } from '../src/index.js';

// NOTE: Default Once behavior (single call, cache-and-rethrow sync errors forever, `this`
// preservation, argument passthrough) is already covered by function.spec.ts. This file covers
// the additive `options.retryOnError` mode only.

describe('Once', () => {
	describe('retryOnError option', () => {
		it('defaults to false, preserving the original cache-and-rethrow-forever behavior for sync throws', () => {
			let callCount = 0;
			const fn = Once(() => {
				callCount++;
				throw new Error('always fails');
			});

			expect(() => fn()).toThrow('always fails');
			expect(() => fn()).toThrow('always fails');
			expect(callCount).toBe(1);
		});

		it('does not cache a synchronous throw when retryOnError is true', () => {
			let callCount = 0;
			const fn = Once(
				() => {
					callCount++;
					if (callCount === 1) {
						throw new Error('first attempt fails');
					}
					return 'success';
				},
				{ retryOnError: true },
			);

			expect(() => fn()).toThrow('first attempt fails');
			expect(fn()).toBe('success');
			expect(callCount).toBe(2);
		});

		it('still caches a successful sync result forever with retryOnError: true', () => {
			const fn = vi.fn(() => 'ok');
			const once = Once(fn, { retryOnError: true });

			expect(once()).toBe('ok');
			expect(once()).toBe('ok');
			expect(fn).toHaveBeenCalledTimes(1);
		});

		it('retries a rejected async attempt fresh with retryOnError: true', async () => {
			let callCount = 0;
			const fn = Once(
				async () => {
					callCount++;
					if (callCount === 1) {
						throw new Error('async failure');
					}
					return 'async success';
				},
				{ retryOnError: true },
			);

			await expect(fn()).rejects.toThrow('async failure');
			await expect(fn()).resolves.toBe('async success');
			expect(callCount).toBe(2);
		});

		it('does not retry a rejected async attempt when retryOnError is false (default)', async () => {
			let callCount = 0;
			const fn = Once(async () => {
				callCount++;
				throw new Error('always rejects');
			});

			await expect(fn()).rejects.toThrow('always rejects');
			await expect(fn()).rejects.toThrow('always rejects');
			expect(callCount).toBe(1);
		});

		it('caches a successful async result forever once it resolves, with retryOnError: true', async () => {
			const fn = vi.fn(async () => 'resolved once');
			const once = Once(fn, { retryOnError: true });

			const [a, b] = await Promise.all([once(), once()]);

			expect(a).toBe('resolved once');
			expect(b).toBe('resolved once');
			expect(fn).toHaveBeenCalledTimes(1);

			// A later call, after the success already settled, still reuses the cached result.
			await expect(once()).resolves.toBe('resolved once');
			expect(fn).toHaveBeenCalledTimes(1);
		});

		it('shares the same in-flight promise for concurrent callers before the first attempt settles', async () => {
			const fn = vi.fn(async () => 'shared');
			const once = Once(fn, { retryOnError: true });

			const first = once();
			const second = once();

			expect(first).toBe(second);
			await expect(Promise.all([first, second])).resolves.toEqual(['shared', 'shared']);
			expect(fn).toHaveBeenCalledTimes(1);
		});

		it('allows a fresh retry only after the failed promise has actually settled', async () => {
			let resolveFirst: (() => void) | undefined;
			let callCount = 0;
			const fn = Once(
				async () => {
					callCount++;
					if (callCount === 1) {
						await new Promise<void>((resolve) => {
							resolveFirst = resolve;
						});
						throw new Error('delayed failure');
					}
					return 'second attempt succeeds';
				},
				{ retryOnError: true },
			);

			const firstAttempt = fn();
			// A concurrent call before the first attempt settles shares the same in-flight promise.
			const concurrentAttempt = fn();
			expect(firstAttempt).toBe(concurrentAttempt);

			resolveFirst?.();
			await expect(firstAttempt).rejects.toThrow('delayed failure');

			await expect(fn()).resolves.toBe('second attempt succeeds');
			expect(callCount).toBe(2);
		});
	});
});
