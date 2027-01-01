import { createHash } from 'node:crypto';
import { describe, it, expect, vi } from 'vitest';

import { HashToken } from '../src/index.js';

/**
 * NIST/well-known SHA-256 test vectors. Each vector's `expectedHex` is cross-checked against
 * Node's own `crypto.createHash('sha256')` in the test itself, so a transcription error in this
 * fixture surfaces as a fixture-vs-Node-crypto mismatch rather than being silently trusted.
 */
const SHA256_TEST_VECTORS: ReadonlyArray<{ readonly label: string; readonly input: string; readonly expectedHex: string }> = [
	{ label: 'empty string', input: '', expectedHex: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855' },
	{ label: '"abc"', input: 'abc', expectedHex: 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad' },
	{
		label: 'pangram',
		input: 'The quick brown fox jumps over the lazy dog',
		expectedHex: 'd7a8fbb307d7809469ca9abcb0082e4f8d5651e46d3cdb762d02d0bf37c9e592',
	},
];

describe('HashToken', () => {
	it('returns a 64-character hex string (SHA-256)', () => {
		const token = 'my-token-value';
		const hash = HashToken(token);

		// SHA-256 produces 32 bytes = 64 hex characters
		expect(hash).toMatch(/^[0-9a-f]{64}$/);
		expect(hash.length).toBe(64);
	});

	it('produces consistent hashes for the same token', () => {
		const token = 'my-token-value';
		const hash1 = HashToken(token);
		const hash2 = HashToken(token);

		expect(hash1).toBe(hash2);
	});

	it('produces different hashes for different tokens', () => {
		const token1 = 'token-1';
		const token2 = 'token-2';
		const hash1 = HashToken(token1);
		const hash2 = HashToken(token2);

		expect(hash1).not.toBe(hash2);
	});

	it('handles long token strings', () => {
		// Simulate a real JWT token (typically 500+ characters)
		const longToken =
			'eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6IjEifQ.eyJzdWIiOiJ1c2VyLWlkIiwiaWF0IjoxNjk0Nzc2MDAwLCJleHAiOjE2OTQ3Nzk2MDAsImlzcyI6Imh0dHBzOi8vZXhhbXBsZS5jb20vYXV0aCIsImF1ZCI6WyJjbGllbnQtaWQiXSwianRpIjoiMTJlMzQ1Njc4LTljZGEtNDU2Ny1iYmYxLWQ5YWI2YzE2NThjOCJ9.signature_part_' +
			'a'.repeat(500);

		const hash = HashToken(longToken);

		// Still produces 64-char hash regardless of input length
		expect(hash).toMatch(/^[0-9a-f]{64}$/);
		expect(hash.length).toBe(64);
	});

	it('handles special characters and non-ASCII in tokens', () => {
		const tokenWithSpecialChars = 'token-with-$pecial_chars.and+signs=values/';
		const tokenWithUnicode = 'token-with-émojis-🔑-and-ñ-characters';

		const hash1 = HashToken(tokenWithSpecialChars);
		const hash2 = HashToken(tokenWithUnicode);

		// Both should produce valid 64-char hashes
		expect(hash1).toMatch(/^[0-9a-f]{64}$/);
		expect(hash2).toMatch(/^[0-9a-f]{64}$/);

		// And they should be different
		expect(hash1).not.toBe(hash2);
	});

	it('handles empty string (edge case)', () => {
		const hash = HashToken('');

		expect(hash).toMatch(/^[0-9a-f]{64}$/);
		expect(hash.length).toBe(64);
	});

	it('uses lowercase hex output', () => {
		const token = 'my-token-value';
		const hash = HashToken(token);

		// Ensure no uppercase letters in output
		expect(hash).toBe(hash.toLowerCase());
		expect(/^[0-9a-f]*$/.test(hash)).toBe(true);
	});

	// Regression coverage for a buffer-sizing bug in the pure-JS SHA-256 fallback: the padded-message
	// buffer was sized using a formula that mixed bit-length and byte-length units, producing an
	// undersized `Uint8Array`. Because out-of-range `Uint8Array` writes are silent no-ops, the 0x80
	// padding marker and/or the big-endian bit-length trailer were silently dropped, corrupting the
	// digest for every non-empty input. These tests assert against known-correct SHA-256 vectors on
	// whichever code path the test runner naturally takes (native crypto, if detected).
	describe('produces cryptographically correct SHA-256 digests (NIST/well-known test vectors)', () => {
		it.each(SHA256_TEST_VECTORS)('matches the known vector for $label', ({ input, expectedHex }) => {
			// Sanity-check the fixture itself against Node's crypto module before trusting it as
			// the expected value — a typo in the fixture must fail here, not be mistaken for a
			// HashToken regression.
			const nodeHash = createHash('sha256').update(input, 'utf8').digest('hex');
			expect(nodeHash).toBe(expectedHex);

			expect(HashToken(input)).toBe(expectedHex);
		});
	});

	// Forces the pure-JS fallback: in a real Node environment `process.getBuiltinModule` always
	// resolves native crypto, so without removing it the fallback branch would never execute under
	// test, silently leaving any future regression in it undetected.
	describe('pure-JS fallback path (forced, native-crypto detection removed)', () => {
		it.each(SHA256_TEST_VECTORS)(
			'matches the known vector for $label when native crypto is unavailable',
			async ({ input, expectedHex }) => {
				const processWithGetBuiltinModule = process as unknown as Record<string, unknown>;

				const hadGetBuiltinModule = Object.prototype.hasOwnProperty.call(processWithGetBuiltinModule, 'getBuiltinModule');
				const originalGetBuiltinModule = processWithGetBuiltinModule.getBuiltinModule;

				try {
					delete processWithGetBuiltinModule.getBuiltinModule;

					vi.resetModules();
					const { HashToken: HashTokenFallback } = await import('../src/index.js');

					expect(HashTokenFallback(input)).toBe(expectedHex);
				} finally {
					if (hadGetBuiltinModule) {
						processWithGetBuiltinModule.getBuiltinModule = originalGetBuiltinModule;
					} else {
						delete processWithGetBuiltinModule.getBuiltinModule;
					}

					vi.resetModules();
				}
			},
		);
	});

	// Documents the only native-crypto signal: `process.getBuiltinModule('crypto')`. A stub proves the
	// module is probed with 'crypto' and its `createHash` is used; there is no `require('crypto')` path.
	describe('native-crypto detection via process.getBuiltinModule', () => {
		it('probes getBuiltinModule("crypto") and hashes through its createHash', async () => {
			const processWithGetBuiltinModule = process as unknown as Record<string, unknown>;

			const hadGetBuiltinModule = Object.prototype.hasOwnProperty.call(processWithGetBuiltinModule, 'getBuiltinModule');
			const originalGetBuiltinModule = processWithGetBuiltinModule.getBuiltinModule;

			const digest = vi.fn(() => Uint8Array.of(0xab, 0x01));
			const update = vi.fn(() => ({ digest }));
			const createHashStub = vi.fn(() => ({ update, digest }));
			const getBuiltinModuleStub = vi.fn(() => ({ createHash: createHashStub }));

			try {
				processWithGetBuiltinModule.getBuiltinModule = getBuiltinModuleStub;

				vi.resetModules();
				const { HashToken: HashTokenStubbed } = await import('../src/index.js');

				expect(HashTokenStubbed('token')).toBe('ab01');
				expect(getBuiltinModuleStub).toHaveBeenCalledWith('crypto');
				expect(createHashStub).toHaveBeenCalledWith('sha256');
			} finally {
				if (hadGetBuiltinModule) {
					processWithGetBuiltinModule.getBuiltinModule = originalGetBuiltinModule;
				} else {
					delete processWithGetBuiltinModule.getBuiltinModule;
				}

				vi.resetModules();
			}
		});
	});
});
