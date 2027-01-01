import { runInNewContext } from 'node:vm';
import { describe, expect, it } from 'vitest';

import { ObjectEquals } from '../src/index.js';

/** Asserts the result in both argument orders. */
const check = (a: unknown, b: unknown, expected: boolean): void => {
	expect(ObjectEquals(a, b)).toBe(expected);
	expect(ObjectEquals(b, a)).toBe(expected);
};

const hidden = (key: string | symbol, value: unknown): object => Object.defineProperty({}, key, { value });

describe('ObjectEquals primitives and functions', () => {
	it('matches signed zeros and keeps primitives apart from their wrappers', () => {
		check(0, -0, true);
		check(1, Object(1), false);
		check(Object(0), Object(-0), false);
		check(Object(Number.NaN), Object(Number.NaN), true);
	});

	it('matches functions only with themselves', () => {
		const fn = (): number => 1;
		check(fn, fn, true);
		check(fn, (): number => 1, false);
	});
});

describe('ObjectEquals properties and symbols', () => {
	const symbol = Symbol('s');

	it('counts enumerable string keys and every own symbol key', () => {
		check(hidden('a', 1), {}, true);
		check(hidden('a', 1), { a: 1 }, false);
		check(hidden(symbol, 1), {}, false);
		check(hidden(symbol, 1), { [symbol]: 1 }, true);
		check({ a: undefined }, {}, false);
	});

	it('reads getters, but only once the keys agree', () => {
		const failing = {
			get a(): number {
				throw new Error('read');
			},
		};
		check(
			{
				get a() {
					return 1;
				},
			},
			{ a: 1 },
			true,
		);
		check(failing, { b: 1 }, false);
		expect(() => ObjectEquals(failing, { a: 1 })).toThrow('read');
	});

	it('separates objects by their built-in tag', () => {
		const list = function (): IArguments {
			// eslint-disable-next-line prefer-rest-params -- an arguments object is the value under test
			return arguments;
		};
		check(list(), { 0: undefined }, false);
		check({ [Symbol.toStringTag]: 'Date' }, {}, false);
		check({ [Symbol.toStringTag]: 'Promise' }, { [Symbol.toStringTag]: 'Promise' }, true);
	});

	it('does not throw for an object that only borrows a built-in prototype', () => {
		check(Object.create(Date.prototype), Object.create(Date.prototype), true);
		check(Object.create(Map.prototype), Object.create(Map.prototype), true);
		check(Object.create(Date.prototype), new Date(0), false);
	});
});

describe('ObjectEquals classes and prototypes', () => {
	it('tells apart classes that share a name', () => {
		const make = (): object =>
			new (class Point {
				public x = 1;
			})();
		check(make(), make(), false);
	});

	it('compares custom prototypes by identity', () => {
		const shared = { inherited: 1 };
		check(Object.create(shared), Object.create(shared), true);
		check(Object.create({ inherited: 1 }), Object.create({ inherited: 1 }), false);
		check(Object.create(null), {}, true);
	});

	it('tells subclasses of built-ins from their base', () => {
		class List extends Array<number> {}
		class Moment extends Date {}
		class Registry extends Map<number, number> {
			public override get [Symbol.toStringTag](): string {
				return 'Registry';
			}
		}
		check(List.from([1]), [1], false);
		check(List.from([1]), List.from([1]), true);
		check(new Moment(0), new Date(0), false);
		check(new Registry([[1, 1]]), new Registry([[1, 2]]), false);
	});

	it('matches built-ins of another realm, but not its classes or weak collections', () => {
		check(runInNewContext('new Map([[1, {}]])'), new Map([[1, {}]]), true);
		check(runInNewContext('({ a: /x/g })'), { a: /x/g }, true);
		check(runInNewContext('new Error("a")'), new Error('a'), true);
		check(runInNewContext('new WeakMap()'), new WeakMap(), false);
		check(runInNewContext('new WeakSet()'), new WeakSet(), false);
		check(runInNewContext('Promise.resolve(1)'), Promise.resolve(1), false);
		check(runInNewContext('new (class Point {})()'), new (class Point {})(), false);
	});
});

describe('ObjectEquals Date, RegExp, errors and arrays', () => {
	it('ignores extra properties of dates, patterns, collections and arrays', () => {
		check(Object.assign(new Date(0), { a: 1 }), new Date(0), true);
		check(Object.assign(/a/, { a: 1 }), /a/, true);
		check(Object.assign(new Set([1]), { a: 1 }), new Set([1]), true);
		check(Object.assign([1], { a: 1 }), [1], true);
		check(/a/, /b/, false);
	});

	it('reads array holes as undefined', () => {
		// eslint-disable-next-line no-sparse-arrays
		check([, 1], [undefined, 1], true);
		check(new Array(2), new Array(3), false);
	});

	it('counts enumerable and symbol properties of errors, not the stack', () => {
		const moved = Object.assign(new Error('a'), { stack: 'elsewhere' });
		check(moved, new Error('a'), true);
		check(new Error('a'), new Error('a', { cause: undefined }), true);
		check(Object.assign(new Error('a'), { code: 1 }), new Error('a'), false);
		check(Object.assign(new Error('a'), { [Symbol.for('s')]: 1 }), new Error('a'), false);
		check(new TypeError('a'), new Error('a'), false);
	});
});

describe('ObjectEquals web types and weak references', () => {
	it('compares URL by address', () => {
		check(new URL('https://a.example/x?y=1'), new URL('https://a.example/x?y=1'), true);
		check(new URL('https://a.example'), new URL('https://b.example'), false);
	});

	it('compares URLSearchParams by parameters and their order', () => {
		check(new URLSearchParams('a=1&b=2'), new URLSearchParams({ a: '1', b: '2' }), true);
		check(new URLSearchParams('a=1'), new URLSearchParams('a=2'), false);
		check(new URLSearchParams('a=1&b=2'), new URLSearchParams('b=2&a=1'), false);
	});

	it('compares Headers by content, whatever the case and order of the names', () => {
		check(new Headers({ A: '1', b: '2' }), new Headers({ B: '2', a: '1' }), true);
		check(new Headers({ a: '1' }), new Headers({ a: '2' }), false);
		check(new Headers({ a: '1' }), new Headers(), false);
	});

	it('matches a WeakRef only with itself', () => {
		const target = {};
		const ref = new WeakRef(target);
		check(ref, ref, true);
		check(ref, new WeakRef(target), false);
	});

	it('compares an impostor by its properties', () => {
		const impostor = (id: number): object => Object.assign(Object.create(URL.prototype) as object, { id });
		check(impostor(1), impostor(1), true);
		check(impostor(1), impostor(2), false);
	});
});

describe('ObjectEquals binary data', () => {
	it('compares views by the content they cover', () => {
		const padded = new Uint8Array([9, 1]).buffer;
		check(new Uint8Array(padded, 1), new Uint8Array([1]), true);
		check(new DataView(padded, 1), new DataView(new Uint8Array([1]).buffer), true);
		check(new Uint8Array(1), new Uint8Array(2), false);
		check(new Float64Array([0]), new Float64Array([-0]), true);
		check(new DataView(new ArrayBuffer(1)), new Uint8Array(1), false);
	});

	it('compares shared and unshared buffers by content, never with each other', () => {
		check(new SharedArrayBuffer(1), new SharedArrayBuffer(1), true);
		check(new SharedArrayBuffer(1), new SharedArrayBuffer(2), false);
		check(new ArrayBuffer(1), new ArrayBuffer(2), false);
		check(new ArrayBuffer(1), new SharedArrayBuffer(1), false);
	});
});

describe('ObjectEquals Map and Set matching', () => {
	it('pairs every entry with exactly one other', () => {
		check(new Set([{ a: 1 }, { a: 1 }]), new Set([{ a: 1 }, { a: 2 }]), false);
		check(
			new Map([
				[{ x: 1 }, 1],
				[{ x: 1 }, 2],
			]),
			new Map([
				[{ x: 1 }, 2],
				[{ x: 1 }, 1],
			]),
			true,
		);
		check(new Set([undefined]), new Set([null]), false);
		check(new Map([[1, undefined]]), new Map([[2, undefined]]), false);
	});

	it('looks past an identical key whose value differs', () => {
		const key = {};
		check(
			new Map([
				[key, 1],
				[{}, 2],
			]),
			new Map([
				[key, 2],
				[{}, 1],
			]),
			true,
		);
	});
});

describe('ObjectEquals cycles', () => {
	it('matches cycles of different lengths that unfold alike', () => {
		const one: Record<string, unknown> = {};
		one['self'] = one;
		const two: Record<string, unknown> = {};
		two['self'] = { self: two };
		check(one, two, true);
		check(one, { self: { self: {} } }, false);
	});

	it('matches arrays and sets that contain themselves', () => {
		const list = (): unknown[] => {
			const value: unknown[] = [];
			value.push(value);
			return value;
		};
		const set = (): Set<unknown> => {
			const value = new Set<unknown>();
			value.add(value);
			return value;
		};
		check(list(), list(), true);
		check(set(), set(), true);
	});
});
