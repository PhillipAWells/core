import { describe, it, expect } from 'vitest';

import { CamelCase, KebabCase, PascalCase, ScreamingSnakeCase, SnakeCase, Slugify } from '../src/index.js';

describe('word splitting of the case conversions', () => {
	it.each([
		['', ''],
		['  -_. ', ''],
		['HTTPServer', 'http server'],
		['XMLHttpRequest', 'xml http request'],
		['parseURL', 'parse url'],
		['HELLO_WORLD', 'hello world'],
		['Hello-World', 'hello world'],
		['fooBar', 'foo bar'],
		['ABC', 'abc'],
		['aB', 'a b'],
		['ABc', 'a bc'],
		['__proto__', 'proto'],
		["user.name, it's $5", 'user name it s 5'],
		['version2Beta', 'version2 beta'],
		['version2beta', 'version2beta'],
		['HTML5Parser', 'html5 parser'],
		['ABC123def', 'abc123def'],
		['2fast 4you', '2fast 4you'],
		['ÉCOLEÉlève', 'école élève'],
		['ÉCOLEÉlève'.normalize('NFD'), 'école élève'.normalize('NFD')],
		['ΑΒΓ_ΔΕΣ', 'αβγ δες'],
		['ОченьПриятно', 'очень приятно'],
		['日本語 テキスト', '日本語 テキスト'],
		['a😀b', 'a b'],
		['a ❤️ b', 'a b'],
		['ⒶⒷ_ⓒ', 'ⓐⓑ ⓒ'],
		['ⓐⒷ', 'ⓐ ⓑ'],
		['a \u0345 b', 'a b'],
		['\u0301 \u0903', ''],
	])('%j has the words %j', (input, words) => {
		expect(KebabCase(input)).toBe(words.replaceAll(' ', '-'));
		expect(SnakeCase(input)).toBe(words.replaceAll(' ', '_'));
		expect(ScreamingSnakeCase(input)).toBe(words.toUpperCase().replaceAll(' ', '_'));
	});

	it.each([
		['HELLO_WORLD', 'helloWorld', 'HelloWorld'],
		['HTTPServer', 'httpServer', 'HttpServer'],
		['user ID', 'userId', 'UserId'],
		['version 2 beta', 'version2Beta', 'Version2Beta'],
		['ΟΔΟΣ ΟΔΟΣ', 'οδοςΟδος', 'ΟδοςΟδος'],
		['𐐨𐐩 𐐨𐐩', '𐐨𐐩𐐀𐐩', '𐐀𐐩𐐀𐐩'],
	])('joins %j as %s and %s', (input, camel, pascal) => {
		expect(CamelCase(input)).toBe(camel);
		expect(PascalCase(input)).toBe(pascal);
	});

	it.each(['a', 'A', ' ', '-', '1', '\u0301', '\u0301\u0316', '\u0345\u0301', '\uFF9E\u0316'])(
		'stays fast for a long run of %j',
		(character) => {
			const input = `a${character.repeat(100_000)}B`;
			const started = performance.now();
			for (const convert of [CamelCase, PascalCase, KebabCase, SnakeCase, ScreamingSnakeCase, Slugify]) convert(input);
			expect(performance.now() - started).toBeLessThan(5000);
		},
	);
});

describe('Slugify with accented and other letters', () => {
	it.each([
		['Café Münster', 'cafe-munster'],
		['Café Münster'.normalize('NFD'), 'cafe-munster'],
		['Ångström İstanbul', 'angstrom-istanbul'],
		['ﬁle Ⅻ ２', 'file-xii-2'],
		['a\u00A0b', 'a-b'],
		['Straße STRAẞE', 'strasse-strasse'],
		['æ Æ œ Œ', 'ae-ae-oe-oe'],
		['ø Ø đ Đ ð Ð', 'o-o-d-d-d-d'],
		['ł Ł þ Þ ħ Ħ', 'l-l-th-th-h-h'],
		['Diyarbakır IĞDIR', 'diyarbakir-igdir'],
		['Øre Łódź Über', 'ore-lodz-uber'],
		['Ǿ ǽ', 'o-ae'],
		['ŋ ƒ', ''],
		['x—y x‐y x‑y x–y', 'x-y-x-y-x-y-x-y'],
		['½ price', '1-2-price'],
		['a — b', 'a-b'],
		['—a⁄', 'a'],
		['日本語', ''],
		['Привет world', 'world'],
	])('%j gives %j', (input, slug) => {
		expect(Slugify(input)).toBe(slug);
	});
});
