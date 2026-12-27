import { describe, expect, it } from 'vitest';
import { SanitizeJsonSchema } from '../src/index.js';

describe('SanitizeJsonSchema', () => {
	it('removes $-prefixed keys at every depth', () => {
		const input = { $schema: 'x', type: 'object', anyOf: [{ $ref: '#', type: 'string' }, null, 1], properties: { a: { $id: 'a' } } };
		expect(SanitizeJsonSchema(input)).toEqual({ type: 'object', anyOf: [{ type: 'string' }, null, 1], properties: { a: {} } });
		expect(input.$schema).toBe('x');
	});
	it.each([null, undefined, 1, 'x', [{ a: 1 }]])('returns {} for %o', (input) => expect(SanitizeJsonSchema(input)).toEqual({}));
});
