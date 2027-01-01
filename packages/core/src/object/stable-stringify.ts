import { CreateCircularReferenceDetector } from './security-utils.js';

/**
 * Options for {@link StableStringify}.
 */
export interface IStableStringifyOptions {
	/**
	 * String substituted for a detected circular reference.
	 *
	 * Default: `'[Circular]'`, matching {@link CreateJsonCircularReplacer}'s default placeholder.
	 */
	circularPlaceholder?: string;
}

/**
 * Deeply, recursively serializes `value` to a JSON string with object keys sorted
 * lexicographically at every nesting level (not just the top level), so that two
 * structurally-equal-but-differently-ordered object literals always produce byte-identical
 * output regardless of property insertion order.
 *
 * Unlike {@link ObjectSortKeys} (shallow: only sorts top-level keys, leaving
 * nested values in their original insertion order) or {@link ObjectHash} (hashes
 * `JSON.stringify(obj)` directly, which is itself insertion-order-dependent), `StableStringify`
 * sorts keys recursively at every depth before serializing, making it suitable for deterministic
 * identity strings, cache keys, and content hashing of arbitrarily-nested object graphs. Keys are
 * the object's own enumerable string keys, sorted in default `Array.prototype.sort` (UTF-16 code
 * unit) order; array order is preserved.
 *
 * Circular references are detected via a path-based {@link ICircularReferenceDetector}
 * (mark-before-recursion, unmark-in-`finally`-after — the same add/remove-on-backtrack pattern
 * used by {@link ObjectHasCircularReference}),
 * so a value reached again via a different, non-circular path (a shared/diamond reference in a
 * DAG) is serialized normally rather than being falsely flagged — only a genuine
 * ancestor-of-itself cycle is replaced with `options.circularPlaceholder`.
 *
 * For data that came from valid JSON (I-JSON, RFC 7493) the output is the canonical JSON of RFC 8785.
 * The Rust crate `pawells-core` gives the same text (`canonical_json::canonicalize`), but refuses
 * integers beyond `Number.MAX_SAFE_INTEGER`, which JavaScript has already rounded by then.
 *
 * Value handling otherwise mirrors `JSON.stringify`: a value with a `toJSON` method is converted
 * via that method first; `undefined`, functions, and symbols are omitted from object properties
 * and become `null` inside arrays (or `undefined` itself, at the top level, matching
 * `JSON.stringify`'s own quirky top-level-`undefined` return); `NaN`/`Infinity` become `null`;
 * strings/numbers/booleans are serialized via `JSON.stringify` for correct escaping/formatting.
 *
 * @param value - The value to serialize
 * @param options - See {@link IStableStringifyOptions}
 * @returns A deterministic JSON string (or `undefined`, matching `JSON.stringify`'s own behavior,
 *   if `value` itself is `undefined`, a function, or a symbol)
 * @throws {TypeError} When a `BigInt` or `BigInt` object is encountered (`JSON.stringify` cannot
 *   serialize it), or when a `toJSON` method throws. Sparse array holes serialize as `null` (`[1,null,3]`).
 * @throws {RangeError} When the value is nested too deeply for the call stack. A cycle that runs
 *   through `toJSON`, which overflows `JSON.stringify`, gets the circular placeholder instead.
 *
 * @example
 * ```typescript
 * StableStringify({ b: 2, a: 1 }); // '{"a":1,"b":2}'
 * StableStringify({ a: 1, b: 2 }); // '{"a":1,"b":2}' -- identical to the above
 *
 * StableStringify({ z: { d: 4, c: 3 }, a: 1 });
 * // '{"a":1,"z":{"c":3,"d":4}}' -- nested keys sorted too
 *
 * const circular: Record<string, unknown> = { a: 1 };
 * circular.self = circular;
 * StableStringify(circular); // '{"a":1,"self":"[Circular]"}'
 * ```
 */
export function StableStringify(value: unknown, options: IStableStringifyOptions = {}): string | undefined {
	const placeholder = options.circularPlaceholder ?? '[Circular]';
	const detector = CreateCircularReferenceDetector();

	function serialize(original: unknown, key: string): string | undefined {
		let input = original;
		if (input !== null && (typeof input === 'object' || typeof input === 'bigint')) {
			const { toJSON } = input as { toJSON?: unknown };
			if (typeof toJSON === 'function') input = toJSON.call(input, key) as unknown;
		}

		if (input instanceof Number || input instanceof String || input instanceof Boolean || input instanceof BigInt) {
			input = input.valueOf();
		}
		if (input === undefined || typeof input === 'function' || typeof input === 'symbol') {
			return undefined;
		}

		if (input === null || typeof input !== 'object') {
			return JSON.stringify(input);
		}

		// `toJSON` returns a new object each time, so a cycle through it shows only in the original
		const source = typeof original === 'object' && original !== null ? original : input;
		if (detector.isVisited(input) || detector.isVisited(source)) {
			return JSON.stringify(placeholder);
		}

		detector.markVisited(input);
		detector.markVisited(source);

		try {
			if (Array.isArray(input)) {
				const items = Array.from(input as unknown[], (item, index) => serialize(item, String(index)) ?? 'null');
				return `[${items.join(',')}]`;
			}

			const record = input as Record<string, unknown>;
			const keys = Object.keys(record).sort();
			const entries: string[] = [];

			for (const key of keys) {
				const serializedValue = serialize(record[key], key);
				if (serializedValue !== undefined) {
					entries.push(`${JSON.stringify(key)}:${serializedValue}`);
				}
			}

			return `{${entries.join(',')}}`;
		} finally {
			detector.unmarkVisited(input);
			detector.unmarkVisited(source);
		}
	}

	return serialize(value, '');
}
