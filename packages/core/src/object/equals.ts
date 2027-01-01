import { isPlainObject } from '../internal/is-plain-object.js';

/** The comparable content of an object, read according to what sort of object it is. */
type TContent =
	/** A single primitive stands for the whole object: dates, patterns and boxed primitives. */
	| { Form: 'scalar'; Value: unknown }
	/** Ordered items: arrays and binary data. */
	| { Form: 'list'; Items: ArrayLike<unknown> }
	/** Unordered pairs: maps, and sets as members paired with themselves. */
	| { Form: 'pairs'; Pairs: ReadonlyMap<unknown, unknown> }
	/** Content that cannot be read, so two instances never match. */
	| { Form: 'hidden' }
	| { Form: 'error' }
	| { Form: 'properties' };

interface IBuiltInReader {
	Name: string;
	Type: unknown;
	/** Throws when `value` only poses as the built-in. */
	Read: (value: object) => TContent;
}

/** Properties that describe an error but are usually not enumerable. */
const ERROR_FIELDS = ['name', 'message', 'cause', 'errors'] as const;

function Scalar(value: unknown): TContent {
	return { Form: 'scalar', Value: value };
}

function Bytes(buffer: ArrayBufferLike, offset?: number, length?: number): TContent {
	return { Form: 'list', Items: new Uint8Array(buffer, offset, length) };
}

/** A reader for a boxed primitive, built on the intrinsic `valueOf` of its wrapper type. */
function Boxed(type: { name: string; prototype: { valueOf: () => unknown } }): IBuiltInReader {
	return { Name: type.name, Type: type, Read: (value) => Scalar(Reflect.apply(type.prototype.valueOf, value, [])) };
}

/** A reader for a buffer type, whose `byteLength` accessor rejects impostors. */
function Buffer(type: { name: string; prototype: object }): IBuiltInReader {
	return {
		Name: type.name,
		Type: type,
		Read: (value) => {
			Reflect.get(type.prototype, 'byteLength', value);
			return Bytes(value as ArrayBufferLike);
		},
	};
}

/** A reader for a collection whose content is out of reach. */
function Weak(type: { name: string; prototype: { has: (key: never) => boolean } }): IBuiltInReader {
	return {
		Name: type.name,
		Type: type,
		Read: (value) => {
			Reflect.apply(type.prototype.has, value, [value]);
			return { Form: 'hidden' };
		},
	};
}

const BUILT_INS: readonly IBuiltInReader[] = [
	{ Name: 'Date', Type: Date, Read: (value) => Scalar(Reflect.apply(Date.prototype.getTime, value, [])) },
	{
		Name: 'RegExp',
		Type: RegExp,
		Read: (value) => {
			const source = String(Reflect.get(RegExp.prototype, 'source', value));
			return Scalar(`/${source}/${(value as RegExp).flags}`);
		},
	},
	{
		Name: 'Map',
		Type: Map,
		Read: (value) => {
			Reflect.get(Map.prototype, 'size', value);
			return { Form: 'pairs', Pairs: new Map(value as Map<unknown, unknown>) };
		},
	},
	{
		Name: 'Set',
		Type: Set,
		Read: (value) => {
			Reflect.get(Set.prototype, 'size', value);
			return { Form: 'pairs', Pairs: new Map(Array.from(value as Set<unknown>, (member) => [member, member])) };
		},
	},
	Weak(WeakMap),
	Weak(WeakSet),
	{
		Name: 'WeakRef',
		Type: WeakRef,
		Read: (value) => {
			Reflect.apply(WeakRef.prototype.deref, value, []);
			return { Form: 'hidden' };
		},
	},
	{
		Name: 'Promise',
		Type: Promise,
		// A promise offers no side-effect-free probe, but it is never a plain object.
		Read: (value) => (isPlainObject(value) ? { Form: 'properties' } : { Form: 'hidden' }),
	},
	{ Name: 'Error', Type: Error, Read: () => ({ Form: 'error' }) },
	Buffer(ArrayBuffer),
	// Browsers without cross-origin isolation do not define SharedArrayBuffer.
	...(typeof SharedArrayBuffer === 'function' ? [Buffer(SharedArrayBuffer)] : []),
	// The web types are not part of the language, so a runtime may lack them.
	...(typeof URL === 'function'
		? [{ Name: 'URL', Type: URL, Read: (value: object) => Scalar(Reflect.get(URL.prototype, 'href', value)) }]
		: []),
	...(typeof URLSearchParams === 'function'
		? [
				{
					Name: 'URLSearchParams',
					Type: URLSearchParams,
					Read: (value: object) => Scalar(Reflect.apply(URLSearchParams.prototype.toString, value, [])),
				},
			]
		: []),
	...(typeof Headers === 'function'
		? [
				{
					Name: 'Headers',
					Type: Headers,
					Read: (value: object): TContent => ({ Form: 'list', Items: [...Reflect.apply(Headers.prototype.entries, value, [])] }),
				},
			]
		: []),
	Boxed(Number),
	Boxed(String),
	Boxed(Boolean),
	Boxed(Symbol),
	Boxed(BigInt),
];

function Describe(value: object, tag: string): TContent {
	if (Array.isArray(value)) return { Form: 'list', Items: value };
	if (ArrayBuffer.isView(value)) {
		return value instanceof DataView || tag === '[object DataView]'
			? Bytes(value.buffer, value.byteOffset, value.byteLength)
			: { Form: 'list', Items: value as unknown as ArrayLike<unknown> };
	}
	for (const { Name, Type, Read } of BUILT_INS) {
		// The tag recognizes built-ins of another realm, `instanceof` subclasses that rename their tag.
		if (tag !== `[object ${Name}]` && !(value instanceof (Type as new () => object))) continue;
		try {
			return Read(value);
		} catch {
			// Not the real thing: keep looking, and fall back to its properties.
		}
	}
	return { Form: 'properties' };
}

/** The name of the built-in class that owns `prototype`, or `undefined` for any other prototype. */
function NativeClassName(prototype: object | null): string | undefined {
	if (prototype === null) return undefined;
	const owner: unknown = Object.getOwnPropertyDescriptor(prototype, 'constructor')?.value;
	if (typeof owner !== 'function' || owner.prototype !== prototype) return undefined;
	return Function.prototype.toString.call(owner).endsWith('{ [native code] }') ? owner.name : undefined;
}

function HaveSameClass(left: object, right: object): boolean {
	const leftPrototype = Object.getPrototypeOf(left) as object | null;
	const rightPrototype = Object.getPrototypeOf(right) as object | null;
	if (leftPrototype === rightPrototype) return true;
	if (isPlainObject(left) && isPlainObject(right)) return true;
	const name = NativeClassName(leftPrototype);
	return name !== undefined && name === NativeClassName(rightPrototype);
}

/** Enumerable string keys and every own symbol key. */
function OwnKeys(value: object): (string | symbol)[] {
	return [...Object.keys(value), ...Object.getOwnPropertySymbols(value)];
}

/**
 * One deep comparison. A pair of objects met again while it is still being compared is taken to
 * match, which is what lets cyclic structures terminate.
 */
class Comparison {
	private readonly assumed = new Map<object, Set<object>>();
	/** The assumptions in the order they were made, so that a failed trial can take its own back. */
	private readonly journal: [object, object][] = [];

	public Matches(left: unknown, right: unknown): boolean {
		// NaN is the only value that differs from itself.
		if (left === right || (Number.isNaN(left) && Number.isNaN(right))) return true;
		if (typeof left !== 'object' || typeof right !== 'object' || left === null || right === null) return false;

		const tag = Object.prototype.toString.call(left);
		if (tag !== Object.prototype.toString.call(right) || !HaveSameClass(left, right)) return false;
		if (this.IsAssumed(left, right)) return true;

		const a = Describe(left, tag);
		const b = Describe(right, tag);
		switch (a.Form) {
			case 'scalar':
				return b.Form === 'scalar' && Object.is(a.Value, b.Value);
			case 'list':
				return b.Form === 'list' && this.MatchesItems(a.Items, b.Items);
			case 'pairs':
				return b.Form === 'pairs' && this.MatchesPairs(a.Pairs, b.Pairs);
			case 'hidden':
				return false;
			case 'error': {
				const keys = b.Form === 'error' ? this.SharedKeys(left, right) : undefined;
				return keys !== undefined && this.MatchesNamed(left, right, [...ERROR_FIELDS, ...keys]);
			}
			case 'properties': {
				const keys = b.Form === 'properties' ? this.SharedKeys(left, right) : undefined;
				return keys !== undefined && this.MatchesNamed(left, right, keys);
			}
		}
	}

	/** Reports whether the pair is already assumed to match, and assumes it from now on. */
	private IsAssumed(left: object, right: object): boolean {
		let partners = this.assumed.get(left);
		if (partners === undefined) {
			partners = new Set();
			this.assumed.set(left, partners);
		}
		if (partners.has(right)) return true;
		partners.add(right);
		this.journal.push([left, right]);
		return false;
	}

	private Retract(mark: number): void {
		for (const [left, right] of this.journal.splice(mark)) this.assumed.get(left)?.delete(right);
	}

	private MatchesItems(left: ArrayLike<unknown>, right: ArrayLike<unknown>): boolean {
		if (left.length !== right.length) return false;
		for (let index = 0; index < left.length; index++) {
			if (!this.Matches(left[index], right[index])) return false;
		}
		return true;
	}

	/**
	 * Pairs off the entries of two maps. Deep equality is transitive, so the first partner that
	 * fits is as good as any other and no choice ever has to be revisited.
	 */
	private MatchesPairs(left: ReadonlyMap<unknown, unknown>, right: ReadonlyMap<unknown, unknown>): boolean {
		if (left.size !== right.size) return false;
		const unpaired = new Map(right);
		for (const [key, value] of left) {
			// The identical key is the likeliest partner, and the only possible one for a primitive.
			if (unpaired.has(key) && this.TryEntry(key, value, key, unpaired.get(key))) {
				unpaired.delete(key);
				continue;
			}
			if (typeof key !== 'object' || key === null) return false;
			let found = false;
			for (const [otherKey, otherValue] of unpaired) {
				if (!this.TryEntry(key, value, otherKey, otherValue)) continue;
				unpaired.delete(otherKey);
				found = true;
				break;
			}
			if (!found) return false;
		}
		return true;
	}

	private TryEntry(key: unknown, value: unknown, otherKey: unknown, otherValue: unknown): boolean {
		const mark = this.journal.length;
		if (this.Matches(key, otherKey) && this.Matches(value, otherValue)) return true;
		this.Retract(mark);
		return false;
	}

	// Plain loops here and above: each level of nesting costs stack frames.
	private MatchesNamed(left: object, right: object, keys: readonly (string | symbol)[]): boolean {
		for (const key of keys) {
			if (!this.Matches(Reflect.get(left, key), Reflect.get(right, key))) return false;
		}
		return true;
	}

	/** The shared property keys of two objects, or `undefined` when their keys differ. */
	private SharedKeys(left: object, right: object): (string | symbol)[] | undefined {
		const keys = OwnKeys(left);
		const otherKeys = new Set(OwnKeys(right));
		return keys.length === otherKeys.size && keys.every((key) => otherKeys.has(key)) ? keys : undefined;
	}
}

/**
 * Tells whether two values have the same content, however deeply it is nested.
 *
 * Values match when they are identical (`NaN` matches `NaN`, `-0` matches `0`), or when they are
 * objects of one kind and one class whose contents match:
 *
 * - arrays, typed arrays, data views and array buffers: the same items in the same order;
 * - maps and sets: the same entries or members, in any order;
 * - dates, regular expressions and boxed primitives: the same time, pattern and flags, or value;
 * - `URL`, `URLSearchParams` and `Headers`: the same address, parameters in the same order, or headers;
 * - errors: the same `name`, `message`, `cause`, `errors` and own properties, whatever the stack;
 * - other objects: the same enumerable string keys and symbol keys, holding matching values.
 *
 * Functions, weak collections, weak references and promises match only themselves. Cyclic structures are
 * supported; very deeply nested ones can exhaust the call stack.
 *
 * @param a - One value
 * @param b - The value to compare it with
 * @returns `true` if the two match
 *
 * @example
 * ```typescript
 * ObjectEquals({ id: 7, tags: new Set(['x', 'y']) }, { tags: new Set(['y', 'x']), id: 7 }); // true
 * ObjectEquals([new Date(0)], [new Date(1)]); // false
 * ObjectEquals(new Uint8Array([1]), new Int8Array([1])); // false
 * ```
 */
export function ObjectEquals(a: unknown, b: unknown): boolean {
	return new Comparison().Matches(a, b);
}
