import { isPlainObject } from './is-plain-object.js';

// Functions and unregistered symbols are told apart by identity.
const identities = new WeakMap<object, number>();
let lastIdentity = 0;

function identityOf(value: unknown): number {
	// Node.js 22 accepts unregistered symbols as WeakMap keys; the ES2022 types do not.
	const key = value as object;
	let identity = identities.get(key);
	if (identity === undefined) {
		identity = ++lastIdentity;
		identities.set(key, identity);
	}
	return identity;
}

function describeAll(values: Iterable<unknown>, ancestors: Set<object>): string | undefined {
	const parts: string[] = [];
	for (const value of values) {
		const part = describeValue(value, ancestors);
		if (part === undefined) return undefined;
		parts.push(part);
	}
	return parts.join(',');
}

function describeObject(value: object, ancestors: Set<object>): string | undefined {
	const prototype: unknown = Object.getPrototypeOf(value);
	const keys = Reflect.ownKeys(value);
	if (prototype === Date.prototype && keys.length === 0) return `D${(value as Date).getTime()}`;
	if (prototype === RegExp.prototype) return `R${JSON.stringify(String(value))}`;
	if (prototype === Map.prototype && keys.length === 0) {
		const entries = describeAll([...(value as Map<unknown, unknown>)], ancestors);
		return entries === undefined ? undefined : `M(${entries})`;
	}
	if (prototype === Set.prototype && keys.length === 0) {
		const items = describeAll(value as Set<unknown>, ancestors);
		return items === undefined ? undefined : `S(${items})`;
	}

	const isArray = Array.isArray(value) && prototype === Array.prototype;
	if (!isArray && !isPlainObject(value)) return undefined;

	const parts: string[] = [];
	for (const key of keys) {
		if (isArray && key === 'length') continue;
		const descriptor = Object.getOwnPropertyDescriptor(value, key)!;
		// Accessors and hidden properties cannot be described faithfully.
		if (!descriptor.enumerable || !('value' in descriptor)) return undefined;
		const part = describeValue(descriptor.value, ancestors);
		if (part === undefined) return undefined;
		parts.push(`${typeof key === 'symbol' ? describeValue(key, ancestors) : JSON.stringify(key)}:${part}`);
	}
	if (isArray) return `[${(value as unknown[]).length};${parts.join(',')}]`;
	return `${prototype === null ? 'N' : ''}{${parts.join(',')}}`;
}

/**
 * Describes a value as a string that differs whenever the value differs, for use
 * as a cache key.
 *
 * @returns `undefined` when the value cannot be described faithfully (cycles,
 * class instances, accessors), in which case it should not be cached by content.
 */
export function describeValue(value: unknown, ancestors = new Set<object>()): string | undefined {
	switch (typeof value) {
		case 'string':
			return JSON.stringify(value);
		case 'number':
			return Object.is(value, -0) ? '-0' : String(value);
		case 'bigint':
			return `${value}n`;
		case 'boolean':
		case 'undefined':
			return String(value);
		case 'symbol': {
			const registered = Symbol.keyFor(value);
			return registered === undefined ? `y${identityOf(value)}` : `Y${JSON.stringify(registered)}`;
		}
		case 'function':
			return `f${identityOf(value)}`;
	}
	if (typeof value !== 'object' || value === null) return 'null';
	if (ancestors.has(value)) return undefined;
	ancestors.add(value);
	const described = describeObject(value, ancestors);
	ancestors.delete(value);
	return described;
}
