import { describe, it, expect } from 'vitest';

import { StableStringify } from '../src/index.js';

describe('StableStringify', () => {
	describe('determinism / key sorting', () => {
		it('produces identical output for objects built with different key insertion order (top level)', () => {
			const a = { b: 2, a: 1 };
			const b = { a: 1, b: 2 };
			expect(StableStringify(a)).toBe(StableStringify(b));
			expect(StableStringify(a)).toBe('{"a":1,"b":2}');
		});

		it('sorts keys recursively at every nesting level, not just the top level', () => {
			const a = { z: { d: 4, c: 3 }, a: 1 };
			const b = { a: 1, z: { c: 3, d: 4 } };
			expect(StableStringify(a)).toBe(StableStringify(b));
			expect(StableStringify(a)).toBe('{"a":1,"z":{"c":3,"d":4}}');
		});

		it('sorts keys inside objects nested within arrays', () => {
			const value = {
				list: [
					{ b: 2, a: 1 },
					{ d: 4, c: 3 },
				],
			};
			expect(StableStringify(value)).toBe('{"list":[{"a":1,"b":2},{"c":3,"d":4}]}');
		});

		it('preserves array element order (arrays are not reordered)', () => {
			expect(StableStringify({ arr: [3, 1, 2] })).toBe('{"arr":[3,1,2]}');
		});

		it('handles deeply nested structures identically regardless of construction order', () => {
			const deep1 = { x: { y: { z: { b: 2, a: 1 } } } };
			const deep2 = { x: { y: { z: { a: 1, b: 2 } } } };
			expect(StableStringify(deep1)).toBe(StableStringify(deep2));
		});
	});

	describe('primitive and edge-case values', () => {
		it('serializes primitives via JSON.stringify semantics', () => {
			expect(StableStringify('hello')).toBe('"hello"');
			expect(StableStringify(42)).toBe('42');
			expect(StableStringify(true)).toBe('true');
			expect(StableStringify(false)).toBe('false');
			expect(StableStringify(null)).toBe('null');
		});

		it('escapes strings correctly', () => {
			expect(StableStringify({ a: 'line1\nline2"quoted"' })).toBe(JSON.stringify({ a: 'line1\nline2"quoted"' }));
		});

		it('converts NaN and Infinity to null, matching JSON.stringify', () => {
			expect(StableStringify({ a: NaN, b: Infinity, c: -Infinity })).toBe('{"a":null,"b":null,"c":null}');
		});

		it('omits undefined, function, and symbol object properties, matching JSON.stringify', () => {
			const value = { a: 1, b: undefined, c: () => 'fn', d: Symbol('s') };
			expect(StableStringify(value)).toBe('{"a":1}');
		});

		it('converts undefined/function/symbol array elements to null, matching JSON.stringify', () => {
			const value = [1, undefined, () => 'fn', Symbol('s'), 2];
			expect(StableStringify(value)).toBe(JSON.stringify(value));
		});

		it('returns undefined for a top-level undefined value, matching JSON.stringify', () => {
			expect(StableStringify(undefined)).toBe(JSON.stringify(undefined));
		});

		it('serializes empty objects and arrays', () => {
			expect(StableStringify({})).toBe('{}');
			expect(StableStringify([])).toBe('[]');
		});

		it('respects toJSON() when present, matching JSON.stringify (e.g. Date)', () => {
			const date = new Date('2026-01-01T00:00:00.000Z');
			expect(StableStringify({ when: date })).toBe(JSON.stringify({ when: date }));
		});
	});

	describe('circular reference handling', () => {
		it('replaces a genuine self-reference with the default placeholder', () => {
			const circular: Record<string, unknown> = { a: 1 };
			circular.self = circular;
			expect(StableStringify(circular)).toBe('{"a":1,"self":"[Circular]"}');
		});

		it('supports a custom circular placeholder', () => {
			const circular: Record<string, unknown> = { a: 1 };
			circular.self = circular;
			expect(StableStringify(circular, { circularPlaceholder: '[REF]' })).toBe('{"a":1,"self":"[REF]"}');
		});

		it('detects a deeper circular reference (grandparent cycle)', () => {
			const root: Record<string, unknown> = { name: 'root' };
			const child: Record<string, unknown> = { name: 'child' };
			root.child = child;
			child.parent = root;
			expect(StableStringify(root)).toBe('{"child":{"name":"child","parent":"[Circular]"},"name":"root"}');
		});

		it('does NOT flag a shared (non-circular) reference reached via two different paths (DAG)', () => {
			const shared = { id: 1 };
			const value = { left: shared, right: shared };
			expect(StableStringify(value)).toBe('{"left":{"id":1},"right":{"id":1}}');
		});

		it('does not falsely flag a shared reference appearing as siblings in an array', () => {
			const shared = { id: 1 };
			expect(StableStringify([shared, shared])).toBe('[{"id":1},{"id":1}]');
		});

		it('detects a circular reference inside an array', () => {
			const arr: unknown[] = [1, 2];
			arr.push(arr);
			expect(StableStringify(arr)).toBe('[1,2,"[Circular]"]');
		});
	});

	describe('production of a deterministic identity string (foreign-key-sweep use case)', () => {
		it('produces the same string for structurally-equal connection-options objects built independently', () => {
			const options1 = { host: 'db.example.com', port: 5432, ssl: true };
			const options2 = { ssl: true, host: 'db.example.com', port: 5432 };
			expect(StableStringify(options1)).toBe(StableStringify(options2));
		});

		it('produces different strings for structurally-different objects', () => {
			const options1 = { host: 'a', port: 1 };
			const options2 = { host: 'a', port: 2 };
			expect(StableStringify(options1)).not.toBe(StableStringify(options2));
		});
	});
});
