import { describe, expect, it } from 'vitest';
import {
	ArrayFilter,
	IsInputSafe,
	IsPropertyKeySafe,
	IsPropertyPathSafe,
	ObjectFilter,
	ObjectFlatten,
	ObjectGetPropertyByPath,
	ObjectMerge,
	ObjectSetPropertyByPath,
	ObjectUtilsError,
	SanitizeJsonSchema,
	SanitizePropertyKey,
} from '../src/index.js';

const unsafe = [
	'__proto__',
	'constructor',
	'prototype',
	'..',
	'../etc',
	'a/../b',
	'%2e%2e',
	'%2E%2E',
	'%2f',
	'a%2Fb',
	'%252e%252e',
	'%252f',
	'．．',
	'a／b',
	'a∕b',
	'a\0b',
	'%00',
	'a\u200bb',
	'a\ufeffb',
];
const keyed = (key: string): Record<string, unknown> => Object.fromEntries([[key, { polluted: true }]]);

describe('keys with a forward slash', () => {
	it('are ordinary names', () => {
		for (const key of ['a/b', '/etc/hosts', 'https://example.com/x']) {
			expect(IsPropertyKeySafe(key)).toBe(true);
			// Free text is held to more than a key
			expect(IsInputSafe(key)).toBe(false);
		}
		expect(ObjectMerge<Record<string, unknown>>({}, { 'a/b': 1 })).toEqual({ 'a/b': 1 });
		expect(ObjectFlatten({ 'a/b': { c: 1 } })).toEqual({ 'a/b.c': 1 });
		const target: Record<string, unknown> = {};
		ObjectSetPropertyByPath(target, 'a/b.c', 1);
		expect(ObjectGetPropertyByPath(target, 'a/b.c')).toBe(1);
		expect(ObjectFilter(target, { 'a/b': { c: 1 } })).toBe(true);
	});
});

describe('ObjectFlatten and cycles', () => {
	const code = expect.objectContaining({ code: 'CIRCULAR_REFERENCE' });

	it('throws the circular reference error', () => {
		const self: Record<string, unknown> = {};
		self['self'] = self;
		const deep = { a: { b: {} as Record<string, unknown> } };
		deep.a.b['back'] = deep.a;
		expect(() => ObjectFlatten(self)).toThrow(ObjectUtilsError);
		expect(() => ObjectFlatten(deep)).toThrow(code);
	});

	it('accepts a shared object and a cycle below maxDepth', () => {
		const shared = { x: 1 };
		expect(ObjectFlatten({ a: shared, b: shared })).toEqual({ 'a.x': 1, 'b.x': 1 });
		const self: Record<string, unknown> = {};
		self['self'] = self;
		expect(ObjectFlatten(self, '.', { maxDepth: 0 })).toEqual({ self });
	});
});

describe.each(unsafe)('the unsafe key %j', (key) => {
	it('is rejected by the key checks', () => {
		expect(IsPropertyKeySafe(key)).toBe(false);
		expect(IsPropertyPathSafe(`x.${key}`)).toBe(false);
		expect(SanitizePropertyKey(key)).toBeUndefined();
	});

	it('is never set, read, merged, flattened, matched or kept', () => {
		const target: Record<string, unknown> = {};
		ObjectSetPropertyByPath(target, key, 1);
		ObjectSetPropertyByPath(target, `x.${key}`, 1);
		expect(Reflect.ownKeys(target)).toEqual([]);
		expect(ObjectGetPropertyByPath(keyed(key), key)).toBeUndefined();
		expect(Reflect.ownKeys(ObjectMerge<Record<string, unknown>>({ a: 1 }, keyed(key)))).toEqual(['a']);
		expect(Reflect.ownKeys(ObjectMerge<Record<string, unknown>>(keyed(key), { a: 1 }))).toEqual(['a']);
		expect(ObjectFlatten({ a: keyed(key) })).toEqual({});
		expect(ObjectFilter(keyed(key), keyed(key))).toBe(false);
		expect(ArrayFilter([keyed(key)], { [`${key}.polluted`]: true })).toEqual([]);
		expect(SanitizeJsonSchema(keyed(key))).toEqual({});
		expect(Object.prototype).not.toHaveProperty('polluted');
	});
});
