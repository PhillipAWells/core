import { describe, it, expect } from 'vitest';

import { SanitizeJsonSchema } from '../src/index.js';

describe('SanitizeJsonSchema', () => {
	it('should remove keys prefixed with $ at root level', () => {
		const input = {
			name: 'test',
			$private: 'hidden',
			value: 42,
		};
		const result = SanitizeJsonSchema(input);
		expect(result).toEqual({ name: 'test', value: 42 });
		expect(result).not.toHaveProperty('$private');
	});

	it('should recursively remove nested $-prefixed keys', () => {
		const input = {
			name: 'test',
			nested: {
				$internal: 'secret',
				public: 'visible',
			},
			$root: 'hidden',
		};
		const result = SanitizeJsonSchema(input);
		expect(result).toEqual({
			name: 'test',
			nested: { public: 'visible' },
		});
		expect(result.nested).not.toHaveProperty('$internal');
		expect(result).not.toHaveProperty('$root');
	});

	it('should handle deeply nested $-prefixed keys', () => {
		const input = {
			level1: {
				level2: {
					$hidden: 'value',
					visible: 'data',
				},
			},
		};
		const result = SanitizeJsonSchema(input);
		expect(result).toEqual({
			level1: {
				level2: { visible: 'data' },
			},
		});
	});

	it('should sanitize nested objects in arrays', () => {
		const input = {
			items: [
				{ id: 1, $internal: 'hidden' },
				{ id: 2, $secret: 'removed' },
			],
		};
		const result = SanitizeJsonSchema(input);
		expect(result).toEqual({
			items: [{ id: 1 }, { id: 2 }],
		});
		const items = result.items as Record<string, unknown>[];
		expect(items[0]).not.toHaveProperty('$internal');
	});

	it('should handle null input gracefully', () => {
		const result = SanitizeJsonSchema(null);
		expect(result).toEqual({});
	});

	it('should handle undefined input gracefully', () => {
		const result = SanitizeJsonSchema(undefined);
		expect(result).toEqual({});
	});

	it('should handle primitive inputs by returning empty object', () => {
		expect(SanitizeJsonSchema(42)).toEqual({});
		expect(SanitizeJsonSchema('string')).toEqual({});
		expect(SanitizeJsonSchema(true)).toEqual({});
	});

	it('should handle function inputs by returning empty object', () => {
		// eslint-disable-next-line @typescript-eslint/no-empty-function
		const fn = () => {};
		const result = SanitizeJsonSchema(fn);
		expect(result).toEqual({});
	});

	it('should preserve valid keys while removing $ prefixed ones', () => {
		const input = {
			$schema: 'http://example.com',
			$id: 'test-id',
			title: 'Test',
			properties: { name: { type: 'string' } },
		};
		const result = SanitizeJsonSchema(input);
		expect(result).toEqual({
			title: 'Test',
			properties: { name: { type: 'string' } },
		});
		expect(result).not.toHaveProperty('$schema');
		expect(result).not.toHaveProperty('$id');
	});

	it('should preserve data integrity for valid keys in nested structures', () => {
		const input = {
			$meta: 'removed',
			data: {
				$internal: 'removed',
				content: 'preserved',
				nested: {
					$secret: 'removed',
					value: 123,
				},
			},
		};
		const result = SanitizeJsonSchema(input);
		expect(result).toEqual({
			data: {
				content: 'preserved',
				nested: { value: 123 },
			},
		});
	});

	it('should handle empty object input', () => {
		const result = SanitizeJsonSchema({});
		expect(result).toEqual({});
	});

	it('should handle object with only $ prefixed keys', () => {
		const input = {
			$key1: 'value1',
			$key2: 'value2',
		};
		const result = SanitizeJsonSchema(input);
		expect(result).toEqual({});
	});

	describe('prototype pollution protection', () => {
		it('blocks __proto__ key from polluting the returned object prototype', () => {
			// JSON.parse (unlike the `{ __proto__: ... }` object-literal syntax) creates a genuine
			// own enumerable property literally named "__proto__" rather than reassigning the
			// internal [[Prototype]] slot at construction time — this is the real-world vector.
			const malicious = JSON.parse('{"__proto__":{"polluted":true}}') as Record<string, unknown>;
			const result = SanitizeJsonSchema(malicious);
			expect(result).toEqual({});
			expect(Object.prototype.hasOwnProperty.call(result, '__proto__')).toBe(false);
			// The prototype-pollution vulnerability being fixed here is bracket-assignment
			// (`cleanSchema[key] = value`) invoking the inherited `__proto__` setter, which
			// reassigns the *returned object's own* [[Prototype]] to the attacker-controlled value.
			expect(Object.getPrototypeOf(result)).toBe(Object.prototype);
			expect((result as Record<string, unknown>)['polluted']).toBeUndefined();
		});

		it('blocks constructor key', () => {
			const input = { name: 'test', constructor: 'dangerous' };
			const result = SanitizeJsonSchema(input);
			expect(result).toEqual({ name: 'test' });
		});

		it('blocks prototype key', () => {
			const input = { value: 1, prototype: 'dangerous' };
			const result = SanitizeJsonSchema(input);
			expect(result).toEqual({ value: 1 });
		});

		it('blocks nested __proto__ keys', () => {
			const malicious = JSON.parse('{"nested":{"__proto__":{"polluted":true}}}') as Record<string, unknown>;
			const result = SanitizeJsonSchema(malicious);
			expect(result).toEqual({ nested: {} });
			expect(({} as Record<string, unknown>)['polluted']).toBeUndefined();
		});
	});
});
