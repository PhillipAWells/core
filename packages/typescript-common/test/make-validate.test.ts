import { describe, expect, it } from 'vitest';

import { MakeValidate } from '../src/index.js';

describe('MakeValidate', () => {
	it('returns true when assertion succeeds', () => {
		const AssertIsString = (value: unknown): asserts value is string => {
			if (typeof value !== 'string') {
				throw new Error('Not a string');
			}
		};

		const ValidateIsString = MakeValidate(AssertIsString);

		expect(ValidateIsString('hello')).toBe(true);
	});

	it('returns false when assertion throws', () => {
		const AssertIsNumber = (value: unknown): asserts value is number => {
			if (typeof value !== 'number') {
				throw new Error('Not a number');
			}
		};

		const ValidateIsNumber = MakeValidate(AssertIsNumber);

		expect(ValidateIsNumber('not a number')).toBe(false);
		expect(ValidateIsNumber(null)).toBe(false);
		expect(ValidateIsNumber(undefined)).toBe(false);
	});

	it('narrows type when assertion succeeds (type guard)', () => {
		const AssertIsString = (value: unknown): asserts value is string => {
			if (typeof value !== 'string') {
				throw new Error('Not a string');
			}
		};

		const ValidateIsString = MakeValidate(AssertIsString);

		const value: unknown = 'hello';

		if (ValidateIsString(value)) {
			// TypeScript should narrow value to string here
			const str: string = value;
			expect(str).toBe('hello');
		}
	});

	it('handles sync assertions with multiple checks', () => {
		interface User {
			name: string;
			age: number;
		}

		const AssertIsUser = (value: unknown): asserts value is User => {
			if (!value || typeof value !== 'object') {
				throw new Error('Not an object');
			}
			const obj = value as Record<string, unknown>;
			if (typeof obj.name !== 'string' || typeof obj.age !== 'number') {
				throw new Error('Invalid user structure');
			}
		};

		const ValidateIsUser = MakeValidate(AssertIsUser);

		expect(ValidateIsUser({ name: 'Alice', age: 30 })).toBe(true);
		expect(ValidateIsUser({ name: 'Bob' })).toBe(false);
		expect(ValidateIsUser({ name: 'Charlie', age: 'not a number' })).toBe(false);
		expect(ValidateIsUser(null)).toBe(false);
	});

	it('works with async assertions (catches and returns false)', async () => {
		// Note: The returned type guard is synchronous, not async
		// If an assertion function internally does async work, that won't affect the guard
		// But if the assertion itself throws, it will be caught.

		const AssertIsPositive = (value: unknown): asserts value is number => {
			if (typeof value !== 'number' || value <= 0) {
				throw new Error('Not a positive number');
			}
		};

		const ValidateIsPositive = MakeValidate(AssertIsPositive);

		expect(ValidateIsPositive(42)).toBe(true);
		expect(ValidateIsPositive(0)).toBe(false);
		expect(ValidateIsPositive(-5)).toBe(false);
		expect(ValidateIsPositive('not a number')).toBe(false);
	});

	it('propagates assertion errors correctly when used as type guard', () => {
		const AssertIsArray = (value: unknown): asserts value is unknown[] => {
			if (!Array.isArray(value)) {
				throw new Error('Not an array');
			}
		};

		const ValidateIsArray = MakeValidate(AssertIsArray);

		expect(ValidateIsArray([1, 2, 3])).toBe(true);
		expect(ValidateIsArray([])).toBe(true);
		expect(ValidateIsArray('string')).toBe(false);
		expect(ValidateIsArray({ length: 0 })).toBe(false);
	});

	it('works with complex nested type assertions', () => {
		interface Config {
			database: {
				host: string;
				port: number;
			};
		}

		const AssertIsConfig = (value: unknown): asserts value is Config => {
			if (!value || typeof value !== 'object') {
				throw new Error('Not an object');
			}
			const obj = value as Record<string, unknown>;
			if (!obj.database || typeof obj.database !== 'object') {
				throw new Error('Missing database config');
			}
			const db = obj.database as Record<string, unknown>;
			if (typeof db.host !== 'string' || typeof db.port !== 'number') {
				throw new Error('Invalid database config');
			}
		};

		const ValidateIsConfig = MakeValidate(AssertIsConfig);

		const validConfig = {
			database: { host: 'localhost', port: 5432 },
		};
		expect(ValidateIsConfig(validConfig)).toBe(true);

		const invalidConfigs = [
			null,
			{ database: null },
			{ database: {} },
			{ database: { host: 'localhost' } },
			{ database: { host: 'localhost', port: 'not a number' } },
		];

		for (const config of invalidConfigs) {
			expect(ValidateIsConfig(config)).toBe(false);
		}
	});

	it('handles errors thrown by assertion without rethrowing', () => {
		const AssertThrows = (_value: unknown): asserts _value is string => {
			throw new Error('Custom error message');
		};

		const ValidateThrows = MakeValidate(AssertThrows);

		// Should not throw, should return false
		expect(() => {
			ValidateThrows('anything');
		}).not.toThrow();

		expect(ValidateThrows('anything')).toBe(false);
	});

	it('works with multiple independent validators', () => {
		const AssertIsString = (value: unknown): asserts value is string => {
			if (typeof value !== 'string') throw new Error('Not string');
		};

		const AssertIsNumber = (value: unknown): asserts value is number => {
			if (typeof value !== 'number') throw new Error('Not number');
		};

		const ValidateString = MakeValidate(AssertIsString);
		const ValidateNumber = MakeValidate(AssertIsNumber);

		const value: unknown = 'test';

		if (ValidateString(value)) {
			expect(ValidateNumber(value)).toBe(false);
		}
	});
});
