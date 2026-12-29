import { startTimer, type ITimer } from '../internal/timing.js';
import type { TAnyFunction } from './types.js';

/**
 * Configuration options shared by {@link Throttle} and {@link KeyedThrottle}.
 */
export interface IThrottleOptions {
	/**
	 * Whether a call arriving during the throttle window schedules a trailing invocation once the
	 * window elapses (`true`, the default) or is dropped entirely with no rescheduling of any
	 * kind (`false`).
	 * @default true
	 */
	trailing?: boolean;
}

/**
 * Creates a throttled version of `fn` that invokes at most once per `ms`
 * milliseconds, guaranteeing the final call in a burst is also executed
 * (unless `options.trailing` is set to `false`).
 *
 * The returned function also exposes a `.cancel()` method to discard any
 * pending trailing invocation (the pending call scheduled for the end of the
 * current throttle window). It does not undo the leading call that already ran and does not
 * reset the window, so a call right after `cancel()` is still throttled against the last run.
 * The trailing invocation uses the arguments of the most recent suppressed call; `fn`'s return
 * value is discarded and `this` is not forwarded. An error thrown by a trailing `fn` surfaces
 * from the timer callback, not to the caller.
 *
 * @remarks
 * Throttle differs from debounce in that it **rate-limits execution** to at most
 * once per `ms` milliseconds. The function executes immediately on the first call,
 * and subsequent calls are batched; the final pending call always executes (unless
 * `options.trailing` is `false`, in which case suppressed calls are dropped, not
 * rescheduled). Debounce, by contrast, **delays execution** until `ms` milliseconds
 * of silence have elapsed and resets the timer on each call.
 *
 * @template T - The wrapped function type
 * @param fn - The function to throttle
 * @param ms - Minimum interval in milliseconds between invocations
 * @param options - Optional configuration. `trailing` defaults to `true` (a suppressed call
 *   schedules a trailing invocation); set it to `false` to drop suppressed calls instead.
 * @returns A throttled function with a `.cancel()` method
 *
 * @example
 * ```typescript
 * const onScroll = Throttle(() => updatePosition(), 100);
 * window.addEventListener('scroll', onScroll);
 *
 * // Cancel a pending trailing call:
 * onScroll.cancel();
 * ```
 *
 * @example
 * ```typescript
 * // No-reschedule mode: calls during the window are dropped, not deferred.
 * const logError = Throttle(() => reportError(), 5000, { trailing: false });
 * ```
 */
export function Throttle<T extends TAnyFunction>(
	fn: T,
	ms: number,
	options: IThrottleOptions = {},
): ((...args: Parameters<T>) => void) & { cancel: () => void } {
	const trailing = options.trailing ?? true;
	let lastCall: number | undefined;
	let timer: ITimer | undefined;
	let latestArgs: Parameters<T>;

	function throttled(...args: Parameters<T>): void {
		const now = Date.now();
		// The first call goes through even when `ms` exceeds the time since the epoch
		const remaining = lastCall === undefined && ms > 0 ? 0 : ms - (now - (lastCall ?? 0));

		if (remaining <= 0) {
			timer?.cancel();
			timer = undefined;
			lastCall = now;
			fn(...args);
			return;
		}

		if (!trailing) {
			// No-reschedule mode: drop the call entirely, do not defer it.
			return;
		}

		latestArgs = args;
		timer ??= startTimer(() => {
			lastCall = Date.now();
			timer = undefined;
			fn(...latestArgs);
		}, remaining);
	}

	throttled.cancel = (): void => {
		timer?.cancel();
		timer = undefined;
	};

	return throttled;
}

/**
 * Per-key state tracked internally by {@link KeyedThrottle} for a single key.
 * @internal
 */
interface IKeyedThrottleState<TArgs extends unknown[]> {
	lastCall: number | undefined;
	timer: ITimer | undefined;
	latestArgs: TArgs;
}

/**
 * Creates a keyed throttled version of `fn` that invokes at most once per `ms` milliseconds
 * **per key**, rather than sharing one global throttle window across every call.
 *
 * Each distinct `key` gets its own independent `lastCall`/pending-timer state (backed
 * internally by a `Map<key, ...>`), so throttling one key never suppresses or delays calls for
 * a different key.
 *
 * @template K - The key type distinguishing independent throttle windows
 * @template TArgs - The arguments of `fn` after the key
 * @param fn - The function to throttle; it receives the key, then the other arguments of the call
 * @param ms - Minimum interval in milliseconds between invocations, per key
 * @param options - Optional configuration. `trailing` defaults to `true` (a suppressed call
 *   schedules a trailing invocation); set it to `false` to drop suppressed calls instead.
 * @returns A throttled function taking `key` as its first argument, with a `.cancel(key?)`
 *   method — cancels the pending trailing call for a single key, or every key if `key` is
 *   `undefined` (so `undefined` cannot be used as a key to cancel) — and a read-only `.size`
 *   property reporting how many keys currently have stored state.
 *
 * @remarks
 * State for a key is created on its first call. Entries whose window has elapsed and that have
 * no pending trailing call are pruned by a sweep that runs at most once per `ms` milliseconds
 * on a call (no timers), so the internal `Map` (and `.size`) stays bounded by the keys active
 * within roughly two windows. A pruned key behaves exactly like a new key (it fires
 * immediately), which is what an elapsed window implies anyway.
 *
 * `cancel(key)` (and the no-argument form) deletes the corresponding entry/entries from the
 * internal per-key state `Map` rather than merely clearing the pending timer, so cancelled keys
 * do not accumulate unboundedly over the life of the process for high-cardinality key spaces. One
 * observable consequence: a call for a key made after cancelling it is treated as a brand-new key
 * (its `lastCall` history is gone), so it fires immediately rather than being throttled against
 * the pre-cancellation window.
 *
 * @example
 * ```typescript
 * // At most one write per entity every 5 minutes; suppressed calls are dropped, not deferred.
 * const touch = KeyedThrottle((entityId: string) => recordAccess(entityId), 5 * 60_000, { trailing: false });
 * touch('entity-1');
 * touch('entity-1'); // dropped, within the window
 * touch('entity-2'); // independent window, runs immediately
 * ```
 */
export function KeyedThrottle<K, TArgs extends unknown[] = []>(
	fn: (key: K, ...args: TArgs) => unknown,
	ms: number,
	options: IThrottleOptions = {},
): ((key: K, ...args: TArgs) => void) & { cancel: (key?: K) => void; readonly size: number } {
	const trailing = options.trailing ?? true;
	const state = new Map<K, IKeyedThrottleState<TArgs>>();
	let lastSweep = 0;

	function sweep(now: number): void {
		if (now - lastSweep < ms) {
			return;
		}
		lastSweep = now;
		for (const [key, entry] of state) {
			if (entry.timer === undefined && now - (entry.lastCall ?? 0) >= ms) {
				state.delete(key);
			}
		}
	}

	function throttled(key: K, ...args: TArgs): void {
		sweep(Date.now());
		let entry = state.get(key);
		if (entry === undefined) {
			entry = { lastCall: undefined, timer: undefined, latestArgs: args };
			state.set(key, entry);
		}

		const now = Date.now();
		const remaining = entry.lastCall === undefined && ms > 0 ? 0 : ms - (now - (entry.lastCall ?? 0));

		if (remaining <= 0) {
			entry.timer?.cancel();
			entry.timer = undefined;
			entry.lastCall = now;
			fn(key, ...args);
			return;
		}

		if (!trailing) {
			// No-reschedule mode: drop the call entirely, do not defer it.
			return;
		}

		entry.latestArgs = args;
		entry.timer ??= startTimer(() => {
			const scheduledEntry = state.get(key);
			if (scheduledEntry === undefined) {
				return;
			}
			scheduledEntry.lastCall = Date.now();
			scheduledEntry.timer = undefined;
			fn(key, ...scheduledEntry.latestArgs);
		}, remaining);
	}

	throttled.cancel = (key?: K): void => {
		if (key === undefined) {
			for (const entry of state.values()) {
				entry.timer?.cancel();
			}
			state.clear();
			return;
		}

		const entry = state.get(key);
		if (entry !== undefined) {
			entry.timer?.cancel();
			state.delete(key);
		}
	};

	Object.defineProperty(throttled, 'size', {
		get: () => state.size,
		enumerable: true,
	});

	return throttled as typeof throttled & { readonly size: number };
}
