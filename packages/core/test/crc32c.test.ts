import { describe, expect, it } from 'vitest';

import { Crc32c } from '../src/index.js';

describe('Crc32c', () => {
	it('matches the well-known CRC-32C test vector for "123456789"', () => {
		// Canonical CRC-32C (Castagnoli) check value, per RFC 3720 section 12.1.
		expect(Crc32c(new TextEncoder().encode('123456789'))).toBe(0xe3069283);
		expect(Crc32c('123456789')).toBe(0xe3069283);
	});

	it('matches the RFC 3720 vectors', () => {
		expect(Crc32c(new Uint8Array(32))).toBe(0x8a9136aa);
		expect(Crc32c(new Uint8Array(32).fill(0xff))).toBe(0x62a8ab43);
		expect(Crc32c(Uint8Array.from({ length: 32 }, (_, i) => i))).toBe(0x46dd794e);
		expect(Crc32c(Uint8Array.from({ length: 32 }, (_, i) => 31 - i))).toBe(0x113fdb5c);
	});

	it('returns 0 for an empty input', () => {
		expect(Crc32c(new Uint8Array(0))).toBe(0);
		expect(Crc32c('')).toBe(0);
	});

	it('returns the same value for a string and its UTF-8 bytes', () => {
		const text = 'the quick brown fox jumps over the lazy dog';
		expect(Crc32c(text)).toBe(Crc32c(new TextEncoder().encode(text)));
	});

	it('encodes non-ASCII strings as UTF-8', () => {
		const text = 'héllo 世界 😀';
		const bytes = new TextEncoder().encode(text);
		expect(bytes.length).toBeGreaterThan(text.length);
		expect(Crc32c(text)).toBe(Crc32c(bytes));
	});

	it('is deterministic for the same input', () => {
		const data = new TextEncoder().encode('durability record payload');
		expect(Crc32c(data)).toBe(Crc32c(Uint8Array.from(data)));
	});

	it('produces a different checksum when a single byte is flipped', () => {
		const original = new TextEncoder().encode('durability record payload');
		const flipped = Uint8Array.from(original);
		flipped[5] ^= 0xff;
		expect(Crc32c(flipped)).not.toBe(Crc32c(original));
	});

	it('always returns an unsigned 32-bit integer', () => {
		const result = Crc32c(new Uint8Array(32).fill(0xff));
		expect(result).toBeGreaterThanOrEqual(0);
		expect(result).toBeLessThanOrEqual(0xffffffff);
		expect(Number.isInteger(result)).toBe(true);
	});
});
