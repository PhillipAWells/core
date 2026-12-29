import { describe, expect, it } from 'vitest';

import { ArrayShuffle, ObjectMerge, ObjectSetPropertyByPath, StableStringify } from '../src/index.js';

describe('ObjectMerge onto a member that cannot be assigned', () => {
	class Named {
		public a = 1;

		public get name(): string {
			return 'from the class';
		}
	}

	it('gives the result its own property with the source value', () => {
		const target = new Named();
		const result = ObjectMerge<Record<string, unknown>>(target as never, { name: 'from the source' });
		expect(result).toBeInstanceOf(Named);
		expect(result['name']).toBe('from the source');
		expect(target.name).toBe('from the class');
	});

	it('also for an own accessor without a setter', () => {
		const target = Object.defineProperty(new Named(), 'id', { get: () => 'old', enumerable: true });
		expect(ObjectMerge<Record<string, unknown>>(target as never, { id: 'new' })['id']).toBe('new');
	});

	it('also for a read-only value of the class', () => {
		class Fixed extends Named {}
		Object.defineProperty(Fixed.prototype, 'kind', { value: 'fixed' });
		expect(ObjectMerge<Record<string, unknown>>(new Fixed() as never, { kind: 'loose' })['kind']).toBe('loose');
	});
});

describe('ObjectSetPropertyByPath', () => {
	it.each([
		['a frozen object', Object.freeze({}), 'a'],
		['a frozen parent', Object.freeze({}), 'a.b'],
		['an array length', { a: [1] }, 'a.length.x'],
		['a getter without a setter', Object.defineProperty({}, 'a', { get: () => 1 }), 'a'],
	])('does not throw for %s', (_name, target, path) => {
		expect(() => ObjectSetPropertyByPath(target, path, 1)).not.toThrow();
	});
});

describe('ArrayShuffle types', () => {
	it('does not accept a read-only array together with mutate', () => {
		const frozen: readonly number[] = [1, 2, 3];
		const check = (): void => {
			// @ts-expect-error a read-only array cannot be shuffled in place
			ArrayShuffle(frozen, undefined, true);
		};
		expect(check).toBeTypeOf('function');
		expect(ArrayShuffle(frozen)).toHaveLength(3);
	});
});

describe('StableStringify and JSON.stringify', () => {
	it('refuses a BigInt wrapper', () => {
		expect(() => StableStringify({ a: Object(1n) as unknown })).toThrow(TypeError);
	});

	it('passes the property key to toJSON', () => {
		const key = { toJSON: (name: string): string => `key:${name}` };
		const value = { a: key, b: [key], c: { d: key } };
		expect(StableStringify(value)).toBe(JSON.stringify(value));
		expect(StableStringify(key)).toBe(JSON.stringify(key));
	});

	it('marks a cycle that goes through toJSON instead of overflowing the stack', () => {
		const node = {
			child: undefined as unknown,
			toJSON(): unknown {
				return { child: this.child };
			},
		};
		node.child = node;
		expect(StableStringify(node)).toBe('{"child":"[Circular]"}');
	});
});
