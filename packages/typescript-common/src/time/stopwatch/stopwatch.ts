import { BaseError, type TErrorMetadata } from '../../error/base-error.js';
import { ElapsedTime } from '../elapsed-time/elapsed-time.js';
import { StopwatchEntry } from './entry.js';
/**
 * Error thrown by Stopwatch when an invalid operation is attempted.
 *
 * @example
 * ```typescript
 * const sw = new Stopwatch();
 * sw.Start();
 * sw.Stop();
 * sw.Resume(); // Throws StopwatchError
 * ```
 */
export class StopwatchError extends BaseError<TErrorMetadata> {
	/**
	 * @param message - Description of the stopwatch state error
	 */
	constructor(message: string, metadata: TErrorMetadata = {}) {
		super(message, { ...metadata, code: 'STOPWATCH_ERROR' });
	}
}
/**
 * Represents a stopwatch for measuring time intervals.
 *
 * A `Stopwatch` records a chronological list of {@link StopwatchEntry} timestamps
 * and can be started, stopped, paused, resumed, lapped, and reset. Time spent
 * paused is not counted. The elapsed time is computed from the recorded entries rather than an active timer, so it
 * is always accurate even after the stopwatch has been stopped.
 *
 * @example
 * ```typescript
 * // Basic start/stop usage
 * const sw = new Stopwatch();
 * sw.Start();
 * // ... do work ...
 * sw.Stop();
 * console.log(sw.Elapsed.Format('CONCISE')); // e.g. "1s 250ms"
 *
 * // Start immediately via constructor
 * const sw2 = new Stopwatch(true);
 * // ... do work ...
 * console.log(sw2.Elapsed.Format('MEDIUM')); // e.g. "2 sec 300 ms"
 * ```
 */
export class Stopwatch {
	private _times: StopwatchEntry[] = [];
	private _pausedAt: number | undefined = undefined;
	private _stopped = false;
	private _pausedTotal = 0;
	/**
	 * Creates a new `Stopwatch` instance.
	 *
	 * @param startImmediately - When `true`, calls {@link Start} automatically
	 *   so the stopwatch begins tracking time as soon as it is constructed.
	 *   Defaults to `false`.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch();          // not yet running
	 * const sw2 = new Stopwatch(true);     // running immediately
	 * ```
	 */
	constructor(startImmediately: boolean = false) {
		if (startImmediately) {
			this.Start();
		}
	}
	/**
	 * Whether the stopwatch is currently running (started and not paused/stopped).
	 *
	 * @returns `true` if the stopwatch has been started and is not currently paused or stopped.
	 */
	get Running(): boolean {
		return this.First !== undefined && this._pausedAt === undefined && !this._stopped;
	}
	/**
	 * Whether the stopwatch has been explicitly stopped via {@link Stop}.
	 *
	 * A stopped stopwatch cannot be resumed with {@link Resume} — call
	 * {@link Reset} and then {@link Start} to begin again.
	 *
	 * @returns `true` if {@link Stop} has been called, `false` if the stopwatch
	 *   is running, paused, or has never been started.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch(true);
	 * sw.Pause();
	 * console.log(sw.Stopped); // false — paused, not stopped
	 * sw.Stop();
	 * console.log(sw.Stopped); // true
	 * ```
	 */
	get Stopped(): boolean {
		return this._stopped;
	}
	/**
	 * The first entry recorded by this stopwatch (i.e. the start entry).
	 *
	 * @returns The first {@link StopwatchEntry}, or `undefined` if the stopwatch
	 *   has never been started.
	 */
	get First(): StopwatchEntry | undefined {
		return this._times.length === 0 ? undefined : this._times[0];
	}
	/**
	 * The most recently recorded entry.
	 *
	 * @returns The latest {@link StopwatchEntry}, or `undefined` if no entries
	 *   have been recorded yet.
	 */
	get Latest(): StopwatchEntry | undefined {
		return this._times.length === 0 ? undefined : this._times[this._times.length - 1];
	}
	/**
	 * The total time elapsed since the stopwatch was first started.
	 *
	 * - While the stopwatch is **running**, this reflects the time between the
	 *   first entry and `Date.now()`.
	 * - While the stopwatch is **paused or stopped**, this reflects the time
	 *   between the first entry and the moment it was paused/stopped.
	 * - Time spent in earlier pauses is not counted.
	 * - Returns an {@link ElapsedTime} of `0` if the stopwatch has never been started.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch(true);
	 * // ... 500ms later ...
	 * sw.Stop();
	 * console.log(sw.Elapsed.Format()); // "500ms"
	 * ```
	 */
	get Elapsed(): ElapsedTime {
		const current = Date.now();
		const first = this.First;
		if (!first) return new ElapsedTime(0);
		return new ElapsedTime(current - first.timestamp - this._pausedTime(current));
	}
	/**
	 * A shallow copy of all recorded {@link StopwatchEntry} objects in
	 * chronological order.
	 *
	 * Modifying the returned array does not affect the internal state.
	 */
	get Times(): StopwatchEntry[] {
		return [...this._times];
	}
	/**
	 * Alias for {@link Times}. Returns a shallow copy of all recorded entries.
	 */
	get Entries(): StopwatchEntry[] {
		return this.Times;
	}
	/**
	 * The timestamp (milliseconds since epoch) at which the stopwatch was last
	 * paused or stopped, or `undefined` if it is currently running.
	 */
	get PausedAt(): number | undefined {
		return this._pausedAt;
	}
	/**
	 * Starts the stopwatch by recording an initial timestamp entry.
	 *
	 * If the stopwatch has already been started, this is idempotent and the
	 * existing latest entry is returned without creating a new one.
	 *
	 * @returns The new start entry if the stopwatch was not running,
	 *   or the existing latest entry if `Start()` was called while already running.
	 *   Check `this.Running` before calling to distinguish the two cases.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch();
	 * const entry = sw.Start();
	 * console.log(sw.Running); // true
	 * ```
	 */
	Start(): StopwatchEntry | undefined {
		if (this.Latest) return this.Latest;
		this._pausedAt = undefined;
		return this._record(Date.now());
	}
	/**
	 * Stops the stopwatch by recording a final timestamp entry.
	 *
	 * - If the stopwatch is running or paused, the current time is recorded as
	 *   the stop entry. The elapsed time freezes now, or stays at the moment of
	 *   the pause, and `Resume` is no longer allowed.
	 * - If the stopwatch has already been stopped, the latest entry is returned
	 *   unchanged (idempotent).
	 * - If the stopwatch was never started, returns `undefined`.
	 *
	 * @returns The stop {@link StopwatchEntry}, or `undefined` if the stopwatch
	 *   had not been started.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch(true);
	 * // ... some work ...
	 * const stopEntry = sw.Stop();
	 * console.log(sw.Running); // false
	 * console.log(sw.Elapsed.Format()); // e.g. "500ms"
	 * ```
	 */
	Stop(): StopwatchEntry | undefined {
		const latest = this.Latest;
		if (!latest) return undefined;
		// Already stopped: return the latest entry unchanged (idempotent)
		if (this._stopped) return latest;
		const current = Date.now();
		// A paused stopwatch stays frozen at the moment it was paused
		this._pausedAt ??= current;
		this._stopped = true;
		return this._record(current);
	}

	/**
	 * Pauses the stopwatch, freezing the elapsed time at the current moment.
	 *
	 * If the stopwatch has not been started, returns `undefined`. Unlike {@link Stop},
	 * `Pause` does not record a new timestamp entry — it only sets the internal
	 * pause marker so that subsequent reads of {@link Elapsed} return a frozen value.
	 * Pausing an already paused or stopped stopwatch changes nothing.
	 *
	 * @returns The latest {@link StopwatchEntry} at the time of pausing, or `undefined`
	 *   if the stopwatch had not been started.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch(true);
	 * // ... 200ms ...
	 * sw.Pause();
	 * // ... 500ms later ...
	 * console.log(sw.Elapsed.Format()); // still "200ms"
	 * sw.Resume();
	 * ```
	 */
	Pause(): StopwatchEntry | undefined {
		const latest = this.Latest;
		if (!latest) return undefined;
		// Pausing again, or after stopping, must not move the frozen moment
		this._pausedAt ??= Date.now();
		return latest;
	}
	/**
	 * Resumes the stopwatch from a paused state. Returns `undefined` if the stopwatch
	 * is running but not paused. Throws `StopwatchError` if the stopwatch has been
	 * stopped (see `@throws`). Has no effect in either non-paused case beyond
	 * returning `undefined`.
	 *
	 * @throws {StopwatchError} When the stopwatch has been stopped (i.e., {@link Stop}
	 *   has been called). Call {@link Reset} and {@link Start} to begin again.
	 *
	 * @returns A new {@link StopwatchEntry} recording the resume timestamp if the
	 *   stopwatch was paused, or `undefined` if the stopwatch is running but not paused.
	 *   Note: throws (does not return `undefined`) if the stopwatch has been stopped.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch(true);
	 * sw.Pause();
	 * const resumeEntry = sw.Resume();
	 * console.log(sw.Running); // true
	 * ```
	 */
	Resume(): StopwatchEntry | undefined {
		if (this._stopped) {
			throw new StopwatchError('Cannot resume after stopwatch has been stopped');
		}
		if (this._pausedAt === undefined) return undefined;
		const current = Date.now();
		this._pausedTotal = this._pausedTime(current);
		this._pausedAt = undefined;
		return this._record(current);
	}
	/**
	 * Records a click entry at the current moment without changing the
	 * running/paused state.
	 *
	 * If the stopwatch has no entries yet, the first click implicitly starts it.
	 * Use this for arbitrary timestamp recording or as the building block for
	 * {@link Lap}.
	 *
	 * @returns The newly recorded {@link StopwatchEntry}.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch(true);
	 * const mark = sw.Click();
	 * console.log(mark.Elapsed.Format()); // time since last click / start
	 * ```
	 */
	Click(): StopwatchEntry {
		const current = Date.now();
		if (this._times.length === 0) {
			// First click starts the stopwatch
			this._pausedAt = undefined;
		}
		return this._record(current);
	}
	/**
	 * Records a lap by clicking the stopwatch and returning the elapsed time
	 * since the previous entry.
	 *
	 * Internally calls {@link Click} to record a new entry, then returns the
	 * time between the new entry and the previous one, not counting pauses.
	 * Returns `ElapsedTime(0)` if this is the very first entry recorded.
	 *
	 * @returns An {@link ElapsedTime} representing the lap duration.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch(true);
	 * // ... 300ms ...
	 * const lap1 = sw.Lap(); // ~300ms
	 * // ... 150ms ...
	 * const lap2 = sw.Lap(); // ~150ms
	 * ```
	 */
	Lap(): ElapsedTime {
		const previousLatest = this.Latest;
		const newEntry = this.Click();
		if (!previousLatest) {
			return new ElapsedTime(0);
		}
		return newEntry.Elapsed;
	}
	/**
	 * Resets the stopwatch to its initial state by clearing all recorded entries
	 * and removing any pause/stop marker.
	 *
	 * After calling `Reset()`, the stopwatch is in the same state as a freshly
	 * constructed instance. Call {@link Start} to begin timing again.
	 *
	 * @example
	 * ```typescript
	 * const sw = new Stopwatch(true);
	 * sw.Stop();
	 * sw.Reset();
	 * console.log(sw.Running); // false
	 * console.log(sw.Times);   // []
	 * ```
	 */
	Reset(): void {
		this._times = [];
		this._pausedAt = undefined;
		this._stopped = false;
		this._pausedTotal = 0;
	}

	/** Total time spent paused up to `now`, including a pause still in progress. */
	private _pausedTime(now: number): number {
		return this._pausedTotal + (this._pausedAt === undefined ? 0 : now - this._pausedAt);
	}

	private _record(timestamp: number): StopwatchEntry {
		const entry = new StopwatchEntry(timestamp, this, this._times.length, this._pausedTime(timestamp));
		this._times.push(entry);
		return entry;
	}
}
