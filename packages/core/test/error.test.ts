import { describe, expect, it } from 'vitest';
import {
	AssertErrorMetadata,
	BaseError,
	ERROR_METADATA_SCHEMA,
	GetErrorMessage,
	GetErrorStack,
	ValidateErrorMetadata,
} from '../src/index.js';

describe('error metadata', () => {
	it.each([{}, { code: 'X' }, { cause: new Error('c') }, { extra: 1 }])('accepts %o', (metadata) => {
		expect(ValidateErrorMetadata(metadata)).toBe(true);
		expect(() => AssertErrorMetadata(metadata)).not.toThrow();
	});
	it.each([null, 'x', { code: 1 }, { cause: 'no' }])('rejects %o', (metadata) => {
		expect(ValidateErrorMetadata(metadata)).toBe(false);
		expect(() => AssertErrorMetadata(metadata)).toThrow();
	});
	it('strips unknown keys when parsed', () => expect(ERROR_METADATA_SCHEMA.parse({ extra: 1 })).toEqual({}));
});

describe('BaseError', () => {
	class CustomError extends BaseError {}

	it('keeps metadata, code, cause, name and prototype', () => {
		const cause = new Error('root');
		const error = new CustomError('boom', { code: 'E', cause });
		expect(error).toBeInstanceOf(CustomError);
		expect(error).toBeInstanceOf(BaseError);
		expect(error).toMatchObject({ message: 'boom', name: 'CustomError', Code: 'E' });
		expect(error.Cause).toBe(cause);
		expect(error.cause).toBe(cause);
		expect(error.Metadata).toEqual({ code: 'E', cause });
		expect(error.stack).toContain('boom');
	});
	it('defaults to empty metadata', () => {
		const error = new BaseError('x');
		expect(error.Metadata).toEqual({});
		expect(error.Code).toBeUndefined();
		expect(error.Cause).toBeUndefined();
	});
	it('rejects invalid metadata', () => expect(() => new BaseError('x', { code: 2 as unknown as string })).toThrow(/code/));
});

describe('error utilities', () => {
	it.each([
		[new Error('m'), 'm'],
		['plain', 'plain'],
		[42, '42'],
		[null, 'null'],
		[undefined, 'undefined'],
	])('GetErrorMessage(%o)', (value, expected) => expect(GetErrorMessage(value)).toBe(expected));
	it('returns a stack only for errors that have one', () => {
		const error = new Error('m');
		expect(GetErrorStack(error)).toBe(error.stack);
		error.stack = '';
		expect(GetErrorStack(error)).toBeUndefined();
		expect(GetErrorStack('m')).toBeUndefined();
	});
});
