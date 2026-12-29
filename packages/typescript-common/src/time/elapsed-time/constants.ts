import type { IDefaultUnitLabels, IFormats } from './types.js';

/**
 * Default unit label sets for all predefined formatting styles.
 * Provides pre-defined label configurations for concise, short, medium, and long time formats.
 *
 * Each style object maps time units (week, day, hour, minute, second, millisecond) to their labels.
 * Labels can be static strings (concise, short, medium) or functions that handle pluralization (long).
 * All label sets include a `style` property for runtime identification.
 *
 * @example
 * ```typescript
 * // Using concise labels: single-character abbreviations
 * const conciseLabel = DEFAULT_UNIT_LABELS.concise.hour;  // "h"
 *
 * // Using long labels: function-based with pluralization
 * const longLabel = DEFAULT_UNIT_LABELS.long.hour(1);     // "hour"
 * const longLabel2 = DEFAULT_UNIT_LABELS.long.hour(2);    // "hours"
 *
 * // Using medium labels: readable abbreviations
 * const mediumLabel = DEFAULT_UNIT_LABELS.medium.hour;    // "hour"
 * ```
 */
export const DEFAULT_UNIT_LABELS: IDefaultUnitLabels = {
	concise: {
		style: 'concise',
		day: 'd',
		hour: 'h',
		millisecond: 'ms',
		minute: 'm',
		second: 's',
		week: 'w',
	},
	long: {
		style: 'long',
		day: (value) => `${value === 1 ? 'day' : 'days'}`,
		hour: (value) => `${value === 1 ? 'hour' : 'hours'}`,
		millisecond: (value) => `${value === 1 ? 'millisecond' : 'milliseconds'}`,
		minute: (value) => `${value === 1 ? 'minute' : 'minutes'}`,
		second: (value) => `${value === 1 ? 'second' : 'seconds'}`,
		week: (value) => `${value === 1 ? 'week' : 'weeks'}`,
	},
	medium: {
		style: 'medium',
		day: 'day',
		hour: 'hour',
		millisecond: 'ms',
		minute: 'min',
		second: 'sec',
		week: 'week',
	},
	short: {
		style: 'short',
		day: 'd',
		hour: 'hr',
		millisecond: 'ms',
		minute: 'min',
		second: 'sec',
		week: 'wk',
	},
};
/**
 * Predefined format configurations for elapsed time formatting.
 * Each configuration provides unitLabels and optional display options for a specific format style.
 *
 * @remarks
 * The `long` format configuration defines pluralization logic for unit labels (e.g., "hour" vs "hours").
 * This logic is duplicated in the `ElapsedTime._FormatLong()` private method, which handles the special
 * formatting requirements of the long format with its own pluralization. Both locations must be kept in
 * sync when modifying singular/plural unit names. This duplication exists because the FORMATS constant
 * provides label templates while _FormatLong() handles the actual runtime transformation.
 */
export const FORMATS: IFormats = {
	/**
	 * Format like "1h 30m 45s"
	 */
	concise: {
		unitLabels: DEFAULT_UNIT_LABELS.concise,
	},
	/**
	 * Format like "1 hour 30 minutes 45 seconds" with proper pluralization
	 */
	long: {
		unitLabels: DEFAULT_UNIT_LABELS.long,
	},
	/**
	 * Format like "1 hour 30 min 45 sec"
	 */
	medium: {
		unitLabels: DEFAULT_UNIT_LABELS.medium,
	},
	/**
	 * Format showing only the most significant 2 units
	 */
	mostSignificant: {
		maxUnits: 2,
		unitLabels: DEFAULT_UNIT_LABELS.medium,
	},
	/**
	 * Format like "1hr 30min 45sec"
	 */
	short: {
		unitLabels: DEFAULT_UNIT_LABELS.short,
	},
	/**
	 * Format showing only hours and minutes like "1:30"
	 */
	time: {
		maxUnits: 2,
		unitLabels: {
			hour: (value) => `${value}:`,
			minute: (value) => `${value.toString().padStart(2, '0')}`,
			second: (value) => `:${value.toString().padStart(2, '0')}`,
		},
	},
	/**
	 * Format showing hours, minutes and seconds like "1:30:45"
	 */
	timeWithSeconds: {
		maxUnits: 3,
		unitLabels: {
			hour: (value) => `${value}:`,
			minute: (value) => `${value.toString().padStart(2, '0')}:`,
			second: (value) => `${value.toString().padStart(2, '0')}`,
		},
	},
};
