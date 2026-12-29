/**
 * Creates an ordinary own property. Unlike assignment, this also works for
 * `__proto__`, without replacing the object's prototype.
 */
export function defineValue(target: object, key: PropertyKey, value: unknown): void {
	Object.defineProperty(target, key, { value, writable: true, enumerable: true, configurable: true });
}
