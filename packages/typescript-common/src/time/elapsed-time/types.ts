/**
 * Represents a single time unit with its numeric value.
 * Used internally for formatting operations to map unit names to their calculated values.
 *
 * @example
 * ```typescript
 * const hour: ITimeUnitValue = { unit: 'hour', value: 2 };
 * const minutes: ITimeUnitValue = { unit: 'minute', value: 30 };
 * ```
 */
export interface ITimeUnitValue {
	/** The time unit type (week, day, hour, minute, second, millisecond) */
	unit: TTimeUnit;
	/** The numeric value for this time unit */
	value: number;
}
/**
 * Complete formatting options for elapsed time output.
 * Controls how time values are displayed, including negative value handling, unit visibility, and label customization.
 *
 * @example
 * ```typescript
 * // Show at most 2 units, hide zero-valued units, wrap negative values in parentheses
 * const options: ITimeElapsedFormatOptions = {
 *   maxUnits: 2,
 *   showZeroValues: false,
 *   negativeValueFormat: 'Parenthesis'
 * };
 *
 * const elapsed = new ElapsedTime(-3661000);
 * elapsed.Format('medium', options); // "(1 hour 1 min)"
 * ```
 */
export interface ITimeElapsedFormatOptions {
	/** How to format negative values: 'Empty' (no indicator), 'NegativeSign' (prefix with -), 'Parenthesis' (wrap in parentheses), or 'Brackets' (wrap in brackets) */
	negativeValueFormat?: 'Empty' | 'NegativeSign' | 'Parenthesis' | 'Brackets' | undefined;
	/** Show zero value units in formatter output (default: false) */
	showZeroValues?: boolean | undefined;
	/** Maximum number of units in formatter output; 0 means no limit of its own, so the limit of the format applies */
	maxUnits?: number | undefined;
	/** Custom unit labels for formatter */
	unitLabels?:
		| {
				week?: string | ((_value: number) => string) | undefined;
				day?: string | ((_value: number) => string) | undefined;
				hour?: string | ((_value: number) => string) | undefined;
				minute?: string | ((_value: number) => string) | undefined;
				second?: string | ((_value: number) => string) | undefined;
				millisecond?: string | ((_value: number) => string) | undefined;
		  }
		| undefined;
}
/**
 * Predefined time format styles for elapsed time display.
 *
 * - `concise` - Ultra-compact single-letter units: "1h 30m 45s"
 * - `short` - Abbreviated readable units: "1hr 30min 45sec"
 * - `medium` - Balanced readability: "1 hour 30 min 45 sec"
 * - `long` - Full English words with pluralization: "1 hour 30 minutes 45 seconds"
 * - `mostSignificant` - Only the 2 most significant units: "1 hour 30 min"
 * - `time` - Clock format with hours and minutes: "1:30"
 * - `timeWithSeconds` - Extended clock format: "1:30:45"
 *
 * @example
 * ```typescript
 * const elapsed = new ElapsedTime(5425000); // 1h 30m 25s
 *
 * elapsed.Format('concise');      // "1h 30m 25s"
 * elapsed.Format('short');        // "1hr 30min 25sec"
 * elapsed.Format('medium');       // "1 hour 30 min 25 sec"
 * elapsed.Format('long');         // "1 hour 30 minutes 25 seconds"
 * ```
 */
export type TTimeElapsedFormats = 'concise' | 'short' | 'medium' | 'long' | 'mostSignificant' | 'time' | 'timeWithSeconds';
/**
 * Available time unit types for elapsed time calculations and formatting.
 * Each unit represents a standard time component used in duration decomposition.
 *
 * @example
 * ```typescript
 * const units: TTimeUnit[] = ['week', 'day', 'hour', 'minute', 'second', 'millisecond'];
 * ```
 */
export type TTimeUnit = 'week' | 'day' | 'hour' | 'minute' | 'second' | 'millisecond';
/**
 * Static string label for a time unit.
 * Used for format styles that use fixed labels regardless of value (e.g., "h", "min", "sec").
 *
 * @example
 * ```typescript
 * const label: TUnitLabelString = "h";
 * const label2: TUnitLabelString = "hour";
 * ```
 */
export type TUnitLabelString = string;
/**
 * Function that generates a time unit label with support for pluralization.
 * Accepts the numeric value and returns the appropriate label string.
 *
 * @param value - The numeric value to determine singular/plural form
 * @returns The appropriate label string (e.g., "hour" or "hours")
 *
 * @example
 * ```typescript
 * const pluralize: TUnitLabelFunction = (value: number) =>
 *   value === 1 ? 'hour' : 'hours';
 *
 * console.log(pluralize(1)); // "hour"
 * console.log(pluralize(2)); // "hours"
 * ```
 */
export type TUnitLabelFunction = (value: number) => string;
/**
 * Unit label as either a static string or a function with pluralization support.
 * Allows flexible label definitions for different formatting styles.
 *
 * @example
 * ```typescript
 * // Static string label
 * const label1: TUnitLabel = "h";
 *
 * // Function-based label with pluralization
 * const label2: TUnitLabel = (value: number) => value === 1 ? 'hour' : 'hours';
 * ```
 */
export type TUnitLabel = TUnitLabelString | TUnitLabelFunction;
/**
 * Mapping of time units to their corresponding labels.
 * Base interface that all unit label configurations implement.
 *
 * @example
 * ```typescript
 * const labels: IUnitLabelMap = {
 *   millisecond: 'ms',
 *   second: 's',
 *   minute: 'm',
 *   hour: 'h',
 *   day: 'd',
 *   week: 'w'
 * };
 * ```
 */
export interface IUnitLabelMap {
	/** Label for milliseconds */
	millisecond: TUnitLabel;
	/** Label for seconds */
	second: TUnitLabel;
	/** Label for minutes */
	minute: TUnitLabel;
	/** Label for hours */
	hour: TUnitLabel;
	/** Label for days */
	day: TUnitLabel;
	/** Label for weeks */
	week: TUnitLabel;
}
/**
 * Concise format style with single-character unit labels.
 * Used for ultra-compact time representations (e.g., "1h 30m 45s").
 *
 * @example
 * ```typescript
 * const labels: IConciseUnitLabels = {
 *   style: 'concise',
 *   millisecond: 'ms',
 *   second: 's',
 *   minute: 'm',
 *   hour: 'h',
 *   day: 'd',
 *   week: 'w'
 * };
 * ```
 */
export interface IConciseUnitLabels extends IUnitLabelMap {
	readonly style?: 'concise';
	millisecond: 'ms';
	second: 's';
	minute: 'm';
	hour: 'h';
	day: 'd';
	week: 'w';
}
/**
 * Long format style with full English words and proper pluralization support.
 * Used for readable time representations (e.g., "1 hour 30 minutes 45 seconds").
 * All labels are functions that handle singular/plural forms based on the value.
 *
 * @example
 * ```typescript
 * const labels: ILongUnitLabels = {
 *   style: 'long',
 *   hour: (value) => value === 1 ? 'hour' : 'hours',
 *   minute: (value) => value === 1 ? 'minute' : 'minutes'
 * };
 *
 * labels.hour(1);  // "hour"
 * labels.hour(2);  // "hours"
 * ```
 */
export interface ILongUnitLabels extends IUnitLabelMap {
	readonly style?: 'long';
	millisecond: TUnitLabelFunction;
	second: TUnitLabelFunction;
	minute: TUnitLabelFunction;
	hour: TUnitLabelFunction;
	day: TUnitLabelFunction;
	week: TUnitLabelFunction;
}
/**
 * Medium format style with abbreviated but readable unit labels.
 * Provides a balanced middle ground between concise and long formats.
 * Used for moderately compact time representations (e.g., "1 hour 30 min 45 sec").
 *
 * @example
 * ```typescript
 * const labels: IMediumUnitLabels = {
 *   style: 'medium',
 *   millisecond: 'ms',
 *   second: 'sec',
 *   minute: 'min',
 *   hour: 'hour',
 *   day: 'day',
 *   week: 'week'
 * };
 * ```
 */
export interface IMediumUnitLabels extends IUnitLabelMap {
	readonly style?: 'medium';
	millisecond: 'ms';
	second: 'sec';
	minute: 'min';
	hour: 'hour';
	day: 'day';
	week: 'week';
}
/**
 * Short format style with short but readable abbreviations.
 * Provides compact labels that remain more readable than concise format.
 * Used for semi-compact time representations (e.g., "1hr 30min 45sec").
 *
 * @example
 * ```typescript
 * const labels: IShortUnitLabels = {
 *   style: 'short',
 *   millisecond: 'ms',
 *   second: 'sec',
 *   minute: 'min',
 *   hour: 'hr',
 *   day: 'd',
 *   week: 'wk'
 * };
 * ```
 */
export interface IShortUnitLabels extends IUnitLabelMap {
	readonly style?: 'short';
	millisecond: 'ms';
	second: 'sec';
	minute: 'min';
	hour: 'hr';
	day: 'd';
	week: 'wk';
}
/**
 * Complete set of default unit label configurations for all predefined formatting styles.
 * Maps format style names to their corresponding unit label sets.
 *
 * @example
 * ```typescript
 * const conciseLabels = {
 *   concise: { style: 'concise', hour: 'h', minute: 'm', second: 's' },
 *   long: { style: 'long', hour: (v) => v === 1 ? 'hour' : 'hours' },
 *   medium: { style: 'medium', hour: 'hour', minute: 'min', second: 'sec' },
 *   short: { style: 'short', hour: 'hr', minute: 'min', second: 'sec' }
 * };
 * ```
 */
export interface IDefaultUnitLabels {
	concise: IConciseUnitLabels;
	long: ILongUnitLabels;
	medium: IMediumUnitLabels;
	short: IShortUnitLabels;
}
/**
 * Configuration options for the FormatElapsedTime convenience function.
 * Allows customization of the output format through maxUnits and custom unit labels.
 * Always formats using the 'concise' style with optional overrides.
 *
 * @example
 * ```typescript
 * // Limit to 2 units
 * const config1: IFormatConfig = { maxUnits: 2 };
 * FormatElapsedTime(5425000, config1); // "1h 30m"
 *
 * // Custom labels
 * const config2: IFormatConfig = {
 *   unitLabels: { hour: 'hrs', minute: 'mins', second: 'secs' }
 * };
 * FormatElapsedTime(3661000, config2); // "1 hrs 1 mins 1 secs"
 * ```
 */
export interface IFormatConfig {
	/** Maximum number of units to display */
	maxUnits?: number;
	/** Unit labels to use for formatting. When omitted, the format's default labels are used. */
	unitLabels?: Partial<IUnitLabelMap>;
}
/**
 * Mapping of all predefined elapsed time format styles to their configurations.
 * Each format provides a complete IFormatConfig with specific unitLabels and optional settings.
 *
 * @example
 * ```typescript
 * const config: IFormatConfig = {
 *   unitLabels: { hour: 'h', minute: 'm', second: 's' },
 *   maxUnits: undefined
 * };
 *
 * const elapsed = new ElapsedTime(5425000);
 * elapsed.Format('concise'); // Uses FORMATS.concise configuration
 * ```
 */
export interface IFormats {
	/** Format like "1h 30m 45s" */
	concise: IFormatConfig;
	/** Format like "1 hour 30 minutes 45 seconds" with proper pluralization */
	long: IFormatConfig;
	/** Format like "1 hour 30 min 45 sec" */
	medium: IFormatConfig;
	/** Format showing only the most significant 2 units */
	mostSignificant: IFormatConfig;
	/** Format like "1hr 30min 45sec" */
	short: IFormatConfig;
	/** Format showing only hours and minutes like "1:30" */
	time: IFormatConfig;
	/** Format showing hours, minutes and seconds like "1:30:45" */
	timeWithSeconds: IFormatConfig;
}
