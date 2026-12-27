import { SemVer } from 'semver';
import { describe, expect, it } from 'vitest';
import { z } from 'zod/v4';
import {
	JSON_DATE_SCHEMA,
	JSON_OBJECT_SCHEMA,
	JSON_SERIALIZABLE_SCHEMA,
	OBJECT_ID_SCHEMA,
	SEMVER_SCHEMA,
	ZOD_OBJECT_SCHEMA,
} from '../src/index.js';

describe('zod schemas', () => {
	it('validates object ids', () => {
		expect(OBJECT_ID_SCHEMA.parse('0123456789abcdefABCDEF01')).toBe('0123456789abcdefABCDEF01');
		expect(OBJECT_ID_SCHEMA.safeParse('123').error?.issues[0]?.message).toBe('Invalid ObjectId');
	});
	it('parses semver strings', () => {
		expect(SEMVER_SCHEMA.parse('1.2.3-rc.1')).toBeInstanceOf(SemVer);
		expect(SEMVER_SCHEMA.safeParse('nope').error?.issues[0]?.message).toBe('Invalid semver string: "nope"');
	});
	it('accepts only zod object schemas', () => {
		expect(ZOD_OBJECT_SCHEMA.safeParse(z.object({})).success).toBe(true);
		expect(ZOD_OBJECT_SCHEMA.safeParse(z.string()).success).toBe(false);
	});
	it('accepts JSON values and rejects others', () => {
		const value = { a: [1, 'x', true, null, { b: [] }] };
		expect(JSON_SERIALIZABLE_SCHEMA.parse(value)).toEqual(value);
		expect(JSON_OBJECT_SCHEMA.parse(value)).toEqual(value);
		expect(JSON_SERIALIZABLE_SCHEMA.safeParse({ a: () => 1 }).success).toBe(false);
		expect(JSON_OBJECT_SCHEMA.safeParse([1]).success).toBe(false);
	});
	it('converts date strings without validating them', () => {
		expect(JSON_DATE_SCHEMA.parse('2020-01-02T00:00:00.000Z')).toEqual(new Date('2020-01-02T00:00:00.000Z'));
		expect(JSON_DATE_SCHEMA.parse('junk').getTime()).toBeNaN();
	});
});
