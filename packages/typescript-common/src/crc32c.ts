/**
 * Reversed Castagnoli polynomial (0x1EDC6F41 bit-reflected), per the standard CRC-32C definition.
 */
const CASTAGNOLI_POLYNOMIAL = 0x82f63b78;

/** Shared encoder used to turn string input into UTF-8 bytes. */
// Created on first use, so that loading the package needs no TextEncoder
let textEncoder: InstanceType<typeof TextEncoder> | undefined;

/** Precomputed lookup table of the 256 possible per-byte CRC contributions. */
const CRC_TABLE = buildTable();

function buildTable(): Uint32Array {
	const table = new Uint32Array(256);
	for (let n = 0; n < 256; n++) {
		let value = n;
		for (let bit = 0; bit < 8; bit++) {
			value = (value & 1) !== 0 ? (value >>> 1) ^ CASTAGNOLI_POLYNOMIAL : value >>> 1;
		}
		table[n] = value >>> 0;
	}
	return table;
}

/**
 * Computes the CRC-32C (Castagnoli) checksum of `input`.
 *
 * A table-based implementation. Passing a string needs `TextEncoder`.
 *
 * @param input - The bytes to checksum, or a string which is encoded as UTF-8 first.
 * @returns The checksum as an unsigned 32-bit integer. Empty input returns `0`.
 *
 * @example
 * ```typescript
 * Crc32c('123456789'); // 0xE3069283
 * ```
 */
export function Crc32c(input: Uint8Array | string): number {
	const data = typeof input === 'string' ? (textEncoder ??= new TextEncoder()).encode(input) : input;
	let crc = 0xffffffff;
	for (let i = 0; i < data.length; i++) {
		const index = (crc ^ data[i]) & 0xff;
		crc = (crc >>> 8) ^ CRC_TABLE[index];
	}
	return (crc ^ 0xffffffff) >>> 0;
}
