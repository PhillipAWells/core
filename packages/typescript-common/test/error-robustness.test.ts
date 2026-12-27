import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { GetErrorMessage, GetErrorStack, ObjectClone, ObjectUtilsError, ToError } from '../src/index.js';
import { describeValue } from '../src/internal/cache-key.js';

const bare = (): object => Object.create(null) as object;

const hostile = {
	toString(): string {
		throw new Error('no');
	},
};

function revoked(): object {
	const { proxy, revoke } = Proxy.revocable({}, {});
	revoke();
	return proxy;
}

describe('error helpers never throw', () => {
	it.each([
		['a value without a prototype', bare()],
		['a value whose toString throws', hostile],
		['a revoked proxy', revoked()],
		['an error with a cause that cannot be printed', new Error('outer', { cause: bare() })],
		['an error whose message getter throws', Object.defineProperty(new Error(), 'message', { get: () => hostile.toString() })],
		['an error whose cause getter throws', Object.defineProperty(new Error('m'), 'cause', { get: () => hostile.toString() })],
		['an error with a cause that has no message', new Error('m', { cause: Object.assign(new Error(), { message: null }) })],
		['an error whose stack getter throws', Object.defineProperty(new Error('m'), 'stack', { get: () => hostile.toString() })],
	])('for %s', (_name, value) => {
		expect(typeof GetErrorMessage(value)).toBe('string');
		expect(typeof GetErrorMessage(value, { jsonStringifyObjects: true })).toBe('string');
		expect(ToError(value) === value || typeof ToError(value).message === 'string').toBe(true);
		expect(['string', 'undefined']).toContain(typeof GetErrorStack(value));
	});
});

describe('ObjectClone and _bsontype', () => {
	it('clones a plain object with a _bsontype field as an object', () => {
		const user = { _bsontype: 'ObjectId', name: 'bob' };
		expect(ObjectClone({ user })).toEqual({ user });
		expect(ObjectClone(user)).not.toBe(user);
		expect(ObjectClone({ _bsontype: 'ObjectId', toString: 'x' })).toEqual({ _bsontype: 'ObjectId', toString: 'x' });
	});

	it('reports a coded error for an instance that cannot be read as text', () => {
		const value = Object.assign(Object.create(Object.create(Object.create(null) as object) as object) as object, { _bsontype: 'ObjectId' });
		expect(() => ObjectClone(value)).toThrow(ObjectUtilsError);
	});
});

describe('cache keys for symbols on engines without symbol WeakMap keys', () => {
	afterEach(() => {
		vi.restoreAllMocks();
	});

	it('keeps a bounded number of identities and never reuses one', () => {
		const original = WeakMap.prototype.set;
		vi.spyOn(WeakMap.prototype, 'set').mockImplementation(function (this: WeakMap<WeakKey, unknown>, key, value) {
			if (typeof key === 'symbol') throw new TypeError('Invalid value used as weak map key');
			return original.call(this, key, value);
		});

		const first = Symbol('first');
		const before = describeValue(first);
		expect(describeValue(first)).toBe(before);
		for (let index = 0; index < 1000; index++) describeValue(Symbol(index));
		const after = describeValue(first);
		expect(after).not.toBe(before);
		expect(describeValue(first)).toBe(after);
	});
});

describe('package metadata', () => {
	it('declares that importing the package has no side effects', () => {
		const manifest = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8')) as { sideEffects?: unknown };
		expect(manifest.sideEffects).toBe(false);
	});
});
