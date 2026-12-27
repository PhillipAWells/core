import { describe, it, expect } from 'vitest';
import { z } from 'zod';

import {
	OBJECT_ID_SCHEMA,
	SEMVER_SCHEMA,
	ZOD_OBJECT_SCHEMA,
	JSON_SERIALIZABLE_SCHEMA,
	JSON_OBJECT_SCHEMA,
	JSON_DATE_SCHEMA,
} from '../src/index.js';

describe('OBJECT_ID_SCHEMA', () => {
	it('should accept valid 24-character hex strings', () => {
		const validId = '507f1f77bcf86cd799439011';
		const result = OBJECT_ID_SCHEMA.safeParse(validId);
		expect(result.success).toBe(true);
		if (result.success) {
			expect(result.data).toBe(validId);
		}
	});

	it('should accept uppercase hex characters', () => {
		const validId = '507F1F77BCF86CD799439011';
		const result = OBJECT_ID_SCHEMA.safeParse(validId);
		expect(result.success).toBe(true);
	});

	it('should reject non-hex characters', () => {
		const invalidId = '507f1f77bcf86cd79943901z';
		const result = OBJECT_ID_SCHEMA.safeParse(invalidId);
		expect(result.success).toBe(false);
	});

	it('should reject strings shorter than 24 characters', () => {
		const shortId = '507f1f77bcf86cd799439';
		const result = OBJECT_ID_SCHEMA.safeParse(shortId);
		expect(result.success).toBe(false);
	});

	it('should reject strings longer than 24 characters', () => {
		const longId = '507f1f77bcf86cd7994390111';
		const result = OBJECT_ID_SCHEMA.safeParse(longId);
		expect(result.success).toBe(false);
	});
});

describe('SEMVER_SCHEMA', () => {
	it('should parse valid semantic version strings', () => {
		const result = SEMVER_SCHEMA.safeParse('1.2.3');
		expect(result.success).toBe(true);
		if (result.success) {
			expect(result.data.major).toBe(1);
			expect(result.data.minor).toBe(2);
			expect(result.data.patch).toBe(3);
		}
	});

	it('should parse semver with prerelease', () => {
		const result = SEMVER_SCHEMA.safeParse('1.2.3-alpha.1');
		expect(result.success).toBe(true);
	});

	it('should parse semver with build metadata', () => {
		const result = SEMVER_SCHEMA.safeParse('1.2.3+build.123');
		expect(result.success).toBe(true);
	});

	it('should reject invalid semver format', () => {
		expect(() => SEMVER_SCHEMA.parse('1.2')).toThrow();
	});

	it('should reject non-numeric versions', () => {
		expect(() => SEMVER_SCHEMA.parse('a.b.c')).toThrow();
	});
});

describe('ZOD_OBJECT_SCHEMA', () => {
	it('should accept ZodObject instances', () => {
		const zodObj = z.object({ name: z.string() });
		const result = ZOD_OBJECT_SCHEMA.safeParse(zodObj);
		expect(result.success).toBe(true);
	});

	it('should accept complex ZodObject with multiple fields', () => {
		const zodObj = z.object({
			id: z.string(),
			age: z.number(),
			active: z.boolean(),
		});
		const result = ZOD_OBJECT_SCHEMA.safeParse(zodObj);
		expect(result.success).toBe(true);
	});

	it('should reject primitive values', () => {
		expect(ZOD_OBJECT_SCHEMA.safeParse(42).success).toBe(false);
		expect(ZOD_OBJECT_SCHEMA.safeParse('string').success).toBe(false);
		expect(ZOD_OBJECT_SCHEMA.safeParse(true).success).toBe(false);
	});

	it('should reject plain objects', () => {
		const plainObj = { name: 'test' };
		const result = ZOD_OBJECT_SCHEMA.safeParse(plainObj);
		expect(result.success).toBe(false);
	});

	it('should reject non-Zod object schemas', () => {
		const nonZodObj = z.string();
		const result = ZOD_OBJECT_SCHEMA.safeParse(nonZodObj);
		expect(result.success).toBe(false);
	});

	it('should reject null and undefined', () => {
		expect(ZOD_OBJECT_SCHEMA.safeParse(null).success).toBe(false);
		expect(ZOD_OBJECT_SCHEMA.safeParse(undefined).success).toBe(false);
	});
});

describe('JSON_SERIALIZABLE_SCHEMA', () => {
	it('should validate primitive values', () => {
		expect(JSON_SERIALIZABLE_SCHEMA.safeParse('string').success).toBe(true);
		expect(JSON_SERIALIZABLE_SCHEMA.safeParse(42).success).toBe(true);
		expect(JSON_SERIALIZABLE_SCHEMA.safeParse(true).success).toBe(true);
		expect(JSON_SERIALIZABLE_SCHEMA.safeParse(null).success).toBe(true);
	});

	it('should validate nested objects', () => {
		const obj = {
			name: 'test',
			nested: { value: 123 },
		};
		const result = JSON_SERIALIZABLE_SCHEMA.safeParse(obj);
		expect(result.success).toBe(true);
	});

	it('should validate arrays with mixed types', () => {
		const arr = [1, 'string', true, null, { nested: 'value' }];
		const result = JSON_SERIALIZABLE_SCHEMA.safeParse(arr);
		expect(result.success).toBe(true);
	});

	it('should validate deeply nested structures', () => {
		const deepObj = {
			a: {
				b: {
					c: [1, 2, { d: 'deep' }],
				},
			},
		};
		const result = JSON_SERIALIZABLE_SCHEMA.safeParse(deepObj);
		expect(result.success).toBe(true);
	});

	it('should reject objects with non-serializable values', () => {
		// eslint-disable-next-line @typescript-eslint/no-empty-function
		const obj = { fn: () => {} };
		const result = JSON_SERIALIZABLE_SCHEMA.safeParse(obj);
		expect(result.success).toBe(false);
	});

	it('should reject undefined values', () => {
		const result = JSON_SERIALIZABLE_SCHEMA.safeParse(undefined);
		expect(result.success).toBe(false);
	});
});

describe('JSON_OBJECT_SCHEMA', () => {
	it('should accept plain objects with string keys', () => {
		const obj = { key1: 'value', key2: 42 };
		const result = JSON_OBJECT_SCHEMA.safeParse(obj);
		expect(result.success).toBe(true);
	});

	it('should accept objects with nested values', () => {
		const obj = { nested: { value: 123 } };
		const result = JSON_OBJECT_SCHEMA.safeParse(obj);
		expect(result.success).toBe(true);
	});

	it('should accept empty objects', () => {
		const result = JSON_OBJECT_SCHEMA.safeParse({});
		expect(result.success).toBe(true);
	});

	it('should accept objects with array values', () => {
		const obj = { items: [1, 2, 3] };
		const result = JSON_OBJECT_SCHEMA.safeParse(obj);
		expect(result.success).toBe(true);
	});

	it('should reject non-objects', () => {
		expect(JSON_OBJECT_SCHEMA.safeParse('string').success).toBe(false);
		expect(JSON_OBJECT_SCHEMA.safeParse(42).success).toBe(false);
		expect(JSON_OBJECT_SCHEMA.safeParse(null).success).toBe(false);
	});

	it('should reject arrays', () => {
		const result = JSON_OBJECT_SCHEMA.safeParse([1, 2, 3]);
		expect(result.success).toBe(false);
	});

	it('should reject objects with non-string keys (converted to strings)', () => {
		// eslint-disable-next-line @typescript-eslint/no-empty-function
		const fn = () => {};
		const result = JSON_OBJECT_SCHEMA.safeParse({ fn });
		expect(result.success).toBe(false);
	});
});

describe('JSON_DATE_SCHEMA', () => {
	it('should parse valid ISO date strings', () => {
		const dateStr = '2026-05-23T12:00:00Z';
		const result = JSON_DATE_SCHEMA.safeParse(dateStr);
		expect(result.success).toBe(true);
		if (result.success) {
			expect(result.data).toBeInstanceOf(Date);
			expect(result.data.toISOString()).toContain('2026-05-23');
		}
	});

	it('should parse various date formats', () => {
		const formats = ['2026-05-23', '2026-05-23T12:00:00', '2026-05-23T12:00:00.123Z'];
		formats.forEach((fmt) => {
			const result = JSON_DATE_SCHEMA.safeParse(fmt);
			expect(result.success).toBe(true);
			if (result.success) {
				expect(result.data).toBeInstanceOf(Date);
			}
		});
	});

	it('should reject invalid date strings', () => {
		const invalidDateStr = 'not-a-date';
		const result = JSON_DATE_SCHEMA.safeParse(invalidDateStr);
		expect(result.success).toBe(false);
		if (!result.success) {
			expect(result.error.message).toContain('Invalid date');
		}
	});

	it('should handle edge case dates', () => {
		const result1 = JSON_DATE_SCHEMA.safeParse('1970-01-01T00:00:00Z');
		expect(result1.success).toBe(true);
		if (result1.success) {
			expect(result1.data.getTime()).toBe(0);
		}
	});

	it('should reject non-string inputs', () => {
		expect(JSON_DATE_SCHEMA.safeParse(12345).success).toBe(false);
		expect(JSON_DATE_SCHEMA.safeParse(new Date()).success).toBe(false);
	});
});
