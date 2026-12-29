import { describe, it, expect } from 'vitest';

import { GetErrorMessage, GetErrorStack, ToError, IsErrnoException } from '../src/index.js';

describe('GetErrorMessage', () => {
	it('returns error.message for Error instances', () => {
		const error = new Error('test message');
		expect(GetErrorMessage(error)).toBe('test message');
	});

	it('returns the string coercion for a plain string input', () => {
		expect(GetErrorMessage('plain string')).toBe('plain string');
	});

	it('returns the string coercion for a number input', () => {
		expect(GetErrorMessage(42)).toBe('42');
	});

	it("returns 'null' (the string) for null input", () => {
		expect(GetErrorMessage(null)).toBe('null');
	});

	it("returns 'undefined' (the string) for undefined input", () => {
		expect(GetErrorMessage(undefined)).toBe('undefined');
	});

	it("returns '[object Object]' for a plain object (not an Error)", () => {
		const plainObject = { key: 'value' };
		expect(GetErrorMessage(plainObject)).toBe('[object Object]');
	});

	it('returns empty string when an Error has an empty message', () => {
		const error = new Error('');
		expect(GetErrorMessage(error)).toBe('');
	});

	describe('jsonStringifyObjects option', () => {
		it('defaults to false — unchanged behavior for a plain object', () => {
			const plainObject = { key: 'value' };
			expect(GetErrorMessage(plainObject, {})).toBe('[object Object]');
		});

		it('JSON-stringifies a plain object when opted in', () => {
			const plainObject = { key: 'value', nested: { n: 1 } };
			expect(GetErrorMessage(plainObject, { jsonStringifyObjects: true })).toBe(JSON.stringify(plainObject));
		});

		it('JSON-stringifies an array when opted in', () => {
			const arr = [1, 'two', { three: 3 }];
			expect(GetErrorMessage(arr, { jsonStringifyObjects: true })).toBe(JSON.stringify(arr));
		});

		it('still returns error.message for Error instances even when opted in', () => {
			const error = new Error('boom');
			expect(GetErrorMessage(error, { jsonStringifyObjects: true })).toBe('boom');
		});

		it('still returns the string coercion for primitives when opted in', () => {
			expect(GetErrorMessage(42, { jsonStringifyObjects: true })).toBe('42');
			expect(GetErrorMessage('plain string', { jsonStringifyObjects: true })).toBe('plain string');
		});

		it("returns 'null' for null even when opted in (not treated as a serializable object)", () => {
			expect(GetErrorMessage(null, { jsonStringifyObjects: true })).toBe('null');
		});

		it('falls back to String() for a circular object when opted in', () => {
			const circular: Record<string, unknown> = { key: 'value' };
			circular.self = circular;
			expect(GetErrorMessage(circular, { jsonStringifyObjects: true })).toBe(String(circular));
			expect(GetErrorMessage(circular, { jsonStringifyObjects: true })).toBe('[object Object]');
		});

		it('falls back to String() when JSON.stringify would return undefined (e.g. a toJSON() returning undefined)', () => {
			const undefinedToJson = { toJSON: () => undefined };
			expect(JSON.stringify(undefinedToJson)).toBeUndefined();
			expect(GetErrorMessage(undefinedToJson, { jsonStringifyObjects: true })).toBe(String(undefinedToJson));
		});

		it('does not JSON-stringify when option is explicitly false', () => {
			const plainObject = { key: 'value' };
			expect(GetErrorMessage(plainObject, { jsonStringifyObjects: false })).toBe('[object Object]');
		});
	});

	describe('cause surfacing', () => {
		it('appends the cause message when cause is another Error instance', () => {
			const error = new Error('fetch failed', { cause: new Error('DEPTH_ZERO_SELF_SIGNED_CERT') });
			expect(GetErrorMessage(error)).toBe('fetch failed (caused by: DEPTH_ZERO_SELF_SIGNED_CERT)');
		});

		it('appends the cause message when cause is a plain string', () => {
			const error = new Error('failed', { cause: 'plain string cause' });
			expect(GetErrorMessage(error)).toBe('failed (caused by: plain string cause)');
		});

		it('appends the string coercion of a non-Error, non-string cause', () => {
			const error = new Error('failed', { cause: { key: 'value' } });
			expect(GetErrorMessage(error)).toBe('failed (caused by: [object Object])');
		});

		it('appends the JSON representation of a non-Error object cause when jsonStringifyObjects is set', () => {
			const cause = { code: 'DEPTH_ZERO_SELF_SIGNED_CERT' };
			const error = new Error('failed', { cause });
			expect(GetErrorMessage(error, { jsonStringifyObjects: true })).toBe(`failed (caused by: ${JSON.stringify(cause)})`);
		});

		it('does not append anything when the Error has no cause (regression guard, byte-identical to pre-cause-surfacing behavior)', () => {
			const error = new Error('test message');
			expect(GetErrorMessage(error)).toBe('test message');
		});

		it('does not append anything when cause is explicitly undefined', () => {
			const error = new Error('test message', { cause: undefined });
			expect(GetErrorMessage(error)).toBe('test message');
		});

		it('does not append anything when cause is null', () => {
			const error = new Error('test message', { cause: null });
			expect(GetErrorMessage(error)).toBe('test message');
		});

		it('does not append anything when cause is an empty string', () => {
			const error = new Error('test message', { cause: '' });
			expect(GetErrorMessage(error)).toBe('test message');
		});

		it('does not append anything when cause is an Error with an empty message', () => {
			const error = new Error('test message', { cause: new Error('') });
			expect(GetErrorMessage(error)).toBe('test message');
		});
	});
});

describe('GetErrorStack', () => {
	it('returns a stack string for a real Error instance', () => {
		const error = new Error('test error');
		const stack = GetErrorStack(error);
		expect(stack).toBeDefined();
		expect(stack).toContain('Error');
	});

	it('returns undefined for a plain string input', () => {
		expect(GetErrorStack('plain string')).toBeUndefined();
	});

	it('returns undefined for null input', () => {
		expect(GetErrorStack(null)).toBeUndefined();
	});

	it('returns undefined for undefined input', () => {
		expect(GetErrorStack(undefined)).toBeUndefined();
	});

	it('returns undefined for a plain object (not an Error)', () => {
		const plainObject = { key: 'value' };
		expect(GetErrorStack(plainObject)).toBeUndefined();
	});
});

describe('ToError', () => {
	it('returns the same instance when the value is already an Error', () => {
		const error = new Error('test message');
		expect(ToError(error)).toBe(error);
	});

	it('returns the same instance for an Error subclass', () => {
		class CustomError extends Error {}
		const error = new CustomError('custom message');
		expect(ToError(error)).toBe(error);
	});

	it('wraps a plain string in a new Error', () => {
		const result = ToError('plain string error');
		expect(result).toBeInstanceOf(Error);
		expect(result.message).toBe('plain string error');
	});

	it('wraps a number in a new Error', () => {
		const result = ToError(42);
		expect(result).toBeInstanceOf(Error);
		expect(result.message).toBe('42');
	});

	it('wraps null in a new Error', () => {
		const result = ToError(null);
		expect(result).toBeInstanceOf(Error);
		expect(result.message).toBe('null');
	});

	it('wraps undefined in a new Error', () => {
		const result = ToError(undefined);
		expect(result).toBeInstanceOf(Error);
		expect(result.message).toBe('undefined');
	});

	it('wraps a plain object in a new Error', () => {
		const result = ToError({ key: 'value' });
		expect(result).toBeInstanceOf(Error);
		expect(result.message).toBe('[object Object]');
	});
});

describe('IsErrnoException', () => {
	it('returns true for an Error carrying a code property', () => {
		const error = Object.assign(new Error('ENOENT: no such file'), { code: 'ENOENT' });
		expect(IsErrnoException(error)).toBe(true);
	});

	it('returns false for a plain Error without a code property', () => {
		expect(IsErrnoException(new Error('plain error'))).toBe(false);
	});

	it('returns false for a non-Error value', () => {
		expect(IsErrnoException('plain string')).toBe(false);
		expect(IsErrnoException({ code: 'ENOENT' })).toBe(false);
		expect(IsErrnoException(null)).toBe(false);
		expect(IsErrnoException(undefined)).toBe(false);
	});
});
