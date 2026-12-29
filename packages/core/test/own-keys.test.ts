import { describe, it, expect } from 'vitest';

import { ObjectEquals } from '../src/index.js';
import { ObjectFilter, FilterObject } from '../src/index.js';
import { MapObject } from '../src/index.js';
import { ObjectPick } from '../src/index.js';
import { ObjectGetPropertyByPath } from '../src/index.js';

// Own-property detection must use Object.prototype.hasOwnProperty.call (Hermes-safe): keys that
// shadow Object.prototype members must not break it, and inherited properties are never "own".
const parseProtoKey = (): Record<string, unknown> => JSON.parse('{"__proto__": 1, "a": 2}') as Record<string, unknown>;

const parseProtoObjectKey = (): Record<string, unknown> =>
	JSON.parse('{"__proto__": {"polluted": true}, "a": 2}') as Record<string, unknown>;

describe('own __proto__ key with an object value', () => {
	const expectSafe = (result: object): void => {
		expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
		expect(Object.prototype.hasOwnProperty.call(result, '__proto__')).toBe(true);
		expect((result as { polluted?: boolean }).polluted).toBeUndefined();
	};

	it('ObjectPick defines it as an own property', () => {
		expectSafe(ObjectPick(parseProtoObjectKey(), ['__proto__', 'a']));
	});

	it('FilterObject defines it as an own property', () => {
		expectSafe(FilterObject(parseProtoObjectKey(), () => true));
	});

	it('MapObject defines it as an own property', () => {
		expectSafe(MapObject(parseProtoObjectKey(), (_key, value) => value));
	});
});

describe('own-property detection', () => {
	describe('ObjectPick', () => {
		it('picks an own key named hasOwnProperty', () => {
			const source: Record<string, unknown> = { hasOwnProperty: 1, a: 2 };
			expect(ObjectPick(source, ['hasOwnProperty', 'a'])).toEqual({ hasOwnProperty: 1, a: 2 });
		});

		it('picks an own key named constructor', () => {
			const source: Record<string, unknown> = { constructor: 'x' };
			expect(ObjectPick(source, ['constructor'])).toEqual({ constructor: 'x' });
		});

		it('handles an own __proto__ key without changing the result prototype', () => {
			const result = ObjectPick(parseProtoKey(), ['__proto__', 'a']);
			expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
			expect(result.a).toBe(2);
		});

		it('does not pick inherited properties', () => {
			const source: Record<string, unknown> = Object.create({ inherited: 1 }) as Record<string, unknown>;
			source.own = 2;
			expect(ObjectPick(source, ['inherited', 'own', 'toString'])).toEqual({ own: 2 });
		});
	});

	describe('ObjectFilter / FilterObject', () => {
		it('matches an own key named hasOwnProperty', () => {
			expect(ObjectFilter({ hasOwnProperty: 1 }, { hasOwnProperty: 1 })).toBe(true);
			expect(ObjectFilter({ hasOwnProperty: 1 }, { hasOwnProperty: 2 })).toBe(false);
		});

		it('rejects unsafe constructor and __proto__ filter keys', () => {
			expect(ObjectFilter({ constructor: 1 }, { constructor: 1 })).toBe(false);
			expect(ObjectFilter(parseProtoKey(), JSON.parse('{"__proto__": 1}') as Record<string, unknown>)).toBe(false);
		});

		it('does not match inherited properties', () => {
			const source = Object.create({ a: 1 }) as Record<string, unknown>;
			expect(ObjectFilter(source, { a: 1 })).toBe(false);
		});

		it('FilterObject keeps own hasOwnProperty and constructor keys and skips inherited ones', () => {
			const source = Object.create({ inherited: 1 }) as Record<string, unknown>;
			Object.assign(source, { hasOwnProperty: 1, constructor: 2 });
			expect(FilterObject(source, () => true)).toEqual({ hasOwnProperty: 1, constructor: 2 });
		});

		it('FilterObject handles an own __proto__ key without changing the result prototype', () => {
			const result = FilterObject(parseProtoKey(), () => true);
			expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
			expect(result.a).toBe(2);
		});
	});

	describe('ObjectEquals', () => {
		it('compares own keys named hasOwnProperty, constructor and __proto__', () => {
			expect(ObjectEquals({ hasOwnProperty: 1 }, { hasOwnProperty: 1 })).toBe(true);
			expect(ObjectEquals({ hasOwnProperty: 1 }, { hasOwnProperty: 2 })).toBe(false);
			expect(ObjectEquals({ constructor: 1 }, { constructor: 1 })).toBe(true);
			expect(ObjectEquals({ constructor: 1 }, { a: 1 })).toBe(false);
			expect(ObjectEquals(parseProtoKey(), parseProtoKey())).toBe(true);
			expect(ObjectEquals(parseProtoKey(), { a: 2, b: 1 })).toBe(false);
		});

		it('does not treat an inherited property as a matching own key', () => {
			const left = { x: undefined, z: 2 };
			const right = Object.assign(Object.create({ x: undefined }) as Record<string, unknown>, { y: 1, z: 2 });
			expect(ObjectEquals(left, right)).toBe(false);
		});
	});

	describe('ObjectGetPropertyByPath', () => {
		it('reads an own key named hasOwnProperty', () => {
			expect(ObjectGetPropertyByPath({ hasOwnProperty: 5 }, 'hasOwnProperty')).toBe(5);
			expect(ObjectGetPropertyByPath({ a: { hasOwnProperty: 6 } }, 'a.hasOwnProperty')).toBe(6);
		});

		it('returns the default for constructor and __proto__ segments', () => {
			expect(ObjectGetPropertyByPath({ constructor: 1 }, 'constructor', 'd')).toBe('d');
			expect(ObjectGetPropertyByPath(parseProtoKey(), '__proto__', 'd')).toBe('d');
		});

		it('returns the default for inherited properties', () => {
			const source = Object.create({ a: 1 }) as Record<string, unknown>;
			expect(ObjectGetPropertyByPath(source, 'a', 'd')).toBe('d');
			expect(ObjectGetPropertyByPath({}, 'toString', 'd')).toBe('d');
		});
	});

	describe('MapObject', () => {
		it('maps own keys named hasOwnProperty and constructor', () => {
			const source: Record<string, number> = { hasOwnProperty: 1, constructor: 2 };
			expect(MapObject(source, (_key, value) => value * 10)).toEqual({ hasOwnProperty: 10, constructor: 20 });
		});

		it('visits an own __proto__ key without changing the result prototype', () => {
			const seen: string[] = [];
			const result = MapObject(parseProtoKey(), (key, value) => {
				seen.push(String(key));
				return value;
			});
			expect(seen).toContain('__proto__');
			expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
		});

		it('skips inherited properties', () => {
			const source = Object.create({ inherited: 1 }) as Record<string, number>;
			source.own = 2;
			expect(MapObject(source, (_key, value) => value)).toEqual({ own: 2 });
		});
	});
});
