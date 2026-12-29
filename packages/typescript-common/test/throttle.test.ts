import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

import { Throttle, KeyedThrottle } from '../src/index.js';

// NOTE: Basic Throttle behavior (leading call, default trailing reschedule, cancel()) is already
// covered by function.spec.ts. This file covers the additive `options.trailing` (no-reschedule)
// mode and the new `KeyedThrottle` export only.

describe('Throttle', () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.useRealTimers();
	});

	describe('trailing option', () => {
		it('defaults to trailing: true, preserving the original reschedule behavior', () => {
			const fn = vi.fn();
			const throttled = Throttle(fn, 100);

			throttled();
			throttled();
			throttled();
			expect(fn).toHaveBeenCalledTimes(1);

			vi.advanceTimersByTime(100);
			expect(fn).toHaveBeenCalledTimes(2);
		});

		it('drops suppressed calls entirely when trailing is false', () => {
			const fn = vi.fn();
			const throttled = Throttle(fn, 100, { trailing: false });

			throttled();
			throttled();
			throttled();
			expect(fn).toHaveBeenCalledTimes(1);

			vi.advanceTimersByTime(200);
			// No trailing call was scheduled — still just the one leading call.
			expect(fn).toHaveBeenCalledTimes(1);
		});

		it('still invokes on the leading edge of a new window when trailing is false', () => {
			const fn = vi.fn();
			const throttled = Throttle(fn, 50, { trailing: false });

			throttled();
			vi.advanceTimersByTime(50);
			throttled();

			expect(fn).toHaveBeenCalledTimes(2);
		});

		it('cancel() is a safe no-op when trailing is false (nothing pending)', () => {
			const fn = vi.fn();
			const throttled = Throttle(fn, 50, { trailing: false });

			throttled();
			throttled();
			expect(() => throttled.cancel()).not.toThrow();
			expect(fn).toHaveBeenCalledTimes(1);
		});
	});
});

describe('KeyedThrottle', () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.useRealTimers();
	});

	it('throttles independently per key', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string>(fn, 100);

		throttled('a');
		throttled('a');
		throttled('b');

		expect(fn).toHaveBeenCalledTimes(2);
	});

	it('does not let one key`s throttle window suppress another key', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string>(fn, 100);

		throttled('a');
		vi.advanceTimersByTime(10);
		throttled('b');

		expect(fn).toHaveBeenCalledTimes(2);
	});

	it('reschedules a trailing call per key by default', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string>(fn, 100);

		throttled('a');
		throttled('a');
		expect(fn).toHaveBeenCalledTimes(1);

		vi.advanceTimersByTime(100);
		expect(fn).toHaveBeenCalledTimes(2);
	});

	it('drops suppressed calls per key when trailing is false', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string>(fn, 100, { trailing: false });

		throttled('entity-1');
		throttled('entity-1');
		throttled('entity-1');
		expect(fn).toHaveBeenCalledTimes(1);

		vi.advanceTimersByTime(200);
		expect(fn).toHaveBeenCalledTimes(1);

		// A different key is unaffected by entity-1's throttle window.
		throttled('entity-2');
		expect(fn).toHaveBeenCalledTimes(2);
	});

	it('calls again for the same key after its window has elapsed (trailing: false)', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string>(fn, 50, { trailing: false });

		throttled('a');
		vi.advanceTimersByTime(50);
		throttled('a');

		expect(fn).toHaveBeenCalledTimes(2);
	});

	it('passes the call arguments through to fn', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string, [number]>(fn, 100);

		throttled('a', 42);

		expect(fn).toHaveBeenCalledWith('a', 42);
	});

	describe('cancel', () => {
		it('cancels the pending trailing call for a single key', () => {
			const fn = vi.fn();
			const throttled = KeyedThrottle<string>(fn, 100);

			throttled('a');
			throttled('a');
			throttled.cancel('a');

			vi.advanceTimersByTime(200);
			expect(fn).toHaveBeenCalledTimes(1);
		});

		it('does not cancel a different key`s pending trailing call', () => {
			const fn = vi.fn();
			const throttled = KeyedThrottle<string>(fn, 100);

			throttled('a');
			throttled('a');
			throttled('b');
			throttled('b');
			throttled.cancel('a');

			vi.advanceTimersByTime(200);
			// 'a' leading call only (trailing cancelled); 'b' leading + trailing.
			expect(fn).toHaveBeenCalledTimes(3);
		});

		it('cancels every key`s pending trailing call when called with no key', () => {
			const fn = vi.fn();
			const throttled = KeyedThrottle<string>(fn, 100);

			throttled('a');
			throttled('a');
			throttled('b');
			throttled('b');
			throttled.cancel();

			vi.advanceTimersByTime(200);
			expect(fn).toHaveBeenCalledTimes(2);
		});

		it('is a safe no-op for a key with no pending call', () => {
			const fn = vi.fn();
			const throttled = KeyedThrottle<string>(fn, 100);

			expect(() => throttled.cancel('never-called')).not.toThrow();
		});

		it('evicts the key`s entry from internal state, preventing unbounded growth', () => {
			const fn = vi.fn();
			const throttled = KeyedThrottle<string>(fn, 100);

			throttled('a');
			throttled('b');
			expect(throttled.size).toBe(2);

			throttled.cancel('a');
			expect(throttled.size).toBe(1);

			throttled.cancel('b');
			expect(throttled.size).toBe(0);
		});

		it('evicts every key`s entry when called with no key', () => {
			const fn = vi.fn();
			const throttled = KeyedThrottle<string>(fn, 100);

			throttled('a');
			throttled('b');
			throttled('c');
			expect(throttled.size).toBe(3);

			throttled.cancel();
			expect(throttled.size).toBe(0);
		});

		it('does not leave a stale state entry for many distinct keys after each is cancelled', () => {
			const fn = vi.fn();
			const throttled = KeyedThrottle<string>(fn, 100);

			for (let i = 0; i < 1000; i++) {
				const key = `key-${i}`;
				throttled(key);
				throttled.cancel(key);
			}

			expect(throttled.size).toBe(0);
		});

		it('preserves delayed trailing-invocation semantics unchanged after the eviction fix', () => {
			const fn = vi.fn();
			const throttled = KeyedThrottle<string>(fn, 100);

			throttled('a');
			throttled('a');
			throttled('a');
			expect(fn).toHaveBeenCalledTimes(1);

			vi.advanceTimersByTime(100);
			expect(fn).toHaveBeenCalledTimes(2);
		});
	});
});

describe('KeyedThrottle state pruning', () => {
	beforeEach(() => {
		vi.useFakeTimers();
	});

	afterEach(() => {
		vi.useRealTimers();
	});

	it('prunes keys whose window has elapsed on a later call', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string>(fn, 100, { trailing: false });

		for (let i = 0; i < 10_000; i++) {
			throttled(`key-${i}`);
		}
		expect(throttled.size).toBe(10_000);

		vi.advanceTimersByTime(100);
		throttled('fresh');
		expect(throttled.size).toBe(1);
	});

	it('treats a pruned key like a first call', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string>(fn, 100);

		throttled('a');
		vi.advanceTimersByTime(150);
		throttled('b');
		throttled('a');
		expect(fn).toHaveBeenCalledTimes(3);
	});

	it('keeps keys with a pending trailing call', () => {
		const fn = vi.fn();
		const throttled = KeyedThrottle<string>(fn, 100);

		throttled('a');
		throttled('a');
		vi.advanceTimersByTime(99);
		throttled('b');
		expect(throttled.size).toBe(2);
		vi.advanceTimersByTime(1);
		expect(fn).toHaveBeenCalledTimes(3);
	});
});
