import { describe, it, expect } from 'vitest';

import {
	IsPropertyKeySafe,
	IsPropertyPathSafe,
	SanitizePropertyKey,
	FilterDangerousKeys,
	CreateCircularReferenceDetector,
	IsInputSafe,
} from '../src/index.js';

describe('IsPropertyKeySafe', () => {
	describe('dangerous property names', () => {
		it('returns false for __proto__', () => {
			expect(IsPropertyKeySafe('__proto__')).toBe(false);
		});

		it('returns false for constructor', () => {
			expect(IsPropertyKeySafe('constructor')).toBe(false);
		});

		it('returns false for prototype', () => {
			expect(IsPropertyKeySafe('prototype')).toBe(false);
		});
	});

	describe('URL encoded patterns', () => {
		it('returns false for URL encoded .. (%2e%2e)', () => {
			expect(IsPropertyKeySafe('%2e%2e')).toBe(false);
		});

		it('returns false for URL encoded .. (%2E%2E) case insensitive', () => {
			expect(IsPropertyKeySafe('%2E%2E')).toBe(false);
		});

		it('returns false for double URL encoded .. (%252e%252e)', () => {
			expect(IsPropertyKeySafe('%252e%252e')).toBe(false);
		});

		it('returns false for double URL encoded .. (%252E%252E) case insensitive', () => {
			expect(IsPropertyKeySafe('%252E%252E')).toBe(false);
		});

		it('returns false for URL encoded null byte (%00)', () => {
			expect(IsPropertyKeySafe('%00')).toBe(false);
		});

		it('returns false for URL encoded null byte (%00) case insensitive', () => {
			expect(IsPropertyKeySafe('%00')).toBe(false);
		});
	});

	describe('null byte injection', () => {
		it('returns false for null byte character', () => {
			const keyWithNullByte = 'test' + String.fromCharCode(0) + 'value';
			expect(IsPropertyKeySafe(keyWithNullByte)).toBe(false);
		});

		it('returns false for null byte at start', () => {
			const key = String.fromCharCode(0) + 'test';
			expect(IsPropertyKeySafe(key)).toBe(false);
		});

		it('returns false for null byte at end', () => {
			const key = 'test' + String.fromCharCode(0);
			expect(IsPropertyKeySafe(key)).toBe(false);
		});
	});

	describe('Unicode BOM and invalid characters', () => {
		it('returns false for zero-width no-break space (U+FEFF)', () => {
			expect(IsPropertyKeySafe('﻿')).toBe(false);
		});

		it('returns false for reversed byte order mark (U+FFFE)', () => {
			expect(IsPropertyKeySafe('￾')).toBe(false);
		});

		it('returns false for replacement character (U+FFFF)', () => {
			expect(IsPropertyKeySafe('￿')).toBe(false);
		});

		it('returns false for key with BOM prefix', () => {
			expect(IsPropertyKeySafe('﻿' + 'normal-key')).toBe(false);
		});
	});

	describe('safe property names', () => {
		it('returns true for normal property name', () => {
			expect(IsPropertyKeySafe('name')).toBe(true);
		});

		it('returns true for camelCase property name', () => {
			expect(IsPropertyKeySafe('firstName')).toBe(true);
		});

		it('returns true for snake_case property name', () => {
			expect(IsPropertyKeySafe('first_name')).toBe(true);
		});

		it('returns true for kebab-case property name', () => {
			expect(IsPropertyKeySafe('first-name')).toBe(true);
		});

		it('returns true for property name with numbers', () => {
			expect(IsPropertyKeySafe('field123')).toBe(true);
		});

		it('returns true for single character property name', () => {
			expect(IsPropertyKeySafe('x')).toBe(true);
		});

		it('returns true for underscore-prefixed name (not __proto__)', () => {
			expect(IsPropertyKeySafe('_private')).toBe(true);
		});

		it('returns true for legitimate Object.prototype method names', () => {
			expect(IsPropertyKeySafe('toString')).toBe(true);
			expect(IsPropertyKeySafe('valueOf')).toBe(true);
			expect(IsPropertyKeySafe('hasOwnProperty')).toBe(true);
		});

		it('returns true for empty string', () => {
			expect(IsPropertyKeySafe('')).toBe(true);
		});

		it('returns true for property names with forward slashes (URLs, file paths)', () => {
			expect(IsPropertyKeySafe('http://example.com')).toBe(true);
			expect(IsPropertyKeySafe('file/path/to/resource')).toBe(true);
			expect(IsPropertyKeySafe('api/v1/endpoint')).toBe(true);
		});
	});

	describe('non-string input', () => {
		it('returns false for null', () => {
			expect(IsPropertyKeySafe(null as unknown as string)).toBe(false);
		});

		it('returns false for undefined', () => {
			expect(IsPropertyKeySafe(undefined as unknown as string)).toBe(false);
		});

		it('returns false for number', () => {
			expect(IsPropertyKeySafe(123 as unknown as string)).toBe(false);
		});

		it('returns false for object', () => {
			expect(IsPropertyKeySafe({} as unknown as string)).toBe(false);
		});

		it('returns false for array', () => {
			expect(IsPropertyKeySafe([] as unknown as string)).toBe(false);
		});
	});
});

describe('IsPropertyPathSafe', () => {
	describe('safe paths', () => {
		it('returns true for single segment path', () => {
			expect(IsPropertyPathSafe('name')).toBe(true);
		});

		it('returns true for dot-separated path', () => {
			expect(IsPropertyPathSafe('user.name')).toBe(true);
		});

		it('returns true for nested path with multiple levels', () => {
			expect(IsPropertyPathSafe('user.profile.name')).toBe(true);
		});

		it('returns true for path with underscores', () => {
			expect(IsPropertyPathSafe('user._id')).toBe(true);
		});

		it('returns true for path with numbers', () => {
			expect(IsPropertyPathSafe('user.age')).toBe(true);
		});
	});

	describe('invalid paths', () => {
		it('returns false for empty string', () => {
			expect(IsPropertyPathSafe('')).toBe(false);
		});

		it('returns false for path starting with dot', () => {
			expect(IsPropertyPathSafe('.name')).toBe(false);
		});

		it('returns false for path ending with dot', () => {
			expect(IsPropertyPathSafe('user.')).toBe(false);
		});

		it('returns false for path with consecutive dots', () => {
			expect(IsPropertyPathSafe('user..name')).toBe(false);
		});

		it('returns false for path with path traversal (..).', () => {
			expect(IsPropertyPathSafe('user..')).toBe(false);
		});

		it('returns false for null', () => {
			expect(IsPropertyPathSafe(null as unknown as string)).toBe(false);
		});

		it('returns false for undefined', () => {
			expect(IsPropertyPathSafe(undefined as unknown as string)).toBe(false);
		});
	});

	describe('dangerous segments in path', () => {
		it('returns false for path with __proto__', () => {
			expect(IsPropertyPathSafe('user.__proto__.name')).toBe(false);
		});

		it('returns false for path with constructor', () => {
			expect(IsPropertyPathSafe('user.constructor.prototype')).toBe(false);
		});

		it('returns false for path with URL encoded segment', () => {
			expect(IsPropertyPathSafe('user.%2e%2e')).toBe(false);
		});

		it('returns false for path with null byte in segment', () => {
			const pathWithNullByte = 'user.' + String.fromCharCode(0) + 'name';
			expect(IsPropertyPathSafe(pathWithNullByte)).toBe(false);
		});
	});
});

describe('SanitizePropertyKey', () => {
	it('returns sanitized key for safe input', () => {
		const key = '  normalKey  ';
		const result = SanitizePropertyKey(key);
		expect(result).toBe('normalKey');
	});

	it('returns undefined for dangerous key (__proto__)', () => {
		expect(SanitizePropertyKey('__proto__')).toBeUndefined();
	});

	it('returns undefined for dangerous key (constructor)', () => {
		expect(SanitizePropertyKey('constructor')).toBeUndefined();
	});

	it('returns undefined for dangerous key (prototype)', () => {
		expect(SanitizePropertyKey('prototype')).toBeUndefined();
	});

	it('returns undefined for URL encoded key', () => {
		expect(SanitizePropertyKey('%2e%2e')).toBeUndefined();
	});

	it('returns undefined for key with null byte', () => {
		const keyWithNullByte = 'test' + String.fromCharCode(0);
		expect(SanitizePropertyKey(keyWithNullByte)).toBeUndefined();
	});

	it('trims whitespace from safe keys', () => {
		expect(SanitizePropertyKey('  test  ')).toBe('test');
		expect(SanitizePropertyKey('\t\ntest\r\n')).toBe('test');
	});

	it('handles empty string', () => {
		const result = SanitizePropertyKey('');
		expect(result).toBe('');
	});
});

describe('FilterDangerousKeys', () => {
	it('filters out dangerous keys', () => {
		const obj = {
			name: 'test',
			__proto__: 'dangerous',
			age: 30,
		};
		const filtered = FilterDangerousKeys(obj);
		expect(filtered).toEqual({ name: 'test', age: 30 });
		expect(Object.prototype.hasOwnProperty.call(filtered, '__proto__')).toBe(false);
	});

	it('filters out constructor key', () => {
		const obj = {
			name: 'test',
			constructor: 'dangerous',
		};
		const filtered = FilterDangerousKeys(obj);
		expect(filtered).toEqual({ name: 'test' });
	});

	it('filters out prototype key', () => {
		const obj = {
			value: 1,
			prototype: 'dangerous',
		};
		const filtered = FilterDangerousKeys(obj);
		expect(filtered).toEqual({ value: 1 });
	});

	it('keeps all safe keys', () => {
		const obj = {
			name: 'John',
			age: 30,
			email: 'john@example.com',
			_private: 'hidden',
			toString: 'method',
		};
		const filtered = FilterDangerousKeys(obj);
		expect(filtered).toEqual(obj);
	});

	it('handles empty object', () => {
		const filtered = FilterDangerousKeys({});
		expect(filtered).toEqual({});
	});

	it('handles object with only dangerous keys', () => {
		const obj = {
			__proto__: 'x',
			constructor: 'y',
			prototype: 'z',
		};
		const filtered = FilterDangerousKeys(obj);
		expect(filtered).toEqual({});
	});

	it('ignores inherited properties', () => {
		const parent = { parentKey: 'value' };
		const obj = Object.create(parent);
		obj.ownKey = 'value';
		const filtered = FilterDangerousKeys(obj);
		expect(filtered).toEqual({ ownKey: 'value' });
		expect('parentKey' in filtered).toBe(false);
	});

	it('preserves property values of different types', () => {
		const obj = {
			string: 'text',
			number: 42,
			boolean: true,
			null: null as unknown,
			undefined: undefined,
			array: [1, 2, 3],
			object: { nested: 'value' },
		};
		const filtered = FilterDangerousKeys(obj);
		expect(filtered).toEqual(obj);
	});
});

describe('CreateCircularReferenceDetector', () => {
	it('creates detector with required methods', () => {
		const detector = CreateCircularReferenceDetector();
		expect(detector.markVisited).toBeDefined();
		expect(detector.isVisited).toBeDefined();
		expect(detector.clear).toBeDefined();
	});

	it('marks object as visited', () => {
		const detector = CreateCircularReferenceDetector();
		const obj = {};
		detector.markVisited(obj);
		expect(detector.isVisited(obj)).toBe(true);
	});

	it('detects visited object', () => {
		const detector = CreateCircularReferenceDetector();
		const obj = { name: 'test' };
		detector.markVisited(obj);
		expect(detector.isVisited(obj)).toBe(true);
	});

	it('returns false for unvisited object', () => {
		const detector = CreateCircularReferenceDetector();
		const obj = {};
		expect(detector.isVisited(obj)).toBe(false);
	});

	it('tracks multiple objects independently', () => {
		const detector = CreateCircularReferenceDetector();
		const obj1 = {};
		const obj2 = {};
		detector.markVisited(obj1);
		expect(detector.isVisited(obj1)).toBe(true);
		expect(detector.isVisited(obj2)).toBe(false);
		detector.markVisited(obj2);
		expect(detector.isVisited(obj2)).toBe(true);
	});

	it('clears all visited objects', () => {
		const detector = CreateCircularReferenceDetector();
		const obj1 = {};
		const obj2 = {};
		detector.markVisited(obj1);
		detector.markVisited(obj2);
		expect(detector.isVisited(obj1)).toBe(true);
		expect(detector.isVisited(obj2)).toBe(true);
		detector.clear();
		expect(detector.isVisited(obj1)).toBe(false);
		expect(detector.isVisited(obj2)).toBe(false);
	});

	it('works with arrays', () => {
		const detector = CreateCircularReferenceDetector();
		const arr = [1, 2, 3];
		detector.markVisited(arr);
		expect(detector.isVisited(arr)).toBe(true);
	});

	it('works with dates', () => {
		const detector = CreateCircularReferenceDetector();
		const date = new Date();
		detector.markVisited(date);
		expect(detector.isVisited(date)).toBe(true);
	});

	it('works with class instances', () => {
		const detector = CreateCircularReferenceDetector();
		class CustomClass {
			value = 42;
		}
		const instance = new CustomClass();
		detector.markVisited(instance);
		expect(detector.isVisited(instance)).toBe(true);
	});

	it('does not hold references after clear', () => {
		const detector = CreateCircularReferenceDetector();
		const obj = { name: 'test' };
		detector.markVisited(obj);
		detector.clear();
		// After clear, the detector should not prevent garbage collection
		// This is a property of WeakSet: it doesn't hold strong references
		expect(detector.isVisited(obj)).toBe(false);
	});

	it('handles repeated clear operations', () => {
		const detector = CreateCircularReferenceDetector();
		const obj = {};
		detector.markVisited(obj);
		detector.clear();
		expect(detector.isVisited(obj)).toBe(false);
		detector.clear();
		expect(detector.isVisited(obj)).toBe(false);
	});

	it('marks and detects circular reference pattern', () => {
		const detector = CreateCircularReferenceDetector();
		const obj: Record<string, unknown> = { name: 'root' };
		// Simulate circular reference
		detector.markVisited(obj);
		obj.self = obj;
		expect(detector.isVisited(obj)).toBe(true);
		// When traversing, we'd check this
		expect(detector.isVisited(obj.self as object)).toBe(true);
	});

	describe('unmarkVisited', () => {
		it('exposes unmarkVisited as a method', () => {
			const detector = CreateCircularReferenceDetector();
			expect(detector.unmarkVisited).toBeDefined();
		});

		it('removes a single object from the visited set', () => {
			const detector = CreateCircularReferenceDetector();
			const obj = {};
			detector.markVisited(obj);
			expect(detector.isVisited(obj)).toBe(true);
			detector.unmarkVisited(obj);
			expect(detector.isVisited(obj)).toBe(false);
		});

		it('does not affect other visited objects', () => {
			const detector = CreateCircularReferenceDetector();
			const obj1 = {};
			const obj2 = {};
			detector.markVisited(obj1);
			detector.markVisited(obj2);
			detector.unmarkVisited(obj1);
			expect(detector.isVisited(obj1)).toBe(false);
			expect(detector.isVisited(obj2)).toBe(true);
		});

		it('is a no-op when unmarking an object that was never marked', () => {
			const detector = CreateCircularReferenceDetector();
			const obj = {};
			expect(() => detector.unmarkVisited(obj)).not.toThrow();
			expect(detector.isVisited(obj)).toBe(false);
		});

		it('allows re-marking after unmarking', () => {
			const detector = CreateCircularReferenceDetector();
			const obj = {};
			detector.markVisited(obj);
			detector.unmarkVisited(obj);
			detector.markVisited(obj);
			expect(detector.isVisited(obj)).toBe(true);
		});

		it('supports path-based (DAG-safe) cycle tracking: a shared reference visited via two non-circular paths is not falsely flagged', () => {
			const detector = CreateCircularReferenceDetector();
			const shared = { id: 1 };
			const seenAsCircular: unknown[] = [];

			function traverse(obj: Record<string, unknown>): void {
				if (detector.isVisited(obj)) {
					seenAsCircular.push(obj);
					return;
				}
				detector.markVisited(obj);
				try {
					for (const key of Object.keys(obj)) {
						const value = obj[key];
						if (value !== null && typeof value === 'object') {
							traverse(value as Record<string, unknown>);
						}
					}
				} finally {
					detector.unmarkVisited(obj);
				}
			}

			// left and right both point at the same shared object (a DAG diamond), not a cycle.
			traverse({ left: shared, right: shared });

			expect(seenAsCircular).toHaveLength(0);
		});

		it('supports path-based cycle tracking: a genuine ancestor-of-itself cycle IS flagged', () => {
			const detector = CreateCircularReferenceDetector();
			const root: Record<string, unknown> = { name: 'root' };
			root.self = root;
			const seenAsCircular: unknown[] = [];

			function traverse(obj: Record<string, unknown>, depth: number): void {
				if (depth > 5) return; // safety bound in case detection fails
				if (detector.isVisited(obj)) {
					seenAsCircular.push(obj);
					return;
				}
				detector.markVisited(obj);
				try {
					for (const key of Object.keys(obj)) {
						const value = obj[key];
						if (value !== null && typeof value === 'object') {
							traverse(value as Record<string, unknown>, depth + 1);
						}
					}
				} finally {
					detector.unmarkVisited(obj);
				}
			}

			traverse(root, 0);

			expect(seenAsCircular).toHaveLength(1);
		});
	});
});

describe('IsInputSafe', () => {
	describe('valid inputs', () => {
		it('returns true for null', () => {
			expect(IsInputSafe(null)).toBe(true);
		});

		it('returns true for undefined', () => {
			expect(IsInputSafe(undefined)).toBe(true);
		});

		it('returns true for safe strings', () => {
			expect(IsInputSafe('normalString')).toBe(true);
			expect(IsInputSafe('user.name')).toBe(true);
			expect(IsInputSafe('__private')).toBe(true);
		});

		it('returns true for numbers', () => {
			expect(IsInputSafe(42)).toBe(true);
			expect(IsInputSafe(0)).toBe(true);
			expect(IsInputSafe(-1)).toBe(true);
		});

		it('returns true for booleans', () => {
			expect(IsInputSafe(true)).toBe(true);
			expect(IsInputSafe(false)).toBe(true);
		});

		it('returns true for objects', () => {
			expect(IsInputSafe({})).toBe(true);
			expect(IsInputSafe({ key: 'value' })).toBe(true);
		});

		it('returns true for arrays', () => {
			expect(IsInputSafe([])).toBe(true);
			expect(IsInputSafe([1, 2, 3])).toBe(true);
		});

		it('returns true for empty string', () => {
			expect(IsInputSafe('')).toBe(true);
		});
	});

	describe('length validation', () => {
		it('returns true for string within default max length', () => {
			const input = 'a'.repeat(100);
			expect(IsInputSafe(input)).toBe(true);
		});

		it('returns false for string exceeding default max length', () => {
			const input = 'a'.repeat(10001);
			expect(IsInputSafe(input)).toBe(false);
		});

		it('respects custom max length', () => {
			const input = 'a'.repeat(101);
			expect(IsInputSafe(input, 100)).toBe(false);
		});

		it('returns true for string at boundary', () => {
			const input = 'a'.repeat(10000);
			expect(IsInputSafe(input, 10000)).toBe(true);
		});

		it('returns false for string just over boundary', () => {
			const input = 'a'.repeat(10001);
			expect(IsInputSafe(input, 10000)).toBe(false);
		});

		it('works with custom max length of 0', () => {
			expect(IsInputSafe('', 0)).toBe(true);
			expect(IsInputSafe('a', 0)).toBe(false);
		});
	});

	describe('path traversal detection', () => {
		it('returns false for URL encoded path traversal', () => {
			expect(IsInputSafe('%2e%2e')).toBe(false);
		});

		it('returns false for double URL encoded path traversal', () => {
			expect(IsInputSafe('%252e%252e')).toBe(false);
		});

		it('returns false for URL encoded null byte', () => {
			expect(IsInputSafe('%00')).toBe(false);
		});

		it('returns false for null byte character', () => {
			const input = 'test' + String.fromCharCode(0);
			expect(IsInputSafe(input)).toBe(false);
		});

		it('returns false for BOM character (U+FEFF)', () => {
			expect(IsInputSafe('﻿')).toBe(false);
		});

		it('returns false for reversed BOM (U+FFFE)', () => {
			expect(IsInputSafe('￾')).toBe(false);
		});

		it('returns false for replacement character (U+FFFF)', () => {
			expect(IsInputSafe('￿')).toBe(false);
		});
	});

	describe('combined constraints', () => {
		it('returns false for long string with traversal pattern', () => {
			const input = 'a'.repeat(5000) + '%2e%2e' + 'a'.repeat(5000);
			expect(IsInputSafe(input, 10000)).toBe(false);
		});

		it('returns false for string exceeding length AND containing pattern', () => {
			const input = 'a'.repeat(10001) + '%2e%2e';
			expect(IsInputSafe(input)).toBe(false);
		});
	});

	describe('non-string types length check', () => {
		it('does not check length for non-strings', () => {
			expect(IsInputSafe([1, 2, 3, 4, 5], 1)).toBe(true);
			expect(IsInputSafe({ key: 'very long value that exceeds length' }, 1)).toBe(true);
		});
	});
});

describe('PATH_TRAVERSAL_PATTERNS integration', () => {
	it('various path traversal encodings are detected', () => {
		const patterns = ['%2e%2e', '%2E%2E', '%252e%252e', '%252E%252E'];
		patterns.forEach((pattern) => {
			expect(IsInputSafe(pattern)).toBe(false);
			expect(IsPropertyKeySafe(pattern)).toBe(false);
		});
	});

	it('null byte variations are detected', () => {
		const nullByteChar = String.fromCharCode(0);
		expect(IsInputSafe(nullByteChar)).toBe(false);
		expect(IsPropertyKeySafe(nullByteChar)).toBe(false);
		expect(IsInputSafe('%00')).toBe(false);
	});

	it('Unicode BOM variations are detected', () => {
		const boms = ['﻿', '￾', '￿'];
		boms.forEach((bom) => {
			expect(IsInputSafe(bom)).toBe(false);
			expect(IsPropertyKeySafe(bom)).toBe(false);
		});
	});
});
