import { describe, it, expect } from 'vitest';

import { BaseError, CreateCodedErrorClass } from '../src/index.js';
import { ClassifyNativeError } from '../src/index.js';

describe('ClassifyNativeError', () => {
	type ErrorCode = 'ENOENT' | 'EACCES' | 'UNKNOWN';

	const createTestError = (message: string, code: ErrorCode, options?: { cause?: unknown }): BaseError => {
		const cause = options?.cause instanceof Error ? options.cause : undefined;
		return new BaseError(message, { code, cause });
	};

	it('should match and classify an error using a test predicate', () => {
		const err = Object.assign(new Error('File not found'), { code: 'ENOENT' });
		const mappings = [
			{
				test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'ENOENT',
				code: 'ENOENT' as const,
			},
		];

		const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

		expect(result).toBeInstanceOf(BaseError);
		expect(result.message).toBe('File not found');
		expect(result.Code).toBe('ENOENT');
		expect(result.Cause).toBe(err);
	});

	it('should fall through to defaultCode when no mapping matches', () => {
		const err = Object.assign(new Error('Unknown error'), { code: 'ESOMETHING' });
		const mappings = [
			{
				test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'ENOENT',
				code: 'ENOENT' as const,
			},
			{
				test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'EACCES',
				code: 'EACCES' as const,
			},
		];

		const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

		expect(result).toBeInstanceOf(BaseError);
		expect(result.message).toBe('Unknown error');
		expect(result.Code).toBe('UNKNOWN');
		expect(result.Cause).toBe(err);
	});

	it('should match only the first applicable mapping when multiple could apply', () => {
		const err = Object.assign(new Error('Access denied'), { code: 'EACCES' });
		const mappings = [
			{
				test: (_e: unknown) => true, // matches everything
				code: 'UNKNOWN' as const,
			},
			{
				test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'EACCES',
				code: 'EACCES' as const,
			},
		];

		const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

		expect(result.Code).toBe('UNKNOWN'); // first mapping matched
	});

	it('should match a later mapping when earlier ones do not match', () => {
		const err = Object.assign(new Error('Access denied'), { code: 'EACCES' });
		const mappings = [
			{
				test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'ENOENT',
				code: 'ENOENT' as const,
			},
			{
				test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'EACCES',
				code: 'EACCES' as const,
			},
		];

		const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

		expect(result.Code).toBe('EACCES');
		expect(result.Cause).toBe(err);
	});

	it('should handle non-Error values and preserve them as cause when passed to factory', () => {
		const mappings = [
			{
				test: (e: unknown) => typeof e === 'string',
				code: 'ENOENT' as const,
			},
		];

		const result = ClassifyNativeError('just a string', mappings, createTestError, 'UNKNOWN') as BaseError;

		expect(result.message).toBe('just a string');
		expect(result.Code).toBe('ENOENT');
		expect(result.Cause).toBeUndefined(); // non-Error values don't become causes
	});

	it('should work with CreateCodedErrorClass-derived error classes', () => {
		const FileError = CreateCodedErrorClass({
			NOT_FOUND: 'NOT_FOUND',
			PERMISSION_DENIED: 'PERMISSION_DENIED',
			UNKNOWN: 'UNKNOWN',
		} as const);

		const nativeErr = Object.assign(new Error('No such file'), { code: 'ENOENT' });
		const mappings = [
			{
				test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'ENOENT',
				code: FileError.Code.NOT_FOUND,
			},
			{
				test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'EACCES',
				code: FileError.Code.PERMISSION_DENIED,
			},
		];

		const result = ClassifyNativeError(
			nativeErr,
			mappings,
			(msg, code, opts) => {
				const cause = opts?.cause instanceof Error ? opts.cause : undefined;
				return new FileError(msg, { code, cause });
			},
			FileError.Code.UNKNOWN,
		) as BaseError;

		expect(result).toBeInstanceOf(FileError);
		expect(result.Code).toBe('NOT_FOUND');
		expect(result.Cause).toBe(nativeErr);
	});

	it('should handle empty mappings array and fall through to default', () => {
		const err = new Error('Some error');
		const mappings: Array<{ test: (e: unknown) => boolean; code: ErrorCode }> = [];

		const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

		expect(result.Code).toBe('UNKNOWN');
		expect(result.Cause).toBe(err);
	});

	describe('per-mapping message override', () => {
		it('uses a fixed string message override instead of GetErrorMessage(err)', () => {
			const err = Object.assign(new Error('raw message'), { code: 'ENOENT' });
			const mappings = [
				{
					test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'ENOENT',
					code: 'ENOENT' as const,
					message: 'custom fixed message',
				},
			];

			const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

			expect(result.message).toBe('custom fixed message');
			expect(result.Code).toBe('ENOENT');
			expect(result.Cause).toBe(err);
		});

		it('uses a function message override, given the original error, with access to outer context', () => {
			const targetPath = 'src/schema.graphql';
			const err = Object.assign(new Error('raw message'), { code: 'PATH_NOT_CONTAINED' });
			const mappings = [
				{
					test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'PATH_NOT_CONTAINED',
					code: 'ENOENT' as const,
					message: (e: unknown) => `Path escapes workspace root: ${targetPath} (raw: ${(e as Error).message})`,
				},
			];

			const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

			expect(result.message).toBe(`Path escapes workspace root: ${targetPath} (raw: raw message)`);
		});

		it('falls back to GetErrorMessage(err) when no message override is supplied for the matched mapping', () => {
			const err = Object.assign(new Error('default derived message'), { code: 'ENOENT' });
			const mappings = [
				{
					test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'ENOENT',
					code: 'ENOENT' as const,
				},
			];

			const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

			expect(result.message).toBe('default derived message');
		});

		it('does not apply a message override from a non-matching mapping', () => {
			const err = Object.assign(new Error('actual message'), { code: 'EACCES' });
			const mappings = [
				{
					test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'ENOENT',
					code: 'ENOENT' as const,
					message: 'should not be used',
				},
				{
					test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'EACCES',
					code: 'EACCES' as const,
				},
			];

			const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;

			expect(result.message).toBe('actual message');
			expect(result.Code).toBe('EACCES');
		});
	});

	describe('rethrow-passthrough mapping mode', () => {
		it('rethrows the original error unmodified when the matched mapping sets rethrow: true', () => {
			const err = Object.assign(new Error('unhandled native error'), { code: 'EBUSY' });
			const mappings = [
				{
					test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'ENOENT',
					code: 'ENOENT' as const,
				},
				{
					test: () => true,
					code: 'UNKNOWN' as const,
					rethrow: true,
				},
			];

			expect(() => ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN')).toThrow(err);
			try {
				ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN');
				expect.unreachable('should have thrown');
			} catch (thrown) {
				expect(thrown).toBe(err);
			}
		});

		it('does not call factory when a rethrow mapping matches', () => {
			const err = new Error('boom');
			let factoryCalled = false;
			const mappings = [{ test: () => true, code: 'UNKNOWN' as const, rethrow: true }];

			expect(() =>
				ClassifyNativeError(
					err,
					mappings,
					() => {
						factoryCalled = true;
						return new BaseError('should not be constructed');
					},
					'UNKNOWN',
				),
			).toThrow(err);
			expect(factoryCalled).toBe(false);
		});

		it('rethrows a non-Error value as-is when matched', () => {
			const err = 'a plain string error';
			const mappings = [{ test: (e: unknown) => typeof e === 'string', code: 'UNKNOWN' as const, rethrow: true }];

			try {
				ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN');
				expect.unreachable('should have thrown');
			} catch (thrown) {
				expect(thrown).toBe(err);
			}
		});

		it('only rethrows when the rethrow mapping is the one that matches, not earlier ones', () => {
			const err = Object.assign(new Error('access denied'), { code: 'EACCES' });
			const mappings = [
				{
					test: (e: unknown) => 'code' in Object(e) && (Object(e) as Record<string, unknown>).code === 'EACCES',
					code: 'EACCES' as const,
				},
				{
					test: () => true,
					code: 'UNKNOWN' as const,
					rethrow: true,
				},
			];

			const result = ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN') as BaseError;
			expect(result.Code).toBe('EACCES');
		});

		it('ignores code/message on a rethrow mapping', () => {
			const err = new Error('boom');
			const mappings = [{ test: () => true, code: 'ENOENT' as const, message: 'ignored', rethrow: true }];

			try {
				ClassifyNativeError(err, mappings, createTestError, 'UNKNOWN');
				expect.unreachable('should have thrown');
			} catch (thrown) {
				expect(thrown).toBe(err);
			}
		});
	});
});
