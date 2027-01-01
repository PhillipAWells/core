import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { HashToken, Sha256, Sha256Hex } from '../src/index.js';

const { cases } = JSON.parse(readFileSync(new URL('../../../testdata/vectors/sha256.json', import.meta.url), 'utf8')) as {
	cases: { name: string; text?: string; hex?: string; repeat?: number; sha256: string }[];
};

describe.each(['Node.js crypto', 'JavaScript'])('SHA-256 with %s', (implementation) => {
	const setUp = (): void => {
		if (implementation === 'JavaScript') vi.spyOn(process, 'getBuiltinModule').mockReturnValue(undefined as never);
	};
	afterEach(() => {
		vi.restoreAllMocks();
	});

	it.each(cases)('$name', ({ text, hex, repeat = 1, sha256 }) => {
		setUp();
		if (text === undefined) {
			expect(Sha256Hex(Uint8Array.from(Buffer.from(hex!.repeat(repeat), 'hex')))).toBe(sha256);
			return;
		}
		const input = text.repeat(repeat);
		expect(Sha256Hex(input)).toBe(sha256);
		expect(Sha256Hex(new TextEncoder().encode(input))).toBe(sha256);
		expect(HashToken(input)).toBe(sha256);
	});

	it('returns a plain 32-byte array and reads only the given view', () => {
		setUp();
		const digest = Sha256(new Uint8Array([0, 0x61, 0x62, 0x63, 0]).subarray(1, 4));
		expect(Object.getPrototypeOf(digest)).toBe(Uint8Array.prototype);
		expect(digest.buffer.byteLength).toBe(32);
		expect(Buffer.from(digest).toString('hex')).toBe(Sha256Hex('abc'));
	});

	it('accepts an array of another realm', () => {
		setUp();
		expect(Sha256Hex(runInNewContext('new Uint8Array([97, 98, 99])') as Uint8Array)).toBe(Sha256Hex('abc'));
	});

	it.each([undefined, null, 1, [1, 2], {}, new Uint16Array(2), new ArrayBuffer(2)])('rejects %s', (input) => {
		setUp();
		expect(() => Sha256(input as never)).toThrow(TypeError);
		expect(() => Sha256Hex(input as never)).toThrow(TypeError);
	});
});
