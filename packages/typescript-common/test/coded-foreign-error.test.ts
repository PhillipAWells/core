import type { ICodedErrorOptions } from '../src/index.js';
import type { ICodedForeignErrorClass } from '../src/index.js';

import { describe, expect, it } from 'vitest';

import { BaseError } from '../src/index.js';
import { CreateCodedForeignErrorClass } from '../src/index.js';

/** A foreign (non-BaseError) base modelled on NestJS's `HttpException`: `(response, status, options)`. */
class ForeignHttpError extends Error {
	public readonly response: Record<string, unknown>;
	public readonly status: number;

	constructor(response: Record<string, unknown>, status: number, options?: { cause?: unknown }) {
		super(String(response['message']), options);
		this.response = response;
		this.status = status;
		this.name = this.constructor.name;
	}

	public getStatus(): number {
		return this.status;
	}
}

/** An abstract foreign base, to prove `abstract` bases are accepted. */
abstract class AbstractForeignError extends Error {
	public abstract readonly kind: string;
}

const CODES = { CACHE_ERROR: 'FOREIGN_CACHE_ERROR', OTHER: 'FOREIGN_OTHER' } as const;

class CacheError extends CreateCodedForeignErrorClass(ForeignHttpError, CODES, (message, options) => [
	{ message, error: 'CacheError' },
	500,
	{ cause: options.cause },
]) {}

describe('CreateCodedForeignErrorClass', () => {
	describe('static Code enum', () => {
		it('exposes a frozen static Code enum matching the provided codes', () => {
			expect(CacheError.Code).toEqual({ CACHE_ERROR: 'FOREIGN_CACHE_ERROR', OTHER: 'FOREIGN_OTHER' });
			expect(Object.isFrozen(CacheError.Code)).toBe(true);
		});

		it('supports independent code enums across different classes', () => {
			class OtherError extends CreateCodedForeignErrorClass(ForeignHttpError, { X: 'X' } as const, (message) => [{ message }, 400]) {}

			expect(OtherError.Code).toEqual({ X: 'X' });
			expect(CacheError.Code).not.toBe(OtherError.Code);
		});
	});

	describe('code resolution', () => {
		it('defaults to the first entry of codes when no code and no defaultCode are supplied', () => {
			const err = new CacheError('cache unavailable');

			expect(err.Code).toBe('FOREIGN_CACHE_ERROR');
			expect(err.code).toBe('FOREIGN_CACHE_ERROR');
		});

		it('honours an explicit defaultCode', () => {
			class DefaultedError extends CreateCodedForeignErrorClass(ForeignHttpError, CODES, (message) => [{ message }, 500], CODES.OTHER) {}

			expect(new DefaultedError('boom').Code).toBe('FOREIGN_OTHER');
		});

		it('falls back to an empty string when codes is empty and no defaultCode is supplied', () => {
			class EmptyError extends CreateCodedForeignErrorClass(ForeignHttpError, {} as const, (message) => [{ message }, 500]) {}

			expect(new EmptyError('boom').Code).toBe('');
		});

		it('uses options.code over the default when supplied', () => {
			const err = new CacheError('failed', { code: 'CUSTOM' });

			expect(err.Code).toBe('CUSTOM');
			expect(err.code).toBe('CUSTOM');
		});

		it('exposes a PascalCase Code getter and a lowercase own-property with the same value', () => {
			const err = new CacheError('failed', { code: CacheError.Code.OTHER });

			expect(err.Code).toBe(err.code);
			expect(Object.prototype.hasOwnProperty.call(err, 'code')).toBe(true);
			expect(Object.prototype.hasOwnProperty.call(err, 'Code')).toBe(false);
		});

		it('passes the resolved code as the builder third argument', () => {
			const seen: string[] = [];
			class SpyError extends CreateCodedForeignErrorClass(ForeignHttpError, CODES, (message, _options, code) => {
				seen.push(code);
				return [{ message }, 500];
			}) {}

			new SpyError('a');
			new SpyError('b', { code: 'CUSTOM' });

			expect(seen).toEqual(['FOREIGN_CACHE_ERROR', 'CUSTOM']);
		});
	});

	describe('prototype chain and name', () => {
		it('is instanceof the coded class, the foreign base and Error, but not BaseError', () => {
			const err = new CacheError('boom');

			expect(err).toBeInstanceOf(CacheError);
			expect(err).toBeInstanceOf(ForeignHttpError);
			expect(err).toBeInstanceOf(Error);
			expect(err).not.toBeInstanceOf(BaseError);
		});

		it('sets name to the concrete subclass constructor name', () => {
			expect(new CacheError('boom').name).toBe('CacheError');
		});

		it('sets name to the subclass name even when the foreign base is a plain Error', () => {
			class PlainCodedError extends CreateCodedForeignErrorClass(Error, { PLAIN: 'PLAIN' } as const, (message, options) => [
				message,
				{ cause: options.cause },
			]) {}

			const err = new PlainCodedError('plain');

			expect(err.name).toBe('PlainCodedError');
			expect(err).toBeInstanceOf(Error);
			expect(err.Code).toBe('PLAIN');
		});

		it('keeps instanceof correct for a further subclass of the coded class', () => {
			class SpecificCacheError extends CacheError {}

			const err = new SpecificCacheError('boom');

			expect(err).toBeInstanceOf(SpecificCacheError);
			expect(err).toBeInstanceOf(CacheError);
			expect(err).toBeInstanceOf(ForeignHttpError);
			expect(err.name).toBe('SpecificCacheError');
			expect(SpecificCacheError.Code).toBe(CacheError.Code);
		});

		it('accepts an abstract foreign base', () => {
			class ConcreteError extends CreateCodedForeignErrorClass(AbstractForeignError, { CONCRETE: 'CONCRETE' } as const, (message) => [
				message,
			]) {
				public readonly kind = 'concrete';
			}

			const err = new ConcreteError('abstract base');

			expect(err).toBeInstanceOf(AbstractForeignError);
			expect(err.kind).toBe('concrete');
			expect(err.message).toBe('abstract base');
		});
	});

	describe('foreign base behaviour is preserved', () => {
		it('forwards the built base arguments (message, status, response)', () => {
			const err = new CacheError('cache unavailable');

			expect(err.message).toBe('cache unavailable');
			expect(err.getStatus()).toBe(500);
			expect(err.response).toEqual({ message: 'cache unavailable', error: 'CacheError' });
		});

		it('forwards cause through the builder', () => {
			const cause = new Error('redis down');
			const err = new CacheError('failed', { cause });

			expect(err.cause).toBe(cause);
		});

		it('leaves cause undefined when none is supplied', () => {
			expect(new CacheError('failed').cause).toBeUndefined();
		});

		it('treats an omitted options argument as an empty options object', () => {
			let received: ICodedErrorOptions | undefined;
			class CaptureError extends CreateCodedForeignErrorClass(ForeignHttpError, CODES, (message, options) => {
				received = options;
				return [{ message }, 500];
			}) {}

			new CaptureError('boom');

			expect(received).toEqual({});
		});

		it('passes extra option fields through to the builder', () => {
			interface IDetailedOptions extends ICodedErrorOptions {
				readonly details?: Record<string, unknown>;
			}

			class DetailedError extends CreateCodedForeignErrorClass(
				ForeignHttpError,
				{ DETAILED: 'DETAILED' } as const,
				(message, options: IDetailedOptions) => [{ message, details: options.details }, 400, { cause: options.cause }],
			) {}

			const err = new DetailedError('invalid', { details: { field: 'exposes' } });

			expect(err.response).toEqual({ message: 'invalid', details: { field: 'exposes' } });
			expect(err.getStatus()).toBe(400);
		});
	});

	describe('explicit return-type annotation', () => {
		it('is nameable through ICodedForeignErrorClass', () => {
			const Annotated: ICodedForeignErrorClass<typeof CODES, ForeignHttpError> = CreateCodedForeignErrorClass(
				ForeignHttpError,
				CODES,
				(message) => [{ message }, 500],
			);
			class AnnotatedError extends Annotated {}

			const err = new AnnotatedError('annotated');

			expect(err).toBeInstanceOf(ForeignHttpError);
			expect(err.Code).toBe('FOREIGN_CACHE_ERROR');
			expect(AnnotatedError.Code.OTHER).toBe('FOREIGN_OTHER');
		});
	});
});
