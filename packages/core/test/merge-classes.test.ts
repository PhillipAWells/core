import { describe, expect, it } from 'vitest';
import { ObjectEquals, ObjectMerge, ObjectSortKeys, StableStringify } from '../src/index.js';

class Config {
	public nested = { a: 1 };
	public list = [1];
	get size(): number {
		return this.list.length;
	}
}

describe('ObjectMerge and classes', () => {
	it('copies a user class target, keeping its class', () => {
		const target = new Config();
		const result = ObjectMerge<Config>(target, { nested: { a: 2 }, list: [2] });
		expect(result).toBeInstanceOf(Config);
		expect(result).not.toBe(target);
		expect(result.nested).toEqual({ a: 2 });
		expect(result.size).toBe(2);
		expect(target.nested).toEqual({ a: 1 });
		expect(target.list).toEqual([1]);
	});

	it('shares no nested value with a class target', () => {
		const target = new Config();
		const result = ObjectMerge<Config>(target, {});
		expect(result.nested).not.toBe(target.nested);
		expect(result.list).not.toBe(target.list);
	});

	it.each([new Date(0), new Map([['a', 1]]), new Set([1]), new URL('https://example.com/'), new (class Stamp extends Date {})(0)])(
		'takes the source over the built-in target %s',
		(target) => {
			const result = ObjectMerge<object>(target, { extra: 1 });
			expect(result).toEqual({ extra: 1 });
		},
	);

	it('takes a source of another kind whole', () => {
		const config = new Config();
		const date = new Date(0);
		expect(ObjectMerge<object>({ a: 1 }, config)).toBe(config);
		expect(ObjectMerge<object>(new Config(), config)).toBe(config);
		expect(ObjectMerge<object>({ a: 1 }, date)).toBe(date);
		expect(ObjectMerge<object>({ a: 1 }, [2])).toEqual([2]);
	});

	it('shares no nested value with a plain target', () => {
		const target = { kept: { list: [{ a: 1 }] }, both: { a: 1 } };
		const result = ObjectMerge<typeof target>(target, { both: { a: 2 } });
		expect(result.kept).toEqual(target.kept);
		expect(result.kept).not.toBe(target.kept);
		expect(result.kept.list[0]).not.toBe(target.kept.list[0]);
	});

	it('ends on cycles in both arguments', () => {
		const target: Record<string, unknown> = {};
		target['self'] = target;
		const source: Record<string, unknown> = {};
		source['self'] = source;
		const result = ObjectMerge<Record<string, unknown>>(target, source);
		expect(result['self']).toBe(result);
		expect(ObjectMerge<Record<string, unknown>>(target, { a: 1 })['self']).not.toBe(target);
	});
});

describe('wrapped bigints and symbols', () => {
	it('compares them by value', () => {
		const symbol = Symbol('a');
		expect(ObjectEquals(Object(1n), Object(1n))).toBe(true);
		expect(ObjectEquals(Object(1n), Object(2n))).toBe(false);
		expect(ObjectEquals(Object(symbol), Object(symbol))).toBe(true);
		expect(ObjectEquals(Object(symbol), Object(Symbol('a')))).toBe(false);
	});
});

describe('sorting and stable text', () => {
	it('sorts numbered keys by number, ahead of other keys', () => {
		const input = { b: 1, '10a': 2, '9a': 3, a: 4 };
		expect(Object.keys(ObjectSortKeys(input, { numeric: true }))).toEqual(['9a', '10a', 'a', 'b']);
	});

	it('writes boxed primitives as their value and nothing as undefined', () => {
		expect(StableStringify([new Number(1), new String('a')])).toBe('[1,"a"]');
		expect(StableStringify(undefined)).toBeUndefined();
	});
});
