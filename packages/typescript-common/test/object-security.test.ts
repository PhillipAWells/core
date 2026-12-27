import { describe, expect, it } from 'vitest';
import {
	CreateCircularReferenceDetector,
	FilterDangerousKeys,
	IsInputSafe,
	IsPropertyKeySafe,
	IsPropertyPathSafe,
	ObjectGetPropertyByPath,
	ObjectSetPropertyByPath,
	SanitizePropertyKey,
} from '../src/index.js';

describe('key and path safety', () => {
	it.each(['name', 'a b', 'x-1'])('accepts %j', (key) => expect(IsPropertyKeySafe(key)).toBe(true));
	it.each([
		'__proto__',
		'constructor',
		'prototype',
		'..',
		'a/b',
		'%2E%2E',
		'%2f',
		'%252e%252e',
		'%252f',
		'．．',
		'／',
		'∕',
		'\0',
		'%00',
		'\u200b',
	])('rejects %j', (key) => expect(IsPropertyKeySafe(key)).toBe(false));
	it('rejects non-strings', () => expect(IsPropertyKeySafe(1 as unknown as string)).toBe(false));
	it.each([
		['a.b', true],
		['', false],
		['.a', false],
		['a.', false],
		['a..b', false],
		['a.constructor', false],
	])('IsPropertyPathSafe(%j) is %s', (path, safe) => expect(IsPropertyPathSafe(path)).toBe(safe));
	it('sanitizes keys', () => {
		expect(SanitizePropertyKey('  a ')).toBe('a');
		expect(SanitizePropertyKey('__proto__')).toBeUndefined();
	});
	it('filters dangerous own keys', () => expect(FilterDangerousKeys({ constructor: 1, a: 2 })).toEqual({ a: 2 }));
	it('screens input strings by pattern and length', () => {
		expect(IsInputSafe(null)).toBe(true);
		expect(IsInputSafe({})).toBe(true);
		expect(IsInputSafe('hello')).toBe(true);
		expect(IsInputSafe('../etc')).toBe(false);
		expect(IsInputSafe('abcd', 3)).toBe(false);
		expect(IsInputSafe('a'.repeat(10_001))).toBe(false);
	});
	it('tracks visited objects', () => {
		const detector = CreateCircularReferenceDetector();
		const value = {};
		expect(detector.isVisited(value)).toBe(false);
		detector.markVisited(value);
		expect(detector.isVisited(value)).toBe(true);
		detector.clear();
		expect(detector.isVisited(value)).toBe(false);
	});
});

describe('property paths', () => {
	const source = { a: { b: 0, n: null, u: undefined } };
	it.each([
		['a.b', 0],
		['a.n', null],
		['a.u', 'fallback'],
		['a.x', 'fallback'],
		['a.b.c', 'fallback'],
		['a.__proto__', 'fallback'],
		['', 'fallback'],
	])('reads %j', (path, expected) => expect(ObjectGetPropertyByPath(source, path, 'fallback')).toBe(expected));
	it('returns the default for a missing object', () => expect(ObjectGetPropertyByPath(null, 'a', 1)).toBe(1));
	it('creates intermediate objects when writing', () => {
		const target: Record<string, unknown> = { a: 1 };
		ObjectSetPropertyByPath(target, 'a.b.c', 2);
		expect(target).toEqual({ a: { b: { c: 2 } } });
	});
	it('ignores unsafe or unusable writes', () => {
		const target = {};
		for (const path of ['', '__proto__.p', 'a.prototype', 'a..b']) ObjectSetPropertyByPath(target, path, 1);
		ObjectSetPropertyByPath(null, 'a', 1);
		ObjectSetPropertyByPath(5, 'a', 1);
		expect(target).toEqual({});
		expect(({} as { p?: number }).p).toBeUndefined();
	});
});
