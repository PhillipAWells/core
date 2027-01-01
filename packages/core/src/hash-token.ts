import { Sha256Hex } from './sha256.js';

/**
 * The SHA-256 of a string (as UTF-8), as 64 hexadecimal characters, for example to key a cache by a
 * token without keeping the token itself. It is a plain digest: not a password hash and not a MAC.
 * {@link Sha256Hex} also takes bytes.
 *
 * @param token - The string to hash
 * @throws {TypeError} If `token` is not a string
 *
 * @example
 * ```typescript
 * HashToken('abc'); // 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'
 * ```
 */
export function HashToken(token: string): string {
	if (typeof token !== 'string') throw new TypeError('HashToken needs a string');
	return Sha256Hex(token);
}
