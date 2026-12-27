import { describe, it, expect } from 'vitest';

import { EscapeRegExp, FormatString, PadString } from '../src/index.js';

describe('PadString', () => {
	it('truncates a multi-character pad to the target length like padEnd', () => {
		expect(PadString('a', 6, 'xy')).toBe('axyxyx');
		expect(PadString('a', 6, 'xy')).toBe('a'.padEnd(6, 'xy'));
	});

	it('truncates a multi-character pad to the target length like padStart', () => {
		expect(PadString('a', 6, 'xy', false)).toBe('xyxyxa');
		expect(PadString('a', 6, 'xy', false)).toBe('a'.padStart(6, 'xy'));
	});

	it('returns the string unchanged for an empty pad', () => {
		expect(PadString('abc', 5, '')).toBe('abc');
		expect(PadString('abc', 5, '', false)).toBe('abc');
	});

	it('keeps single-character, already-long and non-string behavior', () => {
		expect(PadString('hello', 10, '*')).toBe('hello*****');
		expect(PadString('hello', 10, '*', false)).toBe('*****hello');
		expect(PadString('hello', 3)).toBe('hello');
		expect(PadString(undefined as unknown as string, 5)).toBe('');
	});
});

describe('EscapeRegExp', () => {
	it('escapes all regex metacharacters', () => {
		expect(EscapeRegExp('.*+?^${}()|[]\\')).toBe('\\.\\*\\+\\?\\^\\$\\{\\}\\(\\)\\|\\[\\]\\\\');
	});

	it('escapes a dot', () => {
		expect(EscapeRegExp('a.b')).toBe('a\\.b');
	});

	it('escapes an asterisk', () => {
		expect(EscapeRegExp('a*b')).toBe('a\\*b');
	});

	it('escapes a plus sign', () => {
		expect(EscapeRegExp('a+b')).toBe('a\\+b');
	});

	it('escapes a question mark', () => {
		expect(EscapeRegExp('a?b')).toBe('a\\?b');
	});

	it('escapes a caret', () => {
		expect(EscapeRegExp('a^b')).toBe('a\\^b');
	});

	it('escapes a dollar sign', () => {
		expect(EscapeRegExp('a$b')).toBe('a\\$b');
	});

	it('escapes curly braces', () => {
		expect(EscapeRegExp('a{1,2}b')).toBe('a\\{1,2\\}b');
	});

	it('escapes parentheses', () => {
		expect(EscapeRegExp('a(b)c')).toBe('a\\(b\\)c');
	});

	it('escapes a pipe', () => {
		expect(EscapeRegExp('a|b')).toBe('a\\|b');
	});

	it('escapes square brackets', () => {
		expect(EscapeRegExp('a[b]c')).toBe('a\\[b\\]c');
	});

	it('escapes a backslash', () => {
		expect(EscapeRegExp('a\\b')).toBe('a\\\\b');
	});

	it('escapes multiple backslashes in sequence', () => {
		expect(EscapeRegExp('a\\\\b')).toBe('a\\\\\\\\b');
	});

	it('leaves a string with no special characters unchanged', () => {
		expect(EscapeRegExp('hello world 123')).toBe('hello world 123');
	});

	it('returns an empty string for empty input', () => {
		expect(EscapeRegExp('')).toBe('');
	});

	it('handles a string made entirely of special characters', () => {
		expect(EscapeRegExp('.*+?^${}()|[]\\.*+?^${}()|[]\\')).toBe(
			'\\.\\*\\+\\?\\^\\$\\{\\}\\(\\)\\|\\[\\]\\\\\\.\\*\\+\\?\\^\\$\\{\\}\\(\\)\\|\\[\\]\\\\',
		);
	});

	it('returns an empty string for non-string input', () => {
		expect(EscapeRegExp(null as unknown as string)).toBe('');
		expect(EscapeRegExp(undefined as unknown as string)).toBe('');
	});

	it('produces a pattern usable directly in new RegExp for prefix matching', () => {
		const prefix = 'foo.bar[baz]';
		const regex = new RegExp(`^${EscapeRegExp(prefix)}`);
		expect(regex.test('foo.bar[baz]qux')).toBe(true);
		expect(regex.test('fooXbarYbazZqux')).toBe(false);
	});

	it('does not alter characters that are not regex metacharacters', () => {
		expect(EscapeRegExp('a-b_c~d!e@f#g%h&i')).toBe('a-b_c~d!e@f#g%h&i');
	});
});

describe('FormatString own-property lookup', () => {
	it('leaves inherited names unchanged', () => {
		expect(FormatString('{constructor} {toString} {__proto__}', {})).toBe('{constructor} {toString} {__proto__}');
	});

	it('still substitutes own properties and positional arguments', () => {
		expect(FormatString('{constructor}', { constructor: 'x' })).toBe('x');
		expect(FormatString('{a}-{0}', { a: 1 })).toBe('1-{0}');
		expect(FormatString('{0}', ['x'])).toBe('x');
	});

	it('works with null-prototype objects', () => {
		const params: Record<string, string> = Object.assign(Object.create(null) as Record<string, string>, { a: 'b' });
		expect(FormatString('{a}', params)).toBe('b');
	});
});
