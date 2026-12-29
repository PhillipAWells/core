import type { TResolvedRetryConfig } from '../src/index.js';

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

import { WithRetry, RetryTimeoutError } from '../src/index.js';

describe('WithRetry', () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.restoreAllMocks();
		vi.useRealTimers();
	});

	describe('success', () => {
		it('returns resolved value when fn succeeds on first attempt', async () => {
			const fn = vi.fn(async () => 'success');
			const result = await WithRetry(fn);
			expect(result).toBe('success');
			expect(fn).toHaveBeenCalledTimes(1);
		});

		it('returns resolved value after retrying a failing fn', async () => {
			const fn = vi
				.fn()
				.mockRejectedValueOnce(new Error('fail 1'))
				.mockRejectedValueOnce(new Error('fail 2'))
				.mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, { maxRetries: 3 });
			await vi.runAllTimersAsync();

			const result = await resultPromise;
			expect(result).toBe('success');
			expect(fn).toHaveBeenCalledTimes(3);
		});
	});

	describe('retry exhaustion', () => {
		it('throws the last error once all retries exhausted', async () => {
			const fn = vi.fn(async () => {
				throw new Error('always fails');
			});

			const resultPromise = WithRetry(fn, { maxRetries: 2 });
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.runAllTimersAsync();

			await expect(resultPromise).rejects.toThrow('always fails');
			expect(fn).toHaveBeenCalledTimes(3);
		});

		it('does not retry when maxRetries is 0', async () => {
			const fn = vi.fn(async () => {
				throw new Error('fails');
			});

			await expect(WithRetry(fn, { maxRetries: 0 })).rejects.toThrow('fails');
			expect(fn).toHaveBeenCalledTimes(1);
		});

		it('calls fn exactly maxRetries + 1 times', async () => {
			const fn = vi.fn(async () => {
				throw new Error('fails');
			});

			const resultPromise = WithRetry(fn, { maxRetries: 4 });
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.runAllTimersAsync();

			await expect(resultPromise).rejects.toThrow();
			expect(fn).toHaveBeenCalledTimes(5);
		});

		it('wraps a thrown string in an Error', async () => {
			const fn = vi.fn(async () => {
				throw 'string error';
			});

			const resultPromise = WithRetry(fn, { maxRetries: 0 });
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.runAllTimersAsync();

			try {
				await resultPromise;
				expect.fail('should have thrown');
			} catch (error) {
				expect(error).toBeInstanceOf(Error);
				if (error instanceof Error) {
					expect(error.message).toBe('string error');
				}
			}
		});

		it('wraps a thrown number in an Error', async () => {
			const fn = vi.fn(async () => {
				throw 42;
			});

			const resultPromise = WithRetry(fn, { maxRetries: 0 });
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.runAllTimersAsync();

			try {
				await resultPromise;
				expect.fail('should have thrown');
			} catch (error) {
				expect(error).toBeInstanceOf(Error);
				if (error instanceof Error) {
					expect(error.message).toBe('42');
				}
			}
		});
	});

	describe('onError hook', () => {
		it('throws immediately without retrying when onError returns false', async () => {
			const fn = vi.fn(async () => {
				throw new Error('fail');
			});
			const onError = vi.fn(async () => false);

			const resultPromise = WithRetry(fn, { maxRetries: 3, onError: onError });
			await expect(resultPromise).rejects.toThrow('fail');
			expect(fn).toHaveBeenCalledTimes(1);
			expect(onError).toHaveBeenCalledTimes(1);
		});

		it('continues retrying when onError returns true', async () => {
			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');
			const onError = vi.fn(async () => true);

			const resultPromise = WithRetry(fn, { maxRetries: 3, onError: onError });
			await vi.runAllTimersAsync();
			const result = await resultPromise;

			expect(result).toBe('success');
			expect(fn).toHaveBeenCalledTimes(2);
			expect(onError).toHaveBeenCalledTimes(1);
		});

		it('supports async onError returning false', async () => {
			const fn = vi.fn(async () => {
				throw new Error('fail');
			});
			const onError = vi.fn(async () => Promise.resolve(false));

			const resultPromise = WithRetry(fn, { maxRetries: 3, onError: onError });
			await expect(resultPromise).rejects.toThrow('fail');
			expect(fn).toHaveBeenCalledTimes(1);
		});

		it('supports async onError returning true', async () => {
			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');
			const onError = vi.fn(async () => Promise.resolve(true));

			const resultPromise = WithRetry(fn, { maxRetries: 3, onError: onError });
			await vi.runAllTimersAsync();
			const result = await resultPromise;

			expect(result).toBe('success');
		});

		it('passes the thrown error, merged config, and attempt index to onError', async () => {
			const testError = new Error('test error');
			const fn = vi.fn(async () => {
				throw testError;
			});
			const onError = vi.fn(async () => false);

			const resultPromise = WithRetry(fn, {
				maxRetries: 2,
				initialDelay: 500,
				onError: onError,
			});
			await expect(resultPromise).rejects.toThrow();

			expect(onError).toHaveBeenNthCalledWith(1, testError, expect.objectContaining({ maxRetries: 2, initialDelay: 500 }), 0);
		});

		it('does not call onError on the final exhausted attempt', async () => {
			const fn = vi.fn(async () => {
				throw new Error('fail');
			});
			const onError = vi.fn(async () => true);

			const resultPromise = WithRetry(fn, { maxRetries: 2, onError: onError });
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.runAllTimersAsync();

			try {
				await resultPromise;
				expect.fail('should have thrown');
			} catch {
				// Expected
			}
			expect(onError).toHaveBeenCalledTimes(2);
		});

		it('onError receives merged config with defaults applied', async () => {
			const calls: Array<{ config: TResolvedRetryConfig<string>; attempt: number }> = [];
			const fn = vi.fn<() => Promise<string>>().mockRejectedValueOnce(new Error('fail')).mockResolvedValue('ok');

			const resultPromise = WithRetry(fn, {
				maxRetries: 2,
				onError: async (_error, config, attempt) => {
					calls.push({ config, attempt });
					return true;
				},
			});
			await vi.runAllTimersAsync();
			const result = await resultPromise;

			expect(result).toBe('ok');
			expect(calls).toHaveLength(1);
			const firstCall = calls[0];
			expect(firstCall).toBeDefined();
			expect(firstCall?.config.initialDelay).toBe(1000);
			expect(firstCall?.config.maxDelay).toBe(30000);
			expect(firstCall?.config.maxRetries).toBe(2);
		});

		it('onError is called once per failed attempt except the last', async () => {
			const onErrorCalls: number[] = [];
			const fn = vi.fn(async () => {
				throw new Error('always fails');
			});

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 0,
				onError: async (_error, _config, attempt) => {
					onErrorCalls.push(attempt);
					return true;
				},
			});
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.runAllTimersAsync();

			try {
				await resultPromise;
				expect.fail('should have thrown');
			} catch {
				// Expected
			}
			expect(onErrorCalls).toEqual([0, 1, 2]);
		});
	});

	describe('backoff and delay', () => {
		it('waits initialDelay ms before first retry', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(0.5);

			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, { maxRetries: 3, initialDelay: 1000 });

			await vi.advanceTimersByTimeAsync(999);
			expect(fn).toHaveBeenCalledTimes(1);

			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('applies exponential backoff', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(0.5);

			const fn = vi
				.fn()
				.mockRejectedValueOnce(new Error('fail 1'))
				.mockRejectedValueOnce(new Error('fail 2'))
				.mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 100,
				backoffMultiplier: 2,
			});

			await vi.advanceTimersByTimeAsync(100);
			expect(fn).toHaveBeenCalledTimes(2);

			await vi.advanceTimersByTimeAsync(200);
			expect(fn).toHaveBeenCalledTimes(3);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('caps delay at maxDelay', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(0.5);

			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 10000,
				backoffMultiplier: 10,
				maxDelay: 300,
			});

			await vi.advanceTimersByTimeAsync(299);
			expect(fn).toHaveBeenCalledTimes(1);

			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('applies positive jitter', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(1);

			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 100,
			});

			await vi.advanceTimersByTimeAsync(119);
			expect(fn).toHaveBeenCalledTimes(1);

			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('applies negative jitter', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(0);

			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 100,
			});

			await vi.advanceTimersByTimeAsync(79);
			expect(fn).toHaveBeenCalledTimes(1);

			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('keeps jitter within ±20% bounds', async () => {
			const randomValues = [0, 0.25, 0.5, 0.75, 1.0]; // Covers the full random range
			for (const randomValue of randomValues) {
				vi.spyOn(Math, 'random').mockReturnValue(randomValue);

				const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

				const initialDelay = 100;
				const baseDelay = initialDelay; // No exponential backoff on first retry

				const resultPromise = WithRetry(fn, {
					maxRetries: 3,
					initialDelay,
				});

				// Jitter is ±20% of the delay: jitter = baseDelay * 0.2 * (2*random - 1)
				// For random 0: jitter = -20% => min delay = 80
				// For random 1: jitter = +20% => max delay = 120
				// For random 0.5: jitter = 0% => exact delay = 100
				const expectedMinDelay = baseDelay * 0.8;
				const expectedMaxDelay = baseDelay * 1.2;

				// Test that the delay is within expected bounds
				// We test by advancing time and checking when the second attempt occurs
				await vi.advanceTimersByTimeAsync(Math.floor(expectedMinDelay) - 1);
				expect(fn).toHaveBeenCalledTimes(1); // Should not retry yet

				await vi.advanceTimersByTimeAsync(Math.ceil(expectedMaxDelay) + 2);
				expect(fn).toHaveBeenCalledTimes(2); // Should have retried

				await resultPromise;
				vi.restoreAllMocks();
			}
		});
	});

	describe('fallback', () => {
		it('returns the fallback literal value once retries are exhausted', async () => {
			const fn = vi.fn(async () => {
				throw new Error('always fails');
			});

			const resultPromise = WithRetry(fn, { maxRetries: 1, fallback: 'default value' });
			await vi.runAllTimersAsync();
			const result = await resultPromise;

			expect(result).toBe('default value');
			expect(fn).toHaveBeenCalledTimes(2);
		});

		it('returns the resolved value of a fallback factory once retries are exhausted', async () => {
			const fn = vi.fn(async () => {
				throw new Error('always fails');
			});
			const fallback = vi.fn(async () => 'from factory');

			const resultPromise = WithRetry(fn, { maxRetries: 1, fallback });
			await vi.runAllTimersAsync();
			const result = await resultPromise;

			expect(result).toBe('from factory');
			expect(fallback).toHaveBeenCalledTimes(1);
		});

		it('does not apply fallback when fn succeeds', async () => {
			const fn = vi.fn(async () => 'success');

			const result = await WithRetry(fn, { fallback: 'unused fallback' });

			expect(result).toBe('success');
		});

		it('does not apply fallback when onError returns false (non-retryable)', async () => {
			const fn = vi.fn(async () => {
				throw new Error('fatal');
			});
			const onError = vi.fn(async () => false);

			await expect(WithRetry(fn, { maxRetries: 3, fallback: 'unused fallback', onError })).rejects.toThrow('fatal');
		});
	});

	describe('timeoutMs', () => {
		it('treats a per-attempt timeout as a failed attempt and retries', async () => {
			const fn = vi
				.fn()
				.mockImplementationOnce(
					() =>
						new Promise(() => {
							/* never settles: simulates a hang */
						}),
				)
				.mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, { maxRetries: 2, timeoutMs: 50, initialDelay: 0 });
			await vi.advanceTimersByTimeAsync(50);
			await vi.advanceTimersByTimeAsync(1);

			const result = await resultPromise;
			expect(result).toBe('success');
			expect(fn).toHaveBeenCalledTimes(2);
		});

		it('passes an AbortSignal to fn', async () => {
			const fn = vi.fn(async (signal: AbortSignal) => {
				expect(signal).toBeInstanceOf(AbortSignal);
				return 'ok';
			});

			const result = await WithRetry(fn, { timeoutMs: 1000 });
			expect(result).toBe('ok');
		});

		it('does not time out when fn resolves before timeoutMs elapses', async () => {
			const fn = vi.fn(async () => 'fast');

			const result = await WithRetry(fn, { timeoutMs: 10_000 });
			expect(result).toBe('fast');
		});
	});

	describe('jitterFactor', () => {
		it('applies the exact capped delay with no jitter when jitterFactor is 0', async () => {
			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, { maxRetries: 3, initialDelay: 100, jitterFactor: 0 });

			await vi.advanceTimersByTimeAsync(99);
			expect(fn).toHaveBeenCalledTimes(1);

			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			const result = await resultPromise;
			expect(result).toBe('success');
		});
	});

	describe('backoffStrategy', () => {
		it('defaults to exponential backoff, preserving the original delay curve', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(0.5);

			const fn = vi
				.fn()
				.mockRejectedValueOnce(new Error('fail 1'))
				.mockRejectedValueOnce(new Error('fail 2'))
				.mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 100,
				backoffMultiplier: 2,
			});

			await vi.advanceTimersByTimeAsync(100);
			expect(fn).toHaveBeenCalledTimes(2);

			await vi.advanceTimersByTimeAsync(200);
			expect(fn).toHaveBeenCalledTimes(3);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('applies a linear (fixed-increment) delay curve when backoffStrategy is linear', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(0.5);

			const fn = vi
				.fn()
				.mockRejectedValueOnce(new Error('fail 1'))
				.mockRejectedValueOnce(new Error('fail 2'))
				.mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 100,
				backoffStrategy: 'linear',
				jitterFactor: 0,
			});

			// attempt 0 -> delay = initialDelay * (0 + 1) = 100
			await vi.advanceTimersByTimeAsync(99);
			expect(fn).toHaveBeenCalledTimes(1);
			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			// attempt 1 -> delay = initialDelay * (1 + 1) = 200 (linear, not 200 from doubling either — same value here, so verify via a distinguishing case below)
			await vi.advanceTimersByTimeAsync(199);
			expect(fn).toHaveBeenCalledTimes(2);
			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(3);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('grows linearly (not multiplicatively) across three retries, distinguishing it from exponential', async () => {
			const fn = vi
				.fn()
				.mockRejectedValueOnce(new Error('fail 1'))
				.mockRejectedValueOnce(new Error('fail 2'))
				.mockRejectedValueOnce(new Error('fail 3'))
				.mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 4,
				initialDelay: 50,
				backoffStrategy: 'linear',
				backoffMultiplier: 10, // must be ignored entirely under linear
				jitterFactor: 0,
			});

			// Linear delays: attempt0 -> 50, attempt1 -> 100, attempt2 -> 150.
			// An exponential curve with backoffMultiplier 10 would instead be 50, 500, 5000 —
			// asserting the call counts below would fail under that curve, proving linear is used.
			await vi.advanceTimersByTimeAsync(50);
			expect(fn).toHaveBeenCalledTimes(2);

			await vi.advanceTimersByTimeAsync(100);
			expect(fn).toHaveBeenCalledTimes(3);

			await vi.advanceTimersByTimeAsync(150);
			expect(fn).toHaveBeenCalledTimes(4);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('caps the linear delay at maxDelay', async () => {
			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 1000,
				backoffStrategy: 'linear',
				maxDelay: 300,
				jitterFactor: 0,
			});

			await vi.advanceTimersByTimeAsync(299);
			expect(fn).toHaveBeenCalledTimes(1);
			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			const result = await resultPromise;
			expect(result).toBe('success');
		});

		it('applies jitter on top of the linear delay when jitterFactor is nonzero', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(1); // max positive jitter

			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn, {
				maxRetries: 3,
				initialDelay: 100,
				backoffStrategy: 'linear',
				jitterFactor: 0.2,
			});

			// Linear base delay for attempt 0 is 100; +20% jitter => 120.
			await vi.advanceTimersByTimeAsync(119);
			expect(fn).toHaveBeenCalledTimes(1);
			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			const result = await resultPromise;
			expect(result).toBe('success');
		});
	});

	describe('RetryTimeoutError', () => {
		it('rejects with a RetryTimeoutError when a per-attempt timeout elapses and retries are exhausted', async () => {
			const fn = vi.fn(
				() =>
					new Promise<string>(() => {
						/* never settles: simulates a hang */
					}),
			);

			const resultPromise = WithRetry(fn, { maxRetries: 0, timeoutMs: 50 });
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.advanceTimersByTimeAsync(50);

			await expect(resultPromise).rejects.toBeInstanceOf(RetryTimeoutError);
		});

		it('exposes the configured timeoutMs via the TimeoutMs getter', async () => {
			const fn = vi.fn(
				() =>
					new Promise<string>(() => {
						/* never settles */
					}),
			);

			const resultPromise = WithRetry(fn, { maxRetries: 0, timeoutMs: 75 });
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.advanceTimersByTimeAsync(75);

			try {
				await resultPromise;
				expect.fail('should have thrown');
			} catch (error) {
				expect(error).toBeInstanceOf(RetryTimeoutError);
				if (error instanceof RetryTimeoutError) {
					expect(error.TimeoutMs).toBe(75);
					expect(error.message).toBe('Attempt timed out after 75ms');
				}
			}
		});

		it.each([0, 2000])('returns the constructor timeoutMs (%d) from the TimeoutMs getter', (timeoutMs) => {
			const error = new RetryTimeoutError(timeoutMs);

			expect(error.TimeoutMs).toBe(timeoutMs);
			expect(error.Metadata?.timeoutMs).toBe(timeoutMs);
			expect(error.message).toBe(`Attempt timed out after ${timeoutMs}ms`);
		});

		it('is distinguishable via instanceof from a non-timeout error thrown by fn', async () => {
			const fn = vi.fn(async () => {
				throw new Error('a regular failure, not a timeout');
			});

			const resultPromise = WithRetry(fn, { maxRetries: 0, timeoutMs: 1000 });
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.runAllTimersAsync();

			try {
				await resultPromise;
				expect.fail('should have thrown');
			} catch (error) {
				expect(error).not.toBeInstanceOf(RetryTimeoutError);
			}
		});

		it('is retried like any other error and can eventually succeed', async () => {
			const fn = vi
				.fn()
				.mockImplementationOnce(
					() =>
						new Promise(() => {
							/* never settles: times out */
						}),
				)
				.mockResolvedValueOnce('recovered');

			const resultPromise = WithRetry(fn, { maxRetries: 1, timeoutMs: 50, initialDelay: 0 });
			await vi.advanceTimersByTimeAsync(50);
			await vi.advanceTimersByTimeAsync(1);

			const result = await resultPromise;
			expect(result).toBe('recovered');
		});
	});

	describe('default configuration', () => {
		it('uses maxRetries of 3 by default', async () => {
			const fn = vi.fn(async () => {
				throw new Error('fail');
			});

			const resultPromise = WithRetry(fn);
			resultPromise.catch(() => {
				/* empty */
			});
			await vi.runAllTimersAsync();

			try {
				await resultPromise;
				expect.fail('should have thrown');
			} catch {
				// Expected
			}
			expect(fn).toHaveBeenCalledTimes(4);
		});

		it('uses 1000ms initial delay by default', async () => {
			vi.spyOn(Math, 'random').mockReturnValue(0.5);

			const fn = vi.fn().mockRejectedValueOnce(new Error('fail')).mockResolvedValueOnce('success');

			const resultPromise = WithRetry(fn);

			await vi.advanceTimersByTimeAsync(999);
			expect(fn).toHaveBeenCalledTimes(1);

			await vi.advanceTimersByTimeAsync(1);
			expect(fn).toHaveBeenCalledTimes(2);

			const result = await resultPromise;
			expect(result).toBe('success');
		});
	});
});
