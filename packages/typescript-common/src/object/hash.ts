import { ObjectUtilsError } from '../error/object-utils-error.js';
import { ObjectHasCircularReference } from './has-circular-reference.js';
// The hash follows cyrb53 by bryc (public domain).
const HASH_SEED_1 = 0xdeadbeef;
const HASH_SEED_2 = 0x41c6ce57;
const HASH_MUL_1 = 2654435761;
const HASH_MUL_2 = 1597334677;
const HASH_MIX_1 = 2246822507;
const HASH_MIX_2 = 3266489909;
const HASH_SHIFT_HIGH = 16;
const HASH_SHIFT_LOW = 13;
const HASH_PAD_WIDTH = 8;
const HEXADECIMAL_RADIX = 16;
/**
 * 64-bit cyrb53 hash function.
 *
 * PERFORMANCE NOTE: This hash has 2^64 output space; collisions are theoretically
 * possible with large datasets. For cryptographic applications requiring collision
 * resistance, use crypto.subtle.digest instead.
 */
function defaultHash(data: string): string {
	let h1 = HASH_SEED_1;
	let h2 = HASH_SEED_2;
	for (let i = 0; i < data.length; i++) {
		const ch = data.charCodeAt(i);
		h1 = Math.imul(h1 ^ ch, HASH_MUL_1);
		h2 = Math.imul(h2 ^ ch, HASH_MUL_2);
	}
	h1 = (Math.imul(h1 ^ (h1 >>> HASH_SHIFT_HIGH), HASH_MIX_1) ^ Math.imul(h2 ^ (h2 >>> HASH_SHIFT_LOW), HASH_MIX_2)) >>> 0;
	h2 = (Math.imul(h2 ^ (h2 >>> HASH_SHIFT_HIGH), HASH_MIX_1) ^ Math.imul(h1 ^ (h1 >>> HASH_SHIFT_LOW), HASH_MIX_2)) >>> 0;
	return h1.toString(HEXADECIMAL_RADIX).padStart(HASH_PAD_WIDTH, '0') + h2.toString(HEXADECIMAL_RADIX).padStart(HASH_PAD_WIDTH, '0');
}
/**
 * SECURITY WARNING: This hash is NON-CRYPTOGRAPHIC (cyrb53, 64-bit).
 * Do NOT use for passwords, tokens, signatures, or any security-sensitive operation.
 * For cryptographic hashing, use `crypto.subtle.digest('SHA-256', ...)` instead.
 *
 * Creates a hash of an object.
 *
 * By default a fast, non-cryptographic 64-bit hash is used that works in all
 * environments including browsers and React apps with no bundler polyfills
 * required. If you need a cryptographic hash, supply your own `hashFunction`.
 *
 * @param obj - The object to hash
 * @param hashFunction - Optional custom hash function (receives `JSON.stringify` output)
 * @returns A hash string of the object
 * @throws {Error} When the object contains circular references
 * @throws {Error} When the object cannot be serialized (e.g., undefined, functions, symbols)
 *
 * @example
 * ```typescript
 * // Default (fast, non-cryptographic, browser-compatible)
 * const hash = ObjectHash({ name: 'test', value: 42 });
 *
 * // Custom cryptographic hash (Node.js only)
 * import { createHash } from 'node:crypto';
 * const sha256Hash = ObjectHash({ name: 'test' }, (data) =>
 *   createHash('sha256').update(data).digest('base64')
 * );
 * ```
 */
export function ObjectHash(obj: unknown, hashFunction?: (data: string) => string): string {
	let jsonString: string | undefined;
	try {
		jsonString = JSON.stringify(obj);
	} catch (e) {
		if (e instanceof TypeError && ObjectHasCircularReference(obj)) {
			throw new ObjectUtilsError('Cannot hash object with circular references', {
				code: ObjectUtilsError.Code.CIRCULAR_REFERENCE,
				cause: e,
			});
		}
		throw new ObjectUtilsError('Cannot hash object: JSON.stringify failed', {
			code: ObjectUtilsError.Code.SERIALIZATION_FAILED,
			cause: e instanceof Error ? e : undefined,
		});
	}
	// Handle cases where JSON.stringify returns undefined
	if (jsonString === undefined) {
		throw new ObjectUtilsError('Cannot hash object: JSON.stringify returned undefined', {
			code: ObjectUtilsError.Code.SERIALIZATION_FAILED,
		});
	}
	return hashFunction ? hashFunction(jsonString) : defaultHash(jsonString);
}
