import { describe, it, expect } from 'vitest';

import { BaseError, ValidateErrorMetadata, CreateCodedErrorClass } from '../src/index.js';

describe('BaseError', () => {
	describe('constructor — no metadata', () => {
		it('sets message correctly', () => {
			const err = new BaseError('test message');
			expect(err.message).toBe('test message');
		});

		it('Code is undefined', () => {
			const err = new BaseError('test message');
			expect(err.Code).toBeUndefined();
		});

		it('Cause is undefined', () => {
			const err = new BaseError('test message');
			expect(err.Cause).toBeUndefined();
		});

		it('Metadata is empty object', () => {
			const err = new BaseError('test message');
			expect(err.Metadata).toEqual({});
		});
	});

	describe('constructor — with code', () => {
		it('Code returns the provided code string', () => {
			const err = new BaseError('test message', { code: 'TEST_CODE' });
			expect(err.Code).toBe('TEST_CODE');
		});

		it('Cause is undefined', () => {
			const err = new BaseError('test message', { code: 'TEST_CODE' });
			expect(err.Cause).toBeUndefined();
		});

		it('Metadata contains the code', () => {
			const err = new BaseError('test message', { code: 'TEST_CODE' });
			expect(err.Metadata).toEqual({ code: 'TEST_CODE' });
		});
	});

	describe('constructor — with cause', () => {
		it('Cause returns the Error instance', () => {
			const cause = new Error('root cause');
			const err = new BaseError('wrapper message', { cause });
			expect(err.Cause).toBe(cause);
		});

		it('Metadata contains the cause', () => {
			const cause = new Error('root cause');
			const err = new BaseError('wrapper message', { cause });
			expect(err.Metadata).toEqual({ cause });
		});
	});

	describe('constructor — with code and cause', () => {
		it('Code returns the code', () => {
			const cause = new Error('root cause');
			const err = new BaseError('wrapper message', { code: 'WRAPPED_ERROR', cause });
			expect(err.Code).toBe('WRAPPED_ERROR');
		});

		it('Cause returns the Error instance', () => {
			const cause = new Error('root cause');
			const err = new BaseError('wrapper message', { code: 'WRAPPED_ERROR', cause });
			expect(err.Cause).toBe(cause);
		});

		it('Metadata contains both code and cause', () => {
			const cause = new Error('root cause');
			const err = new BaseError('wrapper message', { code: 'WRAPPED_ERROR', cause });
			expect(err.Metadata).toEqual({ code: 'WRAPPED_ERROR', cause });
		});
	});

	describe('prototype chain', () => {
		it('is instanceof BaseError', () => {
			const err = new BaseError('test message');
			expect(err).toBeInstanceOf(BaseError);
		});

		it('is instanceof Error', () => {
			const err = new BaseError('test message');
			expect(err).toBeInstanceOf(Error);
		});
	});

	describe('name', () => {
		it('error.name is "BaseError"', () => {
			const err = new BaseError('test message');
			expect(err.name).toBe('BaseError');
		});
	});

	describe('subclass', () => {
		class TestError extends BaseError {
			constructor(message: string) {
				super(message, { code: 'TEST_ERROR' });
			}
		}

		it('is instanceof TestError', () => {
			const err = new TestError('test message');
			expect(err).toBeInstanceOf(TestError);
		});

		it('is instanceof BaseError', () => {
			const err = new TestError('test message');
			expect(err).toBeInstanceOf(BaseError);
		});

		it('is instanceof Error', () => {
			const err = new TestError('test message');
			expect(err).toBeInstanceOf(Error);
		});

		it('Code returns the subclass code', () => {
			const err = new TestError('test message');
			expect(err.Code).toBe('TEST_ERROR');
		});

		it('name is "TestError"', () => {
			const err = new TestError('test message');
			expect(err.name).toBe('TestError');
		});
	});

	describe('subclass with cause', () => {
		class CauseError extends BaseError {
			constructor(message: string, cause: Error) {
				super(message, { cause });
			}
		}

		it('Cause returns the Error instance', () => {
			const cause = new Error('original error');
			const err = new CauseError('wrapped message', cause);
			expect(err.Cause).toBe(cause);
		});

		it('is instanceof CauseError', () => {
			const cause = new Error('original error');
			const err = new CauseError('wrapped message', cause);
			expect(err).toBeInstanceOf(CauseError);
		});

		it('name is "CauseError"', () => {
			const cause = new Error('original error');
			const err = new CauseError('wrapped message', cause);
			expect(err.name).toBe('CauseError');
		});
	});

	describe('invalid cause — Zod validation boundary', () => {
		it('throws when cause is not an Error instance', () => {
			expect(() => new BaseError('msg', { cause: 'not-an-error' as unknown as Error })).toThrow();
		});
	});
});

describe('ValidateErrorMetadata', () => {
	it('returns true for valid metadata', () => {
		const metadata = { code: 'TEST_CODE' };
		expect(ValidateErrorMetadata(metadata)).toBe(true);
	});

	it('returns true for empty metadata', () => {
		expect(ValidateErrorMetadata({})).toBe(true);
	});

	it('returns true for metadata with cause', () => {
		const cause = new Error('root cause');
		const metadata = { code: 'TEST_CODE', cause };
		expect(ValidateErrorMetadata(metadata)).toBe(true);
	});

	it('returns false for invalid metadata type', () => {
		expect(ValidateErrorMetadata('not-metadata')).toBe(false);
	});

	it('returns false for metadata with invalid cause (not an Error)', () => {
		const metadata = { cause: 'not-an-error' } as unknown;
		expect(ValidateErrorMetadata(metadata)).toBe(false);
	});
});

describe('CreateCodedErrorClass', () => {
	class FooError extends CreateCodedErrorClass({ NOT_FOUND: 'NOT_FOUND', INVALID: 'INVALID' } as const) {}

	it('exposes a frozen static Code enum matching the provided codes', () => {
		expect(FooError.Code).toEqual({ NOT_FOUND: 'NOT_FOUND', INVALID: 'INVALID' });
		expect(Object.isFrozen(FooError.Code)).toBe(true);
	});

	it('defaults Code to the first entry when no code option is supplied', () => {
		const err = new FooError('Widget not found');
		expect(err.Code).toBe('NOT_FOUND');
	});

	it('uses the supplied code when provided', () => {
		const err = new FooError('Widget invalid', { code: FooError.Code.INVALID });
		expect(err.Code).toBe('INVALID');
	});

	it('forwards cause to BaseError', () => {
		const cause = new Error('root cause');
		const err = new FooError('Widget invalid', { code: FooError.Code.INVALID, cause });
		expect(err.Cause).toBe(cause);
	});

	it('is instanceof BaseError and Error', () => {
		const err = new FooError('test message');
		expect(err).toBeInstanceOf(BaseError);
		expect(err).toBeInstanceOf(Error);
		expect(err).toBeInstanceOf(FooError);
	});

	it('sets error.name to the subclass constructor name', () => {
		const err = new FooError('test message');
		expect(err.name).toBe('FooError');
	});

	it('sets error.message correctly', () => {
		const err = new FooError('Widget not found');
		expect(err.message).toBe('Widget not found');
	});

	it('supports independent code enums across different classes', () => {
		class BarError extends CreateCodedErrorClass({ TIMEOUT: 'TIMEOUT' } as const) {}
		const err = new BarError('timed out');
		expect(err.Code).toBe('TIMEOUT');
		expect(BarError.Code).toEqual({ TIMEOUT: 'TIMEOUT' });
	});

	describe('lowercase `code` own-property', () => {
		it('exposes code as a lowercase own-property matching the Code getter', () => {
			const err = new FooError('Widget invalid', { code: FooError.Code.INVALID });
			expect(err.code).toBe('INVALID');
			expect(err.code).toBe(err.Code);
		});

		it('is a genuine own-property, not inherited', () => {
			const err = new FooError('Widget not found');
			expect(Object.prototype.hasOwnProperty.call(err, 'code')).toBe(true);
		});

		it('defaults code to the first entry when no code option is supplied', () => {
			const err = new FooError('Widget not found');
			expect(err.code).toBe('NOT_FOUND');
		});
	});

	describe('baseClass option', () => {
		abstract class DomainError extends BaseError {
			public static readonly DOMAIN_MARKER = true;
		}

		it('extends the supplied baseClass instead of BaseError directly', () => {
			class WidgetError extends CreateCodedErrorClass({ NOT_FOUND: 'NOT_FOUND' } as const, undefined, { baseClass: DomainError }) {}

			const err = new WidgetError('Widget not found');
			expect(err).toBeInstanceOf(WidgetError);
			expect(err).toBeInstanceOf(DomainError);
			expect(err).toBeInstanceOf(BaseError);
			expect(err).toBeInstanceOf(Error);
		});

		it('still applies defaultCode and the frozen static Code map with a custom baseClass', () => {
			class WidgetError extends CreateCodedErrorClass({ NOT_FOUND: 'NOT_FOUND', INVALID: 'INVALID' } as const, 'INVALID', {
				baseClass: DomainError,
			}) {}

			const err = new WidgetError('bad widget');
			expect(err.Code).toBe('INVALID');
			expect(err.code).toBe('INVALID');
			expect(Object.isFrozen(WidgetError.Code)).toBe(true);
		});

		it('still forwards cause when a custom baseClass is used', () => {
			class WidgetError extends CreateCodedErrorClass({ NOT_FOUND: 'NOT_FOUND' } as const, undefined, { baseClass: DomainError }) {}

			const cause = new Error('root cause');
			const err = new WidgetError('bad widget', { cause });
			expect(err.Cause).toBe(cause);
		});

		it('supports extending a concrete (non-abstract) custom baseClass', () => {
			class ConcreteBase extends BaseError {
				public readonly marker = 'concrete';
			}

			class WidgetError extends CreateCodedErrorClass({ NOT_FOUND: 'NOT_FOUND' } as const, undefined, { baseClass: ConcreteBase }) {}

			const err = new WidgetError('bad widget');
			expect(err).toBeInstanceOf(ConcreteBase);
			expect(err.marker).toBe('concrete');
		});

		it('supports chaining CreateCodedErrorClass output as a base for a further level', () => {
			class LevelOneError extends CreateCodedErrorClass({ LEVEL_ONE: 'LEVEL_ONE' } as const) {}

			class LevelTwoError extends CreateCodedErrorClass({ LEVEL_TWO: 'LEVEL_TWO' } as const, undefined, { baseClass: LevelOneError }) {}

			const err = new LevelTwoError('nested');
			expect(err).toBeInstanceOf(LevelTwoError);
			expect(err).toBeInstanceOf(LevelOneError);
			expect(err).toBeInstanceOf(BaseError);
			expect(err.Code).toBe('LEVEL_TWO');
			expect(err.code).toBe('LEVEL_TWO');
		});

		it('defaults to BaseError when no options object is supplied at all', () => {
			class WidgetError extends CreateCodedErrorClass({ NOT_FOUND: 'NOT_FOUND' } as const) {}
			const err = new WidgetError('bad widget');
			expect(err).toBeInstanceOf(BaseError);
			expect(err.code).toBe('NOT_FOUND');
		});
	});
});
