interface INodeCrypto {
	createHash(algorithm: string): {
		update(data: Uint8Array): unknown;
		digest(): Uint8Array;
	};
}

/** Node.js `crypto`, if this runtime can provide it without an import. */
function nodeCrypto(): INodeCrypto | undefined {
	try {
		const runtime = (globalThis as { process?: { getBuiltinModule?: (id: string) => unknown } }).process;
		return runtime?.getBuiltinModule?.('crypto') as INodeCrypto | undefined;
	} catch {
		return undefined;
	}
}

// Created on first use, so that loading the package needs no TextEncoder
let textEncoder: InstanceType<typeof TextEncoder> | undefined;

/**
 * The SHA-256 digest of `input`, as 32 bytes. A plain digest: not a password hash and not a MAC.
 *
 * Works synchronously in any runtime: Node.js `crypto` is used where `process.getBuiltinModule`
 * provides it, and a JavaScript implementation otherwise. Passing a string needs `TextEncoder`.
 *
 * @param input - The bytes to hash, or a string, which is encoded as UTF-8 first
 * @throws {TypeError} If `input` is neither a string nor a `Uint8Array`
 *
 * @example
 * ```typescript
 * Sha256(new Uint8Array([1, 2, 3])); // Uint8Array(32)
 * ```
 */
export function Sha256(input: string | Uint8Array): Uint8Array {
	if (typeof input !== 'string' && !isUint8Array(input)) throw new TypeError('Sha256 needs a string or a Uint8Array');
	const data = typeof input === 'string' ? (textEncoder ??= new TextEncoder()).encode(input) : input;
	try {
		const hash = nodeCrypto()?.createHash('sha256');
		if (hash !== undefined) {
			hash.update(data);
			// A plain copy: Node.js returns a Buffer, which may share its memory pool
			return Uint8Array.from(hash.digest());
		}
	} catch {
		// Fall back to the JavaScript implementation
	}
	return sha256(data);
}

/**
 * The SHA-256 digest of `input`, as 64 lowercase hexadecimal characters. See {@link Sha256}.
 *
 * @param input - The bytes to hash, or a string, which is encoded as UTF-8 first
 * @throws {TypeError} If `input` is neither a string nor a `Uint8Array`
 *
 * @example
 * ```typescript
 * Sha256Hex('abc'); // 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'
 * Sha256Hex(StableStringify({ b: 2, a: 1 })!); // the same for any key order
 * ```
 */
export function Sha256Hex(input: string | Uint8Array): string {
	return Array.from(Sha256(input), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** Also true for an array of another realm, such as an iframe or a test sandbox. */
function isUint8Array(value: unknown): value is Uint8Array {
	return Object.prototype.toString.call(value) === '[object Uint8Array]';
}

/**
 * Pure-JS SHA-256 implementation.
 * @internal
 */
function sha256(data: Uint8Array): Uint8Array {
	// SHA-256 constants
	const K = new Uint32Array([
		0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be,
		0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa,
		0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85,
		0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3,
		0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f,
		0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
	]);

	// Initial hash values
	let h0 = 0x6a09e667;
	let h1 = 0xbb67ae85;
	let h2 = 0x3c6ef372;
	let h3 = 0xa54ff53a;
	let h4 = 0x510e527f;
	let h5 = 0x9b05688c;
	let h6 = 0x1f83d9ab;
	let h7 = 0x5be0cd19;

	// Pre-processing
	// Padded buffer must hold: the message, a 0x80 marker byte, and an 8-byte big-endian
	// bit-length trailer, rounded up to the next 64-byte block. Sizing must stay byte-based
	// throughout — mixing bit-length (`msgLen`) into this formula silently undersizes the
	// buffer, and `Uint8Array` writes past its end are silent no-ops rather than errors, dropping
	// the padding/trailer without any visible failure.
	const msgLen = data.length * 8;
	const paddedLength = Math.ceil((data.length + 9) / 64) * 64;
	const msg = new Uint8Array(paddedLength);
	msg.set(data);
	msg[data.length] = 0x80;

	let i = data.length + 1;
	while (i % 64 !== 56) i++;

	// Append message length (big-endian 64-bit).
	// Split into high/low 32-bit halves rather than shifting `msgLen` directly by up to 56 bits:
	// JS's `>>>` operator takes its shift amount mod 32, so `msgLen >>> 32` silently evaluates as
	// `msgLen >>> 0` (returning the low bits again) instead of 0 — corrupting the high-order half
	// of the trailer for any non-empty message instead of leaving it correctly zeroed.
	const msgLenHigh = Math.floor(msgLen / 0x100000000) >>> 0;
	const msgLenLow = msgLen >>> 0;
	for (let j = 0; j < 4; j++) {
		msg[i + 3 - j] = (msgLenHigh >>> (j * 8)) & 0xff;
		msg[i + 7 - j] = (msgLenLow >>> (j * 8)) & 0xff;
	}

	// Process each 512-bit block
	for (let block = 0; block < msg.length; block += 64) {
		const w = new Uint32Array(64);
		for (let j = 0; j < 16; j++) {
			w[j] = (msg[block + j * 4] << 24) | (msg[block + j * 4 + 1] << 16) | (msg[block + j * 4 + 2] << 8) | msg[block + j * 4 + 3];
		}
		for (let j = 16; j < 64; j++) {
			w[j] = addMod32(addMod32(addMod32(sigma1(w[j - 2]), w[j - 7]), sigma0(w[j - 15])), w[j - 16]);
		}

		let a = h0;
		let b = h1;
		let c = h2;
		let d = h3;
		let e = h4;
		let f = h5;
		let g = h6;
		let h = h7;

		for (let j = 0; j < 64; j++) {
			const T1 = addMod32(addMod32(addMod32(addMod32(h, Sigma1(e)), ch(e, f, g)), K[j]), w[j]);
			const T2 = addMod32(Sigma0(a), maj(a, b, c));
			h = g;
			g = f;
			f = e;
			e = addMod32(d, T1);
			d = c;
			c = b;
			b = a;
			a = addMod32(T1, T2);
		}

		h0 = addMod32(h0, a);
		h1 = addMod32(h1, b);
		h2 = addMod32(h2, c);
		h3 = addMod32(h3, d);
		h4 = addMod32(h4, e);
		h5 = addMod32(h5, f);
		h6 = addMod32(h6, g);
		h7 = addMod32(h7, h);
	}

	const result = new Uint8Array(32);
	for (let i = 0; i < 4; i++) {
		result[i] = (h0 >>> (24 - i * 8)) & 0xff;
		result[i + 4] = (h1 >>> (24 - i * 8)) & 0xff;
		result[i + 8] = (h2 >>> (24 - i * 8)) & 0xff;
		result[i + 12] = (h3 >>> (24 - i * 8)) & 0xff;
		result[i + 16] = (h4 >>> (24 - i * 8)) & 0xff;
		result[i + 20] = (h5 >>> (24 - i * 8)) & 0xff;
		result[i + 24] = (h6 >>> (24 - i * 8)) & 0xff;
		result[i + 28] = (h7 >>> (24 - i * 8)) & 0xff;
	}
	return result;
}

/** @internal */
function addMod32(a: number, b: number): number {
	return ((a >>> 0) + (b >>> 0)) >>> 0;
}

/** @internal */
function ch(x: number, y: number, z: number): number {
	return (x & y) ^ (~x & z);
}

/** @internal */
function maj(x: number, y: number, z: number): number {
	return (x & y) ^ (x & z) ^ (y & z);
}

/** @internal */
function Sigma0(x: number): number {
	return rotRight(x, 2) ^ rotRight(x, 13) ^ rotRight(x, 22);
}

/** @internal */
function Sigma1(x: number): number {
	return rotRight(x, 6) ^ rotRight(x, 11) ^ rotRight(x, 25);
}

/** @internal */
function sigma0(x: number): number {
	return rotRight(x, 7) ^ rotRight(x, 18) ^ (x >>> 3);
}

/** @internal */
function sigma1(x: number): number {
	return rotRight(x, 17) ^ rotRight(x, 19) ^ (x >>> 10);
}

/** @internal */
function rotRight(x: number, n: number): number {
	return ((x >>> n) | (x << (32 - n))) >>> 0;
}
