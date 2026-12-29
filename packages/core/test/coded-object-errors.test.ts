import { describe, expect, it } from 'vitest';
import { ObjectClone, ObjectHash, ObjectUtilsError, TransformObject } from '../src/index.js';

const code = (run: () => unknown): string | undefined => {
	try {
		run();
	} catch (error) {
		expect(error).toBeInstanceOf(ObjectUtilsError);
		return (error as ObjectUtilsError).code;
	}
	return undefined;
};

describe('coded object errors', () => {
	const cyclic: Record<string, unknown> = {};
	cyclic['self'] = cyclic;

	it.each([
		['CIRCULAR_REFERENCE', () => ObjectClone(cyclic)],
		['CIRCULAR_REFERENCE', () => ObjectHash(cyclic)],
		['SERIALIZATION_FAILED', () => ObjectHash(1n)],
		['SERIALIZATION_FAILED', () => ObjectHash(undefined)],
		['UNSUPPORTED_TYPE', () => ObjectClone(new Map())],
		['INVALID_INPUT', () => TransformObject(null as never, (value) => value)],
	])('throws %s', (expected, run) => expect(code(run)).toBe(expected));

	it('clones ObjectId-shaped values as text', () => {
		const id = { toHexString: () => 'abc' };
		expect(ObjectClone({ id })).toEqual({ id: 'abc' });
		expect(ObjectClone({ _bsontype: 'ObjectId', toString: () => 'def' })).toBe('def');
	});
});
