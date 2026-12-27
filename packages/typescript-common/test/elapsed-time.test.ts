import { describe, expect, it } from 'vitest';
import { ElapsedTime, FormatElapsedTime, type TTimeElapsedFormats } from '../src/index.js';
import { DEFAULT_UNIT_LABELS, FORMATS } from '../src/time/elapsed-time/constants.js';
import { ApplyDefaultOptions } from '../src/time/elapsed-time/utils.js';

// 1 week, 2 days, 3 hours, 4 minutes, 5 seconds, 6 ms
const LONG = 788_645_006;

describe('ElapsedTime values', () => {
	const time = new ElapsedTime(LONG);
	it('breaks a duration into units and totals', () => {
		expect([time.Weeks, time.Days, time.Hours, time.Minutes, time.Seconds, time.Milliseconds]).toEqual([1, 2, 3, 4, 5, 6]);
		expect([time.TotalDays, time.TotalHours, time.TotalMinutes, time.TotalSeconds, time.TotalMilliseconds]).toEqual([
			9,
			219,
			13_144,
			788_645,
			LONG,
		]);
		expect(time.Weeks).toBe(1);
	});
	it('pads with default and explicit widths', () => {
		expect([time.HoursPadded(), time.MinutesPadded(), time.SecondsPadded(), time.MillisecondsPadded()]).toEqual(['03', '04', '05', '006']);
		expect([time.TotalHoursPadded(4), time.TotalMinutesPadded(), time.TotalSecondsPadded(), time.TotalMillisecondsPadded()]).toEqual([
			'0219',
			'13144',
			'788645',
			String(LONG),
		]);
	});
	it('keeps the sign separately and recalculates on assignment', () => {
		const value = ElapsedTime.From(2000, 500);
		expect(value.IsNegative).toBe(true);
		expect(value.TotalMilliseconds).toBe(1500);
		expect(value.Seconds).toBe(1);
		value.TotalMilliseconds = 61_000;
		expect([value.IsNegative, value.Minutes, value.Seconds]).toEqual([false, 1, 1]);
	});
});

describe('ElapsedTime formatting', () => {
	it.each<[TTimeElapsedFormats, string]>([
		['concise', '1w 2d 3h 4m 5s 6ms'],
		['short', '1wk 2d 3hr 4min 5sec 6ms'],
		['medium', '1 week 2 day 3 hour 4 min 5 sec 6 ms'],
		['long', '1 week 2 days 3 hours 4 minutes 5 seconds 6 milliseconds'],
		['mostSignificant', '1 week 2 day'],
	])('formats as %s', (format, expected) => expect(ElapsedTime.Format(LONG, format)).toBe(expected));

	it('accepts format names case-insensitively and with underscores', () => {
		expect(ElapsedTime.Format(90_000, 'MOST_SIGNIFICANT' as TTimeElapsedFormats)).toBe('1 min 30 sec');
		expect(ElapsedTime.Format(3_723_000, 'time_with_seconds' as TTimeElapsedFormats)).toBe('1:02:03');
		expect(ElapsedTime.Format(3_720_000, 'time')).toBe('1:02');
		expect(ElapsedTime.Format(90_000)).toBe('1m 30s');
		expect(new ElapsedTime(90_000).Format()).toBe('1m 30s');
	});
	it('shows zero seconds for a zero duration', () => {
		expect(ElapsedTime.Format(0)).toBe('0s');
		expect(ElapsedTime.Format(0, 'long')).toBe('0 seconds');
	});
	it('can show zero values and limit units', () => {
		expect(ElapsedTime.Format(1000, 'concise', { showZeroValues: true })).toBe('0w 0d 0h 0m 1s 0ms');
		expect(ElapsedTime.Format(1000, 'long', { showZeroValues: true, maxUnits: 2 })).toBe('0 weeks 0 days');
		expect(ElapsedTime.Format(LONG, 'long', { maxUnits: 1 })).toBe('1 week');
	});
	it.each([
		[undefined, '-1s'],
		['NegativeSign', '-1s'],
		['Parenthesis', '(1s)'],
		['Brackets', '[1s]'],
		['Empty', '1s'],
	] as const)('marks negative values with %s', (negativeValueFormat, expected) => {
		expect(ElapsedTime.Format(-1000, 'concise', negativeValueFormat ? { negativeValueFormat } : {})).toBe(expected);
	});
	it('marks negative long output', () => expect(ElapsedTime.Format(-2000, 'long')).toBe('-2 seconds'));

	it('applies custom labels', () => {
		const unitLabels = { minute: ' minutos', second: ', s' };
		expect(ElapsedTime.Format(61_000, 'concise', { unitLabels })).toBe('1 minutos 1, s');
		expect(ElapsedTime.Format(61_000, 'concise', { unitLabels: { minute: 'M' } })).toBe('1 M 1s');
		expect(ElapsedTime.Format(61_000, 'concise', { unitLabels: { minute: (n) => `min${n}` } })).toBe('1 min1 1s');
		expect(ElapsedTime.Format(61_000, 'time', { unitLabels: { minute: 'm' } })).toBe('0:1m');
		expect(ElapsedTime.Format(61_000, 'medium', { unitLabels: { minute: 'm', second: 's' } })).toBe('1 m 1 s');
	});
	it('treats copies of the default label sets as default labels', () => {
		expect(ElapsedTime.Format(61_000, 'medium', { unitLabels: { ...DEFAULT_UNIT_LABELS.concise } })).toBe('1m 1s');
		expect(ElapsedTime.Format(61_000, 'nonsense' as TTimeElapsedFormats)).toBe('1 min 1 sec');
	});
	it('formats through FormatElapsedTime', () => {
		expect(FormatElapsedTime(61_000)).toBe('1m 1s');
		expect(FormatElapsedTime(61_000, { maxUnits: 1 })).toBe('1m');
		expect(FormatElapsedTime(61_000, { unitLabels: { minute: 'x', second: 'y' } })).toBe('1 x 1 y');
	});
	it('exposes the format presets and option defaults', () => {
		expect(Object.keys(FORMATS)).toHaveLength(7);
		expect(ApplyDefaultOptions({})).toEqual({
			maxUnits: undefined,
			negativeValueFormat: 'NegativeSign',
			showZeroValues: false,
			unitLabels: undefined,
		});
	});
});
