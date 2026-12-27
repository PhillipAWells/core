import { describe, expect, it } from 'vitest';
import { EnumEntries, EnumKeyByValue, EnumKeys, EnumSafeValue, EnumValues, ValidateEnumValue } from '../src/index.js';

enum Numeric {
	A,
	B,
}
enum Text {
	X = 'ex',
	Y = 'why',
}
const none = null as unknown as typeof Text;

describe('enum helpers', () => {
	it('ignores numeric reverse mappings', () => {
		expect(EnumKeys(Numeric)).toEqual(['A', 'B']);
		expect(EnumValues(Numeric)).toEqual([0, 1]);
		expect(EnumEntries(Numeric)).toEqual([
			['A', 0],
			['B', 1],
		]);
	});
	it('reads string enums', () => {
		expect(EnumKeys(Text)).toEqual(['X', 'Y']);
		expect(EnumValues(Text)).toEqual(['ex', 'why']);
	});
	it('returns empty results for a missing enum', () => {
		expect(EnumKeys(none)).toEqual([]);
		expect(EnumValues(none)).toEqual([]);
		expect(EnumEntries(none)).toEqual([]);
		expect(EnumKeyByValue(none, 'ex')).toBeUndefined();
		expect(ValidateEnumValue(none, 'ex')).toBe(false);
	});
	it('looks up keys and validates values', () => {
		expect(EnumKeyByValue(Numeric, 0)).toBe('A');
		expect(EnumKeyByValue(Text, 'nope')).toBeUndefined();
		expect(EnumKeyByValue(Text, null as unknown as string)).toBeUndefined();
		expect(ValidateEnumValue(Numeric, 1)).toBe(true);
		expect(ValidateEnumValue(Numeric, 'A')).toBe(false);
		expect(ValidateEnumValue(Text, undefined as unknown as string)).toBe(false);
	});
	it('falls back for unknown values', () => {
		expect(EnumSafeValue(Text, 'why', 'ex')).toBe('why');
		expect(EnumSafeValue(Text, 'nope', 'ex')).toBe('ex');
	});
});
