import { describe, it, expect } from 'vitest';

import { CamelCase, Capitalize, KebabCase, PascalCase, SnakeCase, ScreamingSnakeCase } from '../src/index.js';
import { StringEquals } from '../src/index.js';
import {
	EscapeHTML,
	EscapeNewlines,
	FormatString,
	TruncateString,
	PadString,
	StripHTML,
	Pluralize,
	WordCount,
	CountOccurrences,
} from '../src/index.js';
import { ReverseString, Slugify } from '../src/index.js';
import { IsBlankString, IsHexString } from '../src/index.js';

describe('CamelCase', () => {
	it('converts space-separated words', () => {
		expect(CamelCase('hello world')).toBe('helloWorld');
	});

	it('converts kebab-case', () => {
		expect(CamelCase('foo-bar-baz')).toBe('fooBarBaz');
	});

	it('converts snake_case', () => {
		expect(CamelCase('hello_world')).toBe('helloWorld');
	});

	it('returns empty string for empty input', () => {
		expect(CamelCase('')).toBe('');
	});

	it('returns empty string for null/falsy input', () => {
		expect(CamelCase(null as unknown as string)).toBe('');
	});

	it('lowercases the first letter', () => {
		expect(CamelCase('HelloWorld')[0]).toBe('h');
	});
});

describe('Capitalize', () => {
	it('capitalizes the first letter', () => {
		expect(Capitalize('hello')).toBe('Hello');
	});

	it('does not alter rest of the string', () => {
		expect(Capitalize('hello world')).toBe('Hello world');
	});

	it('returns empty string for empty input', () => {
		expect(Capitalize('')).toBe('');
	});

	it('returns empty string for null input', () => {
		expect(Capitalize(null as unknown as string)).toBe('');
	});

	it('handles already-capitalized strings', () => {
		expect(Capitalize('Hello')).toBe('Hello');
	});
});

describe('KebabCase', () => {
	it('converts camelCase to kebab-case', () => {
		expect(KebabCase('helloWorld')).toBe('hello-world');
	});

	it('converts spaces to dashes', () => {
		expect(KebabCase('hello world')).toBe('hello-world');
	});

	it('converts underscores to dashes', () => {
		expect(KebabCase('hello_world')).toBe('hello-world');
	});

	it('lowercases everything', () => {
		expect(KebabCase('HELLO')).toBe('hello');
	});

	it('returns empty string for empty/null input', () => {
		expect(KebabCase('')).toBe('');
		expect(KebabCase(null as unknown as string)).toBe('');
	});
});

describe('PascalCase', () => {
	it('converts space-separated words', () => {
		expect(PascalCase('hello world')).toBe('HelloWorld');
	});

	it('converts kebab-case', () => {
		expect(PascalCase('foo-bar')).toBe('FooBar');
	});

	it('converts snake_case', () => {
		expect(PascalCase('foo_bar')).toBe('FooBar');
	});

	it('capitalizes first letter', () => {
		expect(PascalCase('hello')[0]).toBe('H');
	});

	it('returns empty string for empty/null input', () => {
		expect(PascalCase('')).toBe('');
		expect(PascalCase(null as unknown as string)).toBe('');
	});
});

describe('EscapeHTML', () => {
	it('escapes ampersands', () => {
		expect(EscapeHTML('a & b')).toBe('a &amp; b');
	});

	it('escapes angle brackets', () => {
		expect(EscapeHTML('<div>')).toBe('&lt;div&gt;');
	});

	it('escapes double quotes', () => {
		expect(EscapeHTML('"hello"')).toBe('&quot;hello&quot;');
	});

	it('escapes single quotes', () => {
		expect(EscapeHTML("it's")).toBe('it&#039;s');
	});

	it('returns empty string for empty/null input', () => {
		expect(EscapeHTML('')).toBe('');
		expect(EscapeHTML(null as unknown as string)).toBe('');
	});

	it('does not alter a string with no special chars', () => {
		expect(EscapeHTML('hello world')).toBe('hello world');
	});
});

describe('FormatString', () => {
	it('replaces named placeholders', () => {
		expect(FormatString('Hello {name}!', { name: 'World' })).toBe('Hello World!');
	});

	it('replaces positional placeholders', () => {
		expect(FormatString('Hello {0}!', ['World'])).toBe('Hello World!');
	});

	it('handles multiple named params', () => {
		expect(FormatString('{greeting} {name}', { greeting: 'Hi', name: 'Alice' })).toBe('Hi Alice');
	});

	it('handles multiple positional params', () => {
		expect(FormatString('{0} {1}', ['foo', 'bar'])).toBe('foo bar');
	});

	it('leaves unknown placeholders unchanged', () => {
		expect(FormatString('Hello {unknown}!', {})).toBe('Hello {unknown}!');
	});

	it('converts boolean and number values to strings', () => {
		expect(FormatString('Count: {count}, Active: {active}', { count: 42, active: true })).toBe('Count: 42, Active: true');
	});

	it('returns empty string for empty/null template', () => {
		expect(FormatString('', { name: 'x' })).toBe('');
		expect(FormatString(null as unknown as string, {})).toBe('');
	});
});

describe('TruncateString', () => {
	it('truncates strings exceeding maxLength', () => {
		expect(TruncateString('Hello World', 5)).toBe('Hello...');
	});

	it('returns the original string when within maxLength', () => {
		expect(TruncateString('Hi', 10)).toBe('Hi');
	});

	it('uses a custom ellipsis', () => {
		expect(TruncateString('Hello World', 5, '…')).toBe('Hello…');
	});

	it('returns empty string for empty/null input', () => {
		expect(TruncateString('', 5)).toBe('');
		expect(TruncateString(null as unknown as string, 5)).toBe('');
	});

	it('returns empty string when maxLength <= 0', () => {
		expect(TruncateString('hello', 0)).toBe('');
	});
});

describe('PadString', () => {
	it('pads to the end by default', () => {
		expect(PadString('hi', 5)).toBe('hi   ');
	});

	it('pads to the start when padEnd is false', () => {
		expect(PadString('hi', 5, ' ', false)).toBe('   hi');
	});

	it('uses a custom pad character', () => {
		expect(PadString('hi', 5, '0')).toBe('hi000');
	});

	it('returns the original string when length is already met', () => {
		expect(PadString('hello', 3)).toBe('hello');
	});

	it('returns empty string for null input', () => {
		expect(PadString(null as unknown as string, 5)).toBe('');
	});

	it('pads an empty string', () => {
		expect(PadString('', 3)).toBe('   ');
		expect(PadString('', 3, '0')).toBe('000');
		expect(PadString('', 3, '0', false)).toBe('000');
	});
});

describe('ReverseString', () => {
	it('reverses a string', () => {
		expect(ReverseString('hello')).toBe('olleh');
	});

	it('handles single characters', () => {
		expect(ReverseString('a')).toBe('a');
	});

	it('handles empty strings', () => {
		expect(ReverseString('')).toBe('');
	});

	it('returns empty string for null', () => {
		expect(ReverseString(null as unknown as string)).toBe('');
	});

	it('handles palindromes', () => {
		expect(ReverseString('racecar')).toBe('racecar');
	});
});

describe('Slugify', () => {
	it('converts to lowercase and replaces spaces with dashes', () => {
		expect(Slugify('Hello World')).toBe('hello-world');
	});

	it('removes special characters', () => {
		expect(Slugify('Hello, World!')).toBe('hello-world');
	});

	it('collapses multiple spaces and dashes', () => {
		expect(Slugify('foo  bar -- baz')).toBe('foo-bar-baz');
	});

	it('trims leading/trailing dashes', () => {
		expect(Slugify('--hello world--')).toBe('hello-world');
	});

	it('returns empty string for empty/null input', () => {
		expect(Slugify('')).toBe('');
		expect(Slugify(null as unknown as string)).toBe('');
	});

	it('keeps default output unchanged with explicit hyphen', () => {
		expect(Slugify('Hello World')).toBe('hello-world');
		expect(Slugify('Hello World', '-')).toBe('hello-world');
	});

	it('supports custom single-char separators', () => {
		expect(Slugify('Hello World', '_')).toBe('hello_world');
		expect(Slugify('The Quick-Brown_Fox', '.')).toBe('the.quick.brown.fox');
	});

	it('supports multi-char separators and trims them', () => {
		expect(Slugify('  --Hello   World__ ', '::')).toBe('hello::world');
	});

	it('trims correctly when the separator appears in the words', () => {
		expect(Slugify('abc a', 'a')).toBe('abcaa');
		expect(Slugify('-a b-', 'a')).toBe('aab');
	});

	it('joins words directly for an empty separator', () => {
		expect(Slugify('Hello World', '')).toBe('helloworld');
		expect(Slugify(' --Hello  World-- ', '')).toBe('helloworld');
	});

	it('treats $ sequences in the separator literally', () => {
		expect(Slugify('Hello World', '$&')).toBe('hello$&world');
		expect(Slugify('a b c', '$$')).toBe('a$$b$$c');
	});

	it('falls back to a hyphen for a non-string separator', () => {
		expect(Slugify('Hello World', 5 as unknown as string)).toBe('hello-world');
		expect(Slugify('Hello World', null as unknown as string)).toBe('hello-world');
	});
});

describe('IsBlankString', () => {
	it('returns true for an empty string', () => {
		expect(IsBlankString('')).toBe(true);
	});

	it('returns true for whitespace-only strings', () => {
		expect(IsBlankString('   ')).toBe(true);
		expect(IsBlankString('\t\n')).toBe(true);
	});

	it('returns false for non-blank strings', () => {
		expect(IsBlankString('hello')).toBe(false);
		expect(IsBlankString('  hi  ')).toBe(false);
	});

	it('returns true for null/undefined', () => {
		expect(IsBlankString(null as unknown as string)).toBe(true);
		expect(IsBlankString(undefined as unknown as string)).toBe(true);
	});
});

describe('IsHexString', () => {
	it('returns true for plain hex digits', () => {
		expect(IsHexString('1a2b3c')).toBe(true);
		expect(IsHexString('DEADBEEF')).toBe(true);
	});

	it('returns true for # prefixed hex', () => {
		expect(IsHexString('#ff0000')).toBe(true);
	});

	it('returns true for 0x prefixed hex', () => {
		expect(IsHexString('0xff')).toBe(true);
	});

	it('returns false for non-hex strings', () => {
		expect(IsHexString('hello')).toBe(false);
		expect(IsHexString('xyz')).toBe(false);
	});

	it('returns false for empty string', () => {
		expect(IsHexString('')).toBe(false);
	});
});

describe('SnakeCase', () => {
	it('converts camelCase to snake_case', () => {
		expect(SnakeCase('helloWorld')).toBe('hello_world');
	});

	it('converts spaces to underscores', () => {
		expect(SnakeCase('hello world')).toBe('hello_world');
	});

	it('converts kebab-case to snake_case', () => {
		expect(SnakeCase('hello-world')).toBe('hello_world');
	});

	it('lowercases everything', () => {
		expect(SnakeCase('HelloWorld')).toBe('hello_world');
	});

	it('returns empty string for empty/null input', () => {
		expect(SnakeCase('')).toBe('');
		expect(SnakeCase(null as unknown as string)).toBe('');
	});
});

describe('ScreamingSnakeCase', () => {
	it('converts camelCase to SCREAMING_SNAKE_CASE', () => {
		expect(ScreamingSnakeCase('helloWorld')).toBe('HELLO_WORLD');
	});

	it('converts spaces', () => {
		expect(ScreamingSnakeCase('hello world')).toBe('HELLO_WORLD');
	});

	it('returns empty string for empty/null input', () => {
		expect(ScreamingSnakeCase('')).toBe('');
		expect(ScreamingSnakeCase(null as unknown as string)).toBe('');
	});
});

describe('StripHTML', () => {
	it('removes HTML tags', () => {
		expect(StripHTML('<p>Hello <strong>World</strong></p>')).toBe('Hello World');
	});

	it('handles self-closing tags', () => {
		expect(StripHTML('Line1<br/>Line2')).toBe('Line1Line2');
	});

	it('returns string unchanged when no tags', () => {
		expect(StripHTML('plain text')).toBe('plain text');
	});

	it('returns empty string for empty/null input', () => {
		expect(StripHTML('')).toBe('');
		expect(StripHTML(null as unknown as string)).toBe('');
	});
});

describe('Pluralize', () => {
	it('returns singular when count is 1', () => {
		expect(Pluralize('cat', 1)).toBe('cat');
	});

	it('returns plural form when count is not 1', () => {
		expect(Pluralize('cat', 0)).toBe('cats');
		expect(Pluralize('cat', 2)).toBe('cats');
	});

	it('uses custom plural when provided', () => {
		expect(Pluralize('child', 3, 'children')).toBe('children');
	});

	it('returns empty string for empty/null input', () => {
		expect(Pluralize('', 2)).toBe('');
		expect(Pluralize(null as unknown as string, 2)).toBe('');
	});
});

describe('WordCount', () => {
	it('counts words', () => {
		expect(WordCount('hello world')).toBe(2);
	});

	it('handles extra whitespace', () => {
		expect(WordCount('  foo  bar  baz  ')).toBe(3);
	});

	it('returns 0 for empty string', () => {
		expect(WordCount('')).toBe(0);
		expect(WordCount('   ')).toBe(0);
	});

	it('returns 0 for null input', () => {
		expect(WordCount(null as unknown as string)).toBe(0);
	});
});

describe('CountOccurrences', () => {
	it('counts non-overlapping occurrences', () => {
		expect(CountOccurrences('hello world hello', 'hello')).toBe(2);
	});

	it('returns 0 when substring is not found', () => {
		expect(CountOccurrences('hello', 'xyz')).toBe(0);
	});

	it('counts non-overlapping matches', () => {
		expect(CountOccurrences('aaa', 'aa')).toBe(1);
	});

	it('returns 0 for empty inputs', () => {
		expect(CountOccurrences('', 'a')).toBe(0);
		expect(CountOccurrences('hello', '')).toBe(0);
	});
});

describe('StringEquals', () => {
	it('should compare strings case-sensitively by default', () => {
		expect(StringEquals('Hello', 'Hello')).toBe(true);
	});

	it('should return false for different case by default', () => {
		expect(StringEquals('Hello', 'hello')).toBe(false);
	});

	it('should compare strings case-insensitively when enabled', () => {
		expect(StringEquals('Hello', 'hello', true)).toBe(true);
	});

	it('should handle all-caps case-insensitively', () => {
		expect(StringEquals('HELLO', 'hello', true)).toBe(true);
	});

	it('should handle empty strings', () => {
		expect(StringEquals('', '')).toBe(true);
	});

	it('should return false for one empty string', () => {
		expect(StringEquals('', 'a')).toBe(false);
		expect(StringEquals('a', '')).toBe(false);
	});

	it('should return false for different strings', () => {
		expect(StringEquals('abc', 'def')).toBe(false);
	});

	it('should return false for different strings case-insensitively', () => {
		expect(StringEquals('abc', 'def', true)).toBe(false);
	});

	it('should handle mixed case case-insensitively', () => {
		expect(StringEquals('HeLLo', 'hElLo', true)).toBe(true);
	});

	it('should handle whitespace in comparison', () => {
		expect(StringEquals('hello world', 'hello world')).toBe(true);
		expect(StringEquals('hello world', 'hello  world')).toBe(false);
	});

	it('should handle special characters', () => {
		expect(StringEquals('hello!@#$', 'hello!@#$')).toBe(true);
		expect(StringEquals('hello!@#$', 'HELLO!@#$', true)).toBe(true);
	});
});

describe('EscapeNewlines', () => {
	it('escapes Unix LF newlines', () => {
		expect(EscapeNewlines('hello\nworld')).toBe('hello\\nworld');
	});

	it('escapes Windows CRLF to single escaped newline', () => {
		expect(EscapeNewlines('hello\r\nworld')).toBe('hello\\nworld');
	});

	it('escapes old Mac CR newlines', () => {
		expect(EscapeNewlines('hello\rworld')).toBe('hello\\nworld');
	});

	it('returns string unchanged when no newlines present', () => {
		expect(EscapeNewlines('hello world')).toBe('hello world');
	});

	it('returns empty string for empty input', () => {
		expect(EscapeNewlines('')).toBe('');
	});

	it('returns empty string for null input', () => {
		expect(EscapeNewlines(null as unknown as string)).toBe('');
	});
});
