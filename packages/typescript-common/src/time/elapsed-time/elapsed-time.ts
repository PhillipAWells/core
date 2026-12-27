import { DEFAULT_UNIT_LABELS, FORMATS } from './constants.js';
import { ApplyDefaultOptions } from './utils.js';
import type { ITimeElapsedFormatOptions, TTimeElapsedFormats, IFormatConfig, IFormats, ITimeUnitValue, TTimeUnit } from './types.js';
// Time conversion constants
const MS_PER_SECOND = 1000;
const SECONDS_PER_MINUTE = 60;
const MINUTES_PER_HOUR = 60;
const HOURS_PER_DAY = 24;
const DAYS_PER_WEEK = 7;
const PRECISION_DECIMAL_PLACES = 3;
// Regex to replace underscores in format style names
const UNDERSCORE_REGEX = /_/g;

type IUnitLabels = NonNullable<ITimeElapsedFormatOptions['unitLabels']>;
// Format key aliases for case-insensitive matching
const FORMAT_ALIASES: Record<string, string> = {
	mostsignificant: 'mostSignificant',
	timewithseconds: 'timeWithSeconds',
};
/**
 * Represents a duration of time with formatting and calculation capabilities.
 */
export class ElapsedTime {
	/** Whether the elapsed time represents a negative duration */
	private _isNegative = false;
	/** The total duration in milliseconds (always positive, sign stored in isNegative) */
	private _totalMilliseconds = 0;
	// Cached calculations for better performance - computed on-demand
	// Note: These fields are assigned by _calculateTimeValues() and should not be readonly
	/** Cached total seconds value */
	private _totalSeconds = 0;
	/** Cached total minutes value */
	private _totalMinutes = 0;
	/** Cached total hours value */
	private _totalHours = 0;
	/** Cached total days value */
	private _totalDays = 0;
	/** Cached seconds component (excluding complete minutes) */
	private _seconds = 0;
	/** Cached minutes component (excluding complete hours) */
	private _minutes = 0;
	/** Cached hours component (excluding complete days) */
	private _hours = 0;
	/** Cached days component (excluding complete weeks) */
	private _days = 0;
	/** Cached weeks component */
	private _weeks = 0;
	/** Cached milliseconds component (excluding complete seconds) */
	private _milliseconds = 0;
	/** Flag to track whether cached values have been calculated */
	private _valuesCalculated = false;
	/**
	 * Cache object for computed property values when in stopped/paused state.
	 * Stores the last computed property value to avoid recalculation on repeated access.
	 * Cleared when TotalMilliseconds is set (instance becomes mutable again).
	 */
	private _propertyCache: Record<string, number> = {};
	/**
	 * Creates a new ElapsedTime instance.
	 * @param milliseconds - The total number of milliseconds.
	 */
	constructor(milliseconds: number) {
		this._totalMilliseconds = Math.abs(milliseconds);
		this._isNegative = milliseconds < 0;
	}
	/**
	 * Calculate all time unit values for efficient access.
	 * This method performs the core time decomposition calculations and caches
	 * the results to avoid redundant computation on subsequent property access.
	 *
	 * The calculation process:
	 * 1. Converts total milliseconds to larger units (seconds, minutes, hours, days)
	 * 2. Calculates component values using modulo operations
	 * 3. Caches all results with the _valuesCalculated flag
	 *
	 * @private
	 *
	 * @example
	 * ```typescript
	 * // Internal usage - called automatically when accessing time properties
	 * const elapsed = new ElapsedTime(93784000);  // 26h 3m 4s
	 * // First access triggers calculation
	 * console.log(elapsed.Hours);     // 2 (26 % 24)
	 * console.log(elapsed.TotalHours); // 26
	 * ```
	 */
	private _calculateTimeValues() {
		if (this._valuesCalculated) return;
		this._totalSeconds = Math.floor(this._totalMilliseconds / MS_PER_SECOND);
		this._totalMinutes = Math.floor(this._totalSeconds / SECONDS_PER_MINUTE);
		this._totalHours = Math.floor(this._totalMinutes / MINUTES_PER_HOUR);
		this._totalDays = Math.floor(this._totalHours / HOURS_PER_DAY);
		this._weeks = Math.floor(this._totalDays / DAYS_PER_WEEK);
		this._days = this._totalDays % DAYS_PER_WEEK;
		this._hours = this._totalHours % HOURS_PER_DAY;
		this._minutes = this._totalMinutes % MINUTES_PER_HOUR;
		this._seconds = this._totalSeconds % SECONDS_PER_MINUTE;
		this._milliseconds = this._totalMilliseconds % MS_PER_SECOND;
		this._valuesCalculated = true;
	}
	/**
	 * Get a cached property value, computing and caching it if necessary.
	 * For stopped/paused instances (where TotalMilliseconds doesn't change),
	 * this returns the cached value on subsequent accesses, avoiding repeated
	 * property getter indirection and computation.
	 *
	 * @param key - Cache key identifying the property
	 * @param getter - Function to compute the value if not cached
	 * @returns The cached or newly computed value
	 * @private
	 */
	private _getCachedProperty(key: string, getter: () => number): number {
		// Check if value is already cached
		if (key in this._propertyCache) {
			return this._propertyCache[key]!;
		}
		// Compute and cache the value
		const value = getter();
		this._propertyCache[key] = value;
		return value;
	}
	/**
	 * Gets the number of weeks in the elapsed time.
	 */
	get Weeks(): number {
		return this._getCachedProperty('weeks', () => {
			this._calculateTimeValues();
			return this._weeks;
		});
	}
	/**
	 * Gets the number of days in the elapsed time (excluding complete weeks).
	 */
	get Days(): number {
		return this._getCachedProperty('days', () => {
			this._calculateTimeValues();
			return this._days;
		});
	}
	/**
	 * Gets the total number of days in the elapsed time.
	 */
	get TotalDays(): number {
		return this._getCachedProperty('totalDays', () => {
			this._calculateTimeValues();
			return this._totalDays;
		});
	}
	/**
	 * Gets the number of hours in the elapsed time (excluding complete days).
	 */
	get Hours(): number {
		return this._getCachedProperty('hours', () => {
			this._calculateTimeValues();
			return this._hours;
		});
	}
	private static _pad(value: number, length: number): string {
		return value.toString().padStart(length, '0');
	}
	/**
	 * Gets the hours component as a padded string.
	 * @param length - The minimum length to pad to (default: 2).
	 * @returns The zero-padded string.
	 */
	HoursPadded(length: number = 2): string {
		return ElapsedTime._pad(this.Hours, length);
	}
	/**
	 * Gets the total number of hours in the elapsed time.
	 */
	get TotalHours(): number {
		return this._getCachedProperty('totalHours', () => {
			this._calculateTimeValues();
			return this._totalHours;
		});
	}
	/**
	 * Gets the total hours as a padded string.
	 * @param length - The minimum length to pad to (default: 2).
	 * @returns The zero-padded string.
	 */
	TotalHoursPadded(length: number = 2): string {
		return ElapsedTime._pad(this.TotalHours, length);
	}
	/**
	 * Gets the number of minutes in the elapsed time (excluding complete hours).
	 */
	get Minutes(): number {
		return this._getCachedProperty('minutes', () => {
			this._calculateTimeValues();
			return this._minutes;
		});
	}
	/**
	 * Gets the minutes component as a padded string.
	 * @param length - The minimum length to pad to (default: 2).
	 * @returns The zero-padded string.
	 */
	MinutesPadded(length: number = 2): string {
		return ElapsedTime._pad(this.Minutes, length);
	}
	/**
	 * Gets the total number of minutes in the elapsed time.
	 */
	get TotalMinutes(): number {
		return this._getCachedProperty('totalMinutes', () => {
			this._calculateTimeValues();
			return this._totalMinutes;
		});
	}
	/**
	 * Gets the total minutes as a padded string.
	 * @param length - The minimum length to pad to (default: 2).
	 * @returns The zero-padded string.
	 */
	TotalMinutesPadded(length: number = 2): string {
		return ElapsedTime._pad(this.TotalMinutes, length);
	}
	/**
	 * Gets the number of seconds in the elapsed time (excluding complete minutes).
	 */
	get Seconds(): number {
		return this._getCachedProperty('seconds', () => {
			this._calculateTimeValues();
			return this._seconds;
		});
	}
	/**
	 * Gets the seconds component as a padded string.
	 * @param length - The minimum length to pad to (default: 2).
	 * @returns The zero-padded string.
	 */
	SecondsPadded(length: number = 2): string {
		return ElapsedTime._pad(this.Seconds, length);
	}
	/**
	 * Gets the total number of seconds in the elapsed time.
	 */
	get TotalSeconds(): number {
		return this._getCachedProperty('totalSeconds', () => {
			this._calculateTimeValues();
			return this._totalSeconds;
		});
	}
	/**
	 * Gets the total seconds as a padded string.
	 * @param length - The minimum length to pad to (default: 2).
	 * @returns The zero-padded string.
	 */
	TotalSecondsPadded(length: number = 2): string {
		return ElapsedTime._pad(this.TotalSeconds, length);
	}
	/**
	 * Gets the number of milliseconds in the elapsed time (excluding complete seconds).
	 */
	get Milliseconds(): number {
		return this._getCachedProperty('milliseconds', () => {
			this._calculateTimeValues();
			return this._milliseconds;
		});
	}
	/**
	 * Gets the milliseconds component as a padded string.
	 * @param length - The minimum length to pad to (default: 3).
	 * @returns The zero-padded string.
	 */
	MillisecondsPadded(length: number = PRECISION_DECIMAL_PLACES): string {
		return ElapsedTime._pad(this.Milliseconds, length);
	}
	/**
	 * Checks if the elapsed time represents a negative duration.
	 */
	get IsNegative(): boolean {
		return this._isNegative;
	}
	/**
	 * Gets the total number of milliseconds in the elapsed time.
	 */
	get TotalMilliseconds(): number {
		return this._totalMilliseconds;
	}
	/**
	 * Sets the total number of milliseconds in the elapsed time.
	 *
	 * @remarks
	 * **Mutates this instance.** `ElapsedTime` is typically treated as a value object.
	 * Prefer constructing a new `ElapsedTime` instance if possible. This setter clears
	 * the internal calculation cache.
	 */
	set TotalMilliseconds(value: number) {
		this._isNegative = value < 0;
		this._totalMilliseconds = Math.abs(value);
		this._valuesCalculated = false;
		this._propertyCache = {};
	}
	/**
	 * Get the total milliseconds as a padded string.
	 *
	 * @param length - The minimum length to pad to (default: 3)
	 * @returns The total milliseconds as a zero-padded string
	 *
	 * @example
	 * ```typescript
	 * const elapsed = new ElapsedTime(5750);
	 * console.log(elapsed.TotalMillisecondsPadded());   // "5750"
	 * console.log(elapsed.TotalMillisecondsPadded(6));  // "005750"
	 * ```
	 */
	TotalMillisecondsPadded(length: number = PRECISION_DECIMAL_PLACES): string {
		return ElapsedTime._pad(this.TotalMilliseconds, length);
	}
	/**
	 * Create a new ElapsedTime instance from start and stop timestamps.
	 * Convenience method for calculating elapsed time between two points in time.
	 *
	 * @param start - The start time in milliseconds (typically from Date.now() or performance.now())
	 * @param stop - The stop time in milliseconds
	 * @returns A new ElapsedTime instance representing the duration between start and stop
	 *
	 * @example
	 * ```typescript
	 * const start = Date.now();
	 * // ... some operation that takes time ...
	 * const end = Date.now();
	 * const duration = ElapsedTime.From(start, end);
	 * console.log(duration.Format('concise')); // "1s 250ms"
	 * ```
	 *
	 * @example
	 * ```typescript
	 * // Using with performance.now() for high precision
	 * const start = performance.now();
	 * await someAsyncOperation();
	 * const end = performance.now();
	 * const duration = ElapsedTime.From(start, end);
	 * console.log(duration.Format('medium')); // "1 sec 250 ms"
	 * ```
	 */
	static From(start: number, stop: number): ElapsedTime {
		return new ElapsedTime(stop - start);
	}
	/**
	 * Format a duration of time using static method convenience.
	 * Creates a temporary ElapsedTime instance and formats it in one operation.
	 *
	 * @param milliseconds - The total number of milliseconds to format
	 * @param format - The format string or predefined format name (default: `'concise'`)
	 * @param options - Formatting options of type ITimeElapsedFormatOptions for customization
	 * @returns The formatted time string
	 *
	 * @example
	 * ```typescript
	 * // Quick formatting without creating an instance
	 * console.log(ElapsedTime.Format(3661000));            // "1h 1m 1s"
	 * console.log(ElapsedTime.Format(3661000, 'long'));    // "1 hour 1 minute 1 second"
	 *
	 * // With custom options
	 * const options = { maxUnits: 2, showZeroValues: false };
	 * console.log(ElapsedTime.Format(3661000, 'medium', options)); // "1 hour 1 min"
	 * ```
	 */
	static Format(milliseconds: number, format: TTimeElapsedFormats = 'concise', options: Partial<ITimeElapsedFormatOptions> = {}): string {
		const elapsedTime = new ElapsedTime(milliseconds);
		return elapsedTime.Format(format, options);
	}
	/**
	 * Format the elapsed time according to the specified format and options.
	 * This is the primary formatting method that handles all predefined formats
	 * and custom formatting configurations.
	 *
	 * Available predefined formats:
	 * - **`'concise'`**: "1h 30m 45s" - Ultra-compact with single-letter units
	 * - **`'short'`**: "1hr 30min 45sec" - Abbreviated but readable units
	 * - **`'medium'`**: "1 hour 30 min 45 sec" - Balanced readability and length
	 * - **`'long'`**: "1 hour 30 minutes 45 seconds" - Full words with proper pluralization
	 * - **`'mostSignificant'`**: Shows only the 2 most significant units
	 * - **`'time'`**: "1:30" - Clock-style hours:minutes format
	 * - **`'timeWithSeconds'`**: "1:30:45" - Extended clock format with seconds
	 *
	 * @param format - The format string or predefined format name (default: `'concise'`)
	 * @param options - Formatting options of type ITimeElapsedFormatOptions for fine-tuned control
	 * @returns The formatted time string
	 *
	 * @example
	 * ```typescript
	 * const elapsed = new ElapsedTime(5425000);  // 1h 30m 25s
	 *
	 * // Predefined formats
	 * elapsed.Format('concise');          // "1h 30m 25s"
	 * elapsed.Format('short');            // "1hr 30min 25sec"
	 * elapsed.Format('medium');           // "1 hour 30 min 25 sec"
	 * elapsed.Format('long');             // "1 hour 30 minutes 25 seconds"
	 * elapsed.Format('time');             // "1:30"
	 * elapsed.Format('timeWithSeconds');  // "1:30:25"
	 * ```
	 *
	 * @example
	 * ```typescript
	 * // Custom formatting with options
	 * const elapsed = new ElapsedTime(-5425000);  // Negative duration
	 *
	 * const options = {
	 *   negativeValueFormat: 'Parenthesis',
	 *   maxUnits: 2,
	 *   showZeroValues: false
	 * };
	 *
	 * elapsed.Format('medium', options); // "(1 hour 30 min)"
	 * ```
	 *
	 * @example
	 * ```typescript
	 * // Custom labels
	 * const elapsed = new ElapsedTime(5425000);
	 *
	 * const customOptions = {
	 *   unitLabels: {
	 *     hour: 'hrs',
	 *     minute: 'mins',
	 *     second: 'secs'
	 *   }
	 * };
	 *
	 * elapsed.Format('concise', customOptions); // "1 hrs 30 mins 25 secs"
	 * ```
	 */
	Format(format: TTimeElapsedFormats = 'concise', options: Partial<ITimeElapsedFormatOptions> = {}): string {
		// Ensure all time values are calculated
		this._calculateTimeValues();
		let resolvedOptions = { ...options };
		// Handle predefined formats
		const stripped = format.toLowerCase().replace(UNDERSCORE_REGEX, '');
		const formatKey = FORMAT_ALIASES[stripped] ?? stripped;
		if (formatKey in FORMATS) {
			resolvedOptions = { ...FORMATS[formatKey as keyof IFormats], ...options };
		}
		const appliedOptions = ApplyDefaultOptions(resolvedOptions);
		// Special case for LONG format which needs pluralization
		if (formatKey === 'long') {
			return this._formatLong(appliedOptions);
		}
		const hasCustomLabels = options.unitLabels !== undefined;
		return this._formatUsingTokens(appliedOptions, formatKey, hasCustomLabels);
	}
	/**
	 * Special formatter for LONG format with proper pluralization.
	 * Handles the unique requirements of the LONG format which uses
	 * full English words with grammatically correct singular/plural forms.
	 *
	 * @param options - Formatting options with LONG-specific settings
	 * @returns Formatted string with proper pluralization (e.g., "1 hour 30 minutes")
	 * @private
	 *
	 * @example
	 * ```typescript
	 * // Internal usage - called automatically for LONG format
	 * const elapsed = new ElapsedTime(3661000);  // 1 hour, 1 minute, 1 second
	 * elapsed.Format('LONG'); // "1 hour 1 minute 1 second" (all singular)
	 *
	 * const elapsed2 = new ElapsedTime(7322000); // 2 hours, 2 minutes, 2 seconds
	 * elapsed2.Format('LONG'); // "2 hours 2 minutes 2 seconds" (all plural)
	 * ```
	 */
	private _formatLong(options: ITimeElapsedFormatOptions): string {
		const parts: string[] = [];
		// The built-in long labels are all pluralization functions.
		const longLabels = FORMATS.long.unitLabels as Record<TTimeUnit, (value: number) => string>;
		// Process each time unit in order of significance
		if (this._weeks > 0 || options.showZeroValues) {
			const label = longLabels.week(this._weeks);
			parts.push(`${this._weeks} ${label}`);
		}
		if (this._days > 0 || options.showZeroValues) {
			const label = longLabels.day(this._days);
			parts.push(`${this._days} ${label}`);
		}
		if (this._hours > 0 || options.showZeroValues) {
			const label = longLabels.hour(this._hours);
			parts.push(`${this._hours} ${label}`);
		}
		if (this._minutes > 0 || options.showZeroValues) {
			const label = longLabels.minute(this._minutes);
			parts.push(`${this._minutes} ${label}`);
		}
		if (this._seconds > 0 || options.showZeroValues) {
			const label = longLabels.second(this._seconds);
			parts.push(`${this._seconds} ${label}`);
		}
		if (this._milliseconds > 0 || options.showZeroValues) {
			const label = longLabels.millisecond(this._milliseconds);
			parts.push(`${this._milliseconds} ${label}`);
		}
		// Handle case where no parts were added
		if (parts.length === 0) {
			parts.push('0 seconds');
		}
		// Apply maxUnits if specified
		if (options.maxUnits && parts.length > options.maxUnits) {
			parts.length = options.maxUnits;
		}
		const formatted = parts.join(' ');
		// Apply negative formatting
		if (this.IsNegative) {
			return ElapsedTime._applyNegativeFormatting(formatted, options);
		}
		return formatted;
	}
	/**
	 * Format the elapsed time using the token-based formatting system.
	 * This is the main formatting engine that handles all predefined formats
	 * except LONG (which has special pluralization requirements).
	 *
	 * The method:
	 * 1. Creates an array of time units with their values
	 * 2. Filters and limits units based on options
	 * 3. Determines formatting approach (TIME vs standard formats)
	 * 4. Applies appropriate formatting and returns the result
	 *
	 * @param options - Complete formatting options with defaults applied
	 * @returns Formatted time string according to the specified format
	 * @private
	 *
	 * @example
	 * ```typescript
	 * // Internal usage - handles formats like CONCISE, SHORT, MEDIUM, TIME, etc.
	 * // Called automatically by Format() method for most format types
	 * ```
	 */
	private _formatUsingTokens(options: ITimeElapsedFormatOptions, formatKey = '', hasCustomLabels = false): string {
		// Define all available time units
		const units: ITimeUnitValue[] = [
			{ unit: 'week', value: this.Weeks },
			{ unit: 'day', value: this.Days },
			{ unit: 'hour', value: this.Hours },
			{ unit: 'minute', value: this.Minutes },
			{ unit: 'second', value: this.Seconds },
			{ unit: 'millisecond', value: this.Milliseconds },
		];
		// Filter and limit units based on options
		const filteredUnits = ElapsedTime._filterAndLimitUnits(units, options);
		const unitLabels = options.unitLabels ?? DEFAULT_UNIT_LABELS.medium;
		// Determine the formatting approach based on the resolved format key.
		// TIME and TIME_WITH_SECONDS use a colon-separated layout; all other
		// predefined and custom formats use the standard token layout.
		let formatted: string;
		const isTimeFormat = formatKey === 'time' || formatKey === 'timeWithSeconds';
		if (isTimeFormat) {
			formatted = ElapsedTime._formatTimeUnits(filteredUnits, unitLabels);
		} else {
			// Handle different format types
			formatted = ElapsedTime._formatStandardUnits(filteredUnits, unitLabels, formatKey, hasCustomLabels);
		}
		return this.IsNegative ? ElapsedTime._applyNegativeFormatting(formatted, options) : formatted;
	}
	/**
	 * Format time units for TIME and TIME_WITH_SECONDS formats
	 * These formats use special formatting with colons for displaying time (e.g., "1:30:45")
	 * @param units - Array of time units with their values
	 * @param unitLabels - Object containing label definitions for each time unit
	 * @returns Formatted time string with colons (e.g., "1:30:45")
	 * @private
	 */
	private static _formatTimeUnits(units: ITimeUnitValue[], unitLabels: IUnitLabels): string {
		return units
			.map(({ unit, value: _value }) => {
				const labelFunc = unitLabels[unit];
				if (!labelFunc) return '';
				return typeof labelFunc === 'function' ? labelFunc(_value) : '';
			})
			.join('');
	}
	/**
	 * Format units for standard (non-time) formats
	 * Handles different formatting styles including CONCISE, SHORT, MEDIUM, LONG, and custom formats
	 * @param units - Array of time units with their values
	 * @param unitLabels - Object containing label definitions for each time unit
	 * @param formatKey - The format key (concise, short, medium, etc.)
	 * @param hasCustomLabels - Whether custom labels were provided by the user
	 * @returns Formatted time string according to the specified format style
	 * @private
	 */
	private static _formatStandardUnits(units: ITimeUnitValue[], unitLabels: IUnitLabels, formatKey = '', hasCustomLabels = false): string {
		// Function-based labels: invoke each label function with the value (e.g. pluralization)
		if (Object.values(unitLabels).some((label) => typeof label === 'function')) {
			return units
				.map(({ unit, value }) => {
					const labelFunc = unitLabels[unit];
					if (!labelFunc) return '';
					const label = typeof labelFunc === 'function' ? labelFunc(value) : labelFunc;
					return `${value} ${label}`;
				})
				.join(' ');
		}
		// Detect the format style from the labels object or fall back to formatKey.
		// This check is more robust than reference equality: it works even if a copy
		// of the DEFAULT_UNIT_LABELS object is passed by external code.
		const labelStyle = (unitLabels as { style?: string }).style;
		const style = labelStyle || formatKey;
		// Check if these are truly custom labels (not from DEFAULT_UNIT_LABELS or a copy thereof).
		// If the labels have a recognized style property, treat them as default-style labels.
		const isDefaultStyle = labelStyle !== undefined && ['concise', 'short', 'medium', 'long'].includes(labelStyle);
		const hasActuallyCustomLabels = hasCustomLabels && !isDefaultStyle;
		// For CONCISE and SHORT formats with default labels (no custom override)
		// No space between value and label (e.g., "1h 30m" or "1hr 30min")
		if (!hasActuallyCustomLabels && (style === 'concise' || style === 'short')) {
			return units.map(({ unit, value }) => `${value}${unitLabels[unit]}`).join(' ');
		}
		// For MEDIUM format (e.g., "1 hour 30 min")
		if (style === 'medium' || style === '') {
			return units.map(({ unit, value }) => `${value} ${unitLabels[unit]}`).join(' ');
		}
		// Custom labels or other formats: join with a space so units are properly separated.
		return units
			.map(({ unit, value }) => {
				const label = unitLabels[unit];
				if (typeof label === 'undefined') return '';
				// Labels that begin with a space or punctuation already carry their
				// own leading separator, so skip the extra space.
				if (typeof label === 'string' && (label.startsWith(' ') || label.startsWith(','))) {
					return `${value}${label}`;
				}
				return `${value} ${label}`;
			})
			.join(' ');
	}
	/**
	 * Filter and limit time units based on formatting options.
	 * Applies showZeroValues and maxUnits options to determine which
	 * time components should be included in the final formatted output.
	 *
	 * @param units - All available time units with their calculated values
	 * @param options - Formatting options containing filtering rules
	 * @returns Filtered and limited array of time units for formatting
	 * @private
	 *
	 * @example
	 * ```typescript
	 * // Internal usage - handles cases like:
	 * // showZeroValues: false -> filters out units with value 0
	 * // maxUnits: 2 -> keeps only the first 2 significant units
	 * // All zero values -> ensures at least "0 seconds" is shown
	 * ```
	 */
	private static _filterAndLimitUnits(units: ITimeUnitValue[], options: ITimeElapsedFormatOptions): ITimeUnitValue[] {
		// Filter out zero values if not showing them
		let filteredUnits = options.showZeroValues ? units : units.filter((item) => item.value > 0);
		// Handle the case where all values are zero
		if (filteredUnits.length === 0) {
			// Show at least seconds as zero
			filteredUnits = [{ unit: 'second', value: 0 }];
		}
		// Limit the number of units if specified
		if (typeof options.maxUnits !== 'undefined' && filteredUnits.length > options.maxUnits) {
			filteredUnits.length = options.maxUnits;
		}
		return filteredUnits;
	}
	/**
	 * Apply negative value formatting based on user preferences.
	 * Wraps or modifies the formatted time string to indicate negative durations
	 * according to the specified negativeValueFormat option.
	 *
	 * @param output - The pre-formatted time string (positive representation)
	 * @param options - Formatting options containing negative value format preference
	 * @returns The formatted string with negative formatting applied if needed
	 * @private
	 *
	 * @example
	 * ```typescript
	 * // Internal usage - transforms positive format to negative representation:
	 * // NegativeSign: "1h 30m" -> "-1h 30m"
	 * // Parenthesis: "1h 30m" -> "(1h 30m)"
	 * // Brackets: "1h 30m" -> "[1h 30m]"
	 * // Empty: "1h 30m" -> "1h 30m" (no change)
	 * ```
	 */
	private static _applyNegativeFormatting(output: string, options: ITimeElapsedFormatOptions): string {
		switch (options.negativeValueFormat) {
			case 'NegativeSign':
				return `-${output}`;
			case 'Parenthesis':
				return `(${output})`;
			case 'Brackets':
				return `[${output}]`;
			case 'Empty':
			default:
				return output;
		}
	}
}
/**
 * Format elapsed time using the concise format with optional customization.
 * Convenience function that creates a temporary ElapsedTime instance and formats it.
 * Always uses the 'concise' format (e.g., "1h 30m 45s") with optional overrides.
 *
 * @param milliseconds - The total number of milliseconds to format
 * @param options - Optional formatting configuration to customize maxUnits and unitLabels
 * @returns The formatted time string in concise format
 *
 * @example
 * ```typescript
 * // Basic usage with default concise format
 * console.log(FormatElapsedTime(3661000));                // "1h 1m 1s"
 * console.log(FormatElapsedTime(5425000));                // "1h 30m 25s"
 *
 * // With maxUnits option
 * console.log(FormatElapsedTime(3661000, { maxUnits: 2 })); // "1h 1m"
 *
 * // With custom labels
 * const options = {
 *   unitLabels: {
 *     hour: 'hrs',
 *     minute: 'mins',
 *     second: 'secs'
 *   }
 * };
 * console.log(FormatElapsedTime(3661000, options)); // "1 hrs 1 mins 1 secs"
 * ```
 */
export function FormatElapsedTime(milliseconds: number, options?: IFormatConfig): string {
	const elapsedTime = new ElapsedTime(milliseconds);
	// Build options object from only the defined fields so we don't accidentally
	// override the 'concise' format's default unitLabels with undefined.
	const formatOptions: Partial<ITimeElapsedFormatOptions> = {};
	if (options?.maxUnits !== undefined) {
		formatOptions.maxUnits = options.maxUnits;
	}
	if (options?.unitLabels !== undefined) {
		formatOptions.unitLabels = options.unitLabels;
	}
	return elapsedTime.Format('concise', formatOptions);
}
