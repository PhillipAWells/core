import { describe, expect, it } from 'vitest';
import {
	CamelCase,
	Capitalize,
	CountOccurrences,
	EscapeHTML,
	EscapeNewlines,
	FormatString,
	IsBlankString,
	IsHexString,
	KebabCase,
	PadString,
	PascalCase,
	Pluralize,
	ReverseString,
	ScreamingSnakeCase,
	Slugify,
	SnakeCase,
	StringEquals,
	StripHTML,
	TruncateString,
	WordCount,
} from '../src/index.js';

const none = undefined as unknown as string;

describe('case conversion', () => {
	it.each([
		['hello world', 'helloWorld', 'HelloWorld', 'hello-world', 'hello_world'],
		['Hello_world-foo', 'helloWorldFoo', 'HelloWorldFoo', 'hello_world-foo', 'hello_world_foo'],
		['helloWorld', 'helloWorld', 'HelloWorld', 'hello-world', 'hello_world'],
		['', '', '', '', ''],
	])('converts %j', (input, camel, pascal, kebab, snake) => {
		expect(CamelCase(input)).toBe(camel);
		expect(PascalCase(input)).toBe(pascal);
		expect(KebabCase(input)).toBe(input === 'Hello_world-foo' ? 'hello-world-foo' : kebab);
		expect(SnakeCase(input)).toBe(snake);
		expect(ScreamingSnakeCase(input)).toBe(snake.toUpperCase());
	});
	it('handles trailing separators', () => {
		expect(CamelCase('a-')).toBe('a');
		expect(PascalCase('a-')).toBe('A');
	});
	it('returns an empty string for non-strings', () => {
		for (const convert of [CamelCase, PascalCase, KebabCase, SnakeCase, ScreamingSnakeCase, Capitalize]) expect(convert(none)).toBe('');
	});
	it('capitalizes the first character only', () => expect(Capitalize('hELLO')).toBe('HELLO'));
});

describe('comparison and validation', () => {
	it('compares with optional case folding', () => {
		expect(StringEquals('A', 'a')).toBe(false);
		expect(StringEquals('A', 'a', true)).toBe(true);
	});
	it('detects blank strings', () => {
		expect(IsBlankString(' \n\t')).toBe(true);
		expect(IsBlankString(none)).toBe(true);
		expect(IsBlankString('a')).toBe(false);
	});
	it.each([
		['#ff0', true],
		['0xAB', true],
		['deadbeef', true],
		['#', false],
		['xyz', false],
	])('IsHexString(%j) is %s', (value, expected) => expect(IsHexString(value)).toBe(expected));
});

describe('formatting', () => {
	it('escapes and strips HTML', () => {
		expect(EscapeHTML(`<a b="c">&'`)).toBe('&lt;a b=&quot;c&quot;&gt;&amp;&#039;');
		expect(StripHTML('<p>hi <b>there</b></p>')).toBe('hi there');
		expect(EscapeHTML(none)).toBe('');
		expect(StripHTML(none)).toBe('');
	});
	it('fills placeholders and keeps unknown ones', () => {
		expect(FormatString('{0} {1} {2}', ['a', null])).toBe('a {1} {2}');
		expect(FormatString('{name} {age}', { name: 'Ann' })).toBe('Ann {age}');
		expect(FormatString('{a}', 'x' as unknown as [])).toBe('{a}');
		expect(FormatString('{a}', null as unknown as [])).toBe('{a}');
		expect(FormatString(none, [])).toBe('');
	});
	it('truncates and pads', () => {
		expect(TruncateString('abcdef', 3)).toBe('abc...');
		expect(TruncateString('abc', 3)).toBe('abc');
		expect(TruncateString('abcd', 2, '~')).toBe('ab~');
		expect(TruncateString('abc', 0)).toBe('');
		expect(TruncateString(none, 3)).toBe('');
		expect(PadString('a', 3)).toBe('a  ');
		expect(PadString('a', 3, '0', false)).toBe('00a');
		expect(PadString('abc', 2)).toBe('abc');
		expect(PadString(none, 2)).toBe('');
	});
	it('pluralizes', () => {
		expect(Pluralize('cat', 1)).toBe('cat');
		expect(Pluralize('cat', 0)).toBe('cats');
		expect(Pluralize('mouse', 2, 'mice')).toBe('mice');
		expect(Pluralize('', 2)).toBe('');
		expect(Pluralize(none, 2)).toBe('');
	});
	it('counts words and occurrences', () => {
		expect(WordCount('  a  b\nc ')).toBe(3);
		expect(WordCount('   ')).toBe(0);
		expect(WordCount(none)).toBe(0);
		expect(CountOccurrences('aaaa', 'aa')).toBe(2);
		expect(CountOccurrences('a', '')).toBe(0);
		expect(CountOccurrences('', 'a')).toBe(0);
	});
	it('escapes newlines of every style', () => {
		expect(EscapeNewlines('a\r\nb\rc\nd')).toBe('a\\nb\\nc\\nd');
		expect(EscapeNewlines(none)).toBe('');
	});
});

describe('transformation', () => {
	it('reverses by code point', () => {
		expect(ReverseString('ab\u{1F600}')).toBe('\u{1F600}ba');
		expect(ReverseString(none)).toBe('');
	});
	it('slugifies', () => {
		expect(Slugify('  Hello, World_ -- 2! ')).toBe('hello-world-2');
		expect(Slugify(none)).toBe('');
	});
});
