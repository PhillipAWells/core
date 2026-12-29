import { describe, it, expect } from 'vitest';

import { LineSplitter } from '../src/index.js';

const texts = (lines: { text: string }[]): string[] => lines.map((l) => l.text);

describe('LineSplitter', () => {
	it('buffers partial chunks until a terminator arrives', () => {
		const splitter = new LineSplitter();
		expect(splitter.Push('hel')).toEqual([]);
		expect(splitter.Push('lo\nwor')).toEqual([{ text: 'hello', truncated: false }]);
		expect(texts(splitter.Push('ld\n'))).toEqual(['world']);
	});

	it('splits on \\n, \\r\\n and bare \\r', () => {
		const splitter = new LineSplitter();
		expect(texts(splitter.Push('a\nb\r\nc\rd\n'))).toEqual(['a', 'b', 'c', 'd']);
	});

	it('handles \\r\\n split across chunks without an empty line', () => {
		const splitter = new LineSplitter();
		expect(texts(splitter.Push('a\r'))).toEqual(['a']);
		expect(texts(splitter.Push('\nb\n'))).toEqual(['b']);
	});

	it('treats \\r followed by a non-\\n chunk as a bare terminator', () => {
		const splitter = new LineSplitter();
		expect(texts(splitter.Push('a\r'))).toEqual(['a']);
		expect(texts(splitter.Push('b\n'))).toEqual(['b']);
	});

	it('emits empty lines for consecutive terminators', () => {
		const splitter = new LineSplitter();
		expect(texts(splitter.Push('a\n\nb\n'))).toEqual(['a', '', 'b']);
	});

	it('truncates lines beyond maxLineLength and flags them', () => {
		const splitter = new LineSplitter({ maxLineLength: 3 });
		expect(splitter.Push('abcdef\nxy\n')).toEqual([
			{ text: 'abc', truncated: true },
			{ text: 'xy', truncated: false },
		]);
	});

	it('truncates across chunks', () => {
		const splitter = new LineSplitter({ maxLineLength: 4 });
		splitter.Push('abc');
		expect(splitter.Push('defg\n')).toEqual([{ text: 'abcd', truncated: true }]);
	});

	it('Flush returns the final unterminated line and clears state', () => {
		const splitter = new LineSplitter();
		splitter.Push('tail');
		expect(splitter.Flush()).toEqual({ text: 'tail', truncated: false });
		expect(splitter.Flush()).toBeUndefined();
	});

	it('Flush preserves the truncated flag', () => {
		const splitter = new LineSplitter({ maxLineLength: 2 });
		splitter.Push('abcd');
		expect(splitter.Flush()).toEqual({ text: 'ab', truncated: true });
	});

	it('Flush returns undefined when the stream ended on a terminator', () => {
		const splitter = new LineSplitter();
		splitter.Push('a\n');
		expect(splitter.Flush()).toBeUndefined();
	});
});

describe('LineSplitter truncation', () => {
	it('drops later one-unit characters after a wide character was cut', () => {
		const splitter = new LineSplitter({ maxLineLength: 3 });
		expect(splitter.Push('ab\u{1F600}c\n')).toEqual([{ text: 'ab', truncated: true }]);
	});

	it('keeps an astral character that fits exactly', () => {
		const splitter = new LineSplitter({ maxLineLength: 3 });
		expect(splitter.Push('a\u{1F600}\n')).toEqual([{ text: 'a\u{1F600}', truncated: false }]);
	});

	it('resets truncation at the next line', () => {
		const splitter = new LineSplitter({ maxLineLength: 3 });
		expect(splitter.Push('ab\u{1F600}c\r')).toEqual([{ text: 'ab', truncated: true }]);
		expect(splitter.Push('\nxy\n')).toEqual([{ text: 'xy', truncated: false }]);
	});
});
