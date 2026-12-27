import { assertCount } from '../internal/assert-count.js';

/**
 * Security utilities for object manipulation functions
 * Provides protection against prototype pollution, path traversal, and other security vulnerabilities
 *
 * Sensitive data patterns considered by these utilities include:
 * - Prototype pollution vectors: `__proto__`, `constructor`, `prototype`
 * - Path traversal sequences: `..`, encoded dots (`%2e%2e`, `%252e%252e`)
 * - Null byte injections: `\0`, `%00`
 * - Unicode attacks: BOM characters, reversed BOM, invalid unicode sequences
 * - Malformed input: consecutive dots, leading/trailing dots, empty segments
 */

/**
 * Property names that are commonly used in prototype pollution attacks.
 *
 * This list blocks direct assignment to the most common attack vectors
 * (__proto__, constructor, prototype) but is not a complete sandbox.
 * It prevents the most obvious exploitation paths and should be combined
 * with other security measures such as object freezing and deep cloning
 * for sensitive data structures.
 */
const DANGEROUS_PROPERTY_NAMES = new Set(['__proto__', 'constructor', 'prototype']);
/**
 * Regular expression patterns for detecting path traversal attempts.
 *
 * Includes:
 * - URL-encoded dots (both single and double encoding)
 * - Null byte injection (both as \0 literal and %00 URL-encoded)
 * - Unicode BOM and invalid character sequences
 *
 * NOTE: Null byte detection is informational and defensive-in-depth.
 * JavaScript strings handle null bytes safely by design — they do not
 * truncate at null bytes like C strings do. This pattern is included
 * to flag suspicious input that may have been crafted for other contexts.
 *
 * PERFORMANCE NOTE: All patterns avoid nested quantifiers that could cause
 * ReDoS (Regular Expression Denial of Service). Each pattern is simple and
 * anchored to prevent catastrophic backtracking.
 */
const PATH_TRAVERSAL_PATTERNS = [
	/\.\./, // ASCII parent directory (..)
	/%2e%2e/i, // URL encoded ..
	/%2f/i, // URL encoded solidus
	/%252e%252e/i, // Double URL encoded ..
	/%252f/i, // Double URL encoded solidus
	/．．/, // Fullwidth parent directory (U+FF0E U+FF0E)
	/／/, // Fullwidth solidus (U+FF0F)
	/∕/, // Division slash (U+2215)
	new RegExp(String.fromCharCode(0)), // Null byte injection
	/%00/i, // URL encoded null byte
	new RegExp('[\\u200b\\ufeff\\ufffe\\uffff]'), // Unicode BOM, reversed BOM, and invalid characters
];
/**
 * Validates if a property key is safe to use (not dangerous for prototype pollution)
 *
 * Blocks dangerous property names and path traversal patterns:
 * - Prototype pollution vectors: `__proto__`, `constructor`, `prototype`
 * - Path traversal: `..`, URL-encoded variants (`%2e%2e`, `%252e%252e`)
 * - Null bytes: `\0` (literal), `%00` (URL-encoded)
 * - Unicode attacks: BOM characters and invalid sequences
 *
 * @param key - The property key to validate
 * @returns True if the key is safe to use as an object property, false if it's a known attack vector
 *
 * @example
 * ```typescript
 * IsPropertyKeySafe('name');           // true
 * IsPropertyKeySafe('user_id');        // true
 * IsPropertyKeySafe('__proto__');      // false (prototype pollution)
 * IsPropertyKeySafe('constructor');    // false (prototype pollution)
 * IsPropertyKeySafe('..');             // false (path traversal)
 * IsPropertyKeySafe('%2e%2e');         // false (encoded path traversal)
 * ```
 */
export function IsPropertyKeySafe(key: string): boolean {
	if (typeof key !== 'string') {
		return false;
	}
	// Check against dangerous property names
	if (DANGEROUS_PROPERTY_NAMES.has(key)) {
		return false;
	}
	// Check for path traversal patterns
	for (const pattern of PATH_TRAVERSAL_PATTERNS) {
		if (pattern.test(key)) {
			return false;
		}
	}
	return true;
}
/**
 * Validates a property path for security issues
 *
 * Detects and blocks malformed or dangerous paths:
 * - Leading or trailing dots: `.name`, `path.`
 * - Consecutive dots: `user..name` (double dot traversal)
 * - Each path segment is validated via `IsPropertyKeySafe`
 *
 * Used by `ObjectGetPropertyByPath` and `ObjectSetPropertyByPath` to prevent
 * prototype pollution and path traversal attacks. Safe for untrusted input
 * when `validatePaths: true` is passed to ObjectFilter.
 *
 * @param path - The property path to validate using dot notation (e.g., `user.profile.name`)
 * @returns True if the path is safe, false if it contains security risks
 *
 * @example
 * ```typescript
 * IsPropertyPathSafe('user.profile.name');  // true
 * IsPropertyPathSafe('user..name');         // false (double dot)
 * IsPropertyPathSafe('.user.name');         // false (leading dot)
 * IsPropertyPathSafe('user.name.');         // false (trailing dot)
 * IsPropertyPathSafe('user.__proto__.name'); // false (dangerous segment)
 * ```
 */
export function IsPropertyPathSafe(path: string): boolean {
	if (!path || typeof path !== 'string') {
		return false;
	}
	// Check if path starts or ends with a dot
	if (path.startsWith('.') || path.endsWith('.')) {
		return false;
	}
	// Check for consecutive dots (potential traversal)
	if (path.includes('..')) {
		return false;
	}
	// Validate each segment of the path
	const segments = path.split('.');
	return segments.every((segment) => IsPropertyKeySafe(segment));
}
/**
 * Sanitizes a property key by removing or replacing dangerous characters
 *
 * Returns `undefined` if the key contains dangerous patterns (prototype pollution vectors,
 * path traversal sequences) that cannot be safely sanitized. Otherwise returns the
 * key with leading/trailing whitespace trimmed.
 *
 * @param key - The property key to sanitize
 * @returns The sanitized key (with whitespace trimmed), or `undefined` if the key is dangerous
 *
 * @example
 * ```typescript
 * SanitizePropertyKey('  user.name  '); // 'user.name'
 * SanitizePropertyKey('__proto__');     // undefined (dangerous)
 * SanitizePropertyKey('valid-key');     // 'valid-key'
 * ```
 */
export function SanitizePropertyKey(key: string): string | undefined {
	if (!IsPropertyKeySafe(key)) {
		return undefined;
	}
	// Check again after trimming: the trimmed key is what the caller will use.
	const trimmed = key.trim();
	return IsPropertyKeySafe(trimmed) ? trimmed : undefined;
}
/**
 * Filters out dangerous keys from an object
 *
 * Creates a new object containing only properties whose keys pass the `IsPropertyKeySafe` check.
 * Blocks prototype pollution vectors: `__proto__`, `constructor`, `prototype`.
 * Safe for untrusted input. Used internally by ObjectClone and ObjectMerge.
 *
 * @template T - The type of the object
 * @param obj - The object to filter
 * @returns New object with only safe keys (subset of input properties)
 *
 * @example
 * ```typescript
 * FilterDangerousKeys({ name: 'John', __proto__: {}, valid: true });
 * // { name: 'John', valid: true }
 *
 * FilterDangerousKeys({ a: 1, constructor: 'bad', b: 2 });
 * // { a: 1, b: 2 }
 * ```
 */
export function FilterDangerousKeys<T extends Record<string, unknown>>(obj: T): Partial<T> {
	const filtered: Partial<T> = {};
	for (const key in obj) {
		if (Object.prototype.hasOwnProperty.call(obj, key) && IsPropertyKeySafe(key)) {
			filtered[key] = obj[key];
		}
	}
	return filtered;
}

/**
 * Interface for circular reference detection utility
 *
 * Provides methods to track visited objects during recursive traversal,
 * enabling detection and handling of circular references in object graphs.
 *
 * @remarks
 * Uses a WeakSet internally for memory-efficient object tracking. Suitable for
 * single-threaded traversal; not thread-safe for concurrent use.
 */
export interface ICircularReferenceDetector {
	/**
	 * Marks an object as visited
	 * @param obj - Object to mark as visited
	 */
	markVisited(obj: object): void;
	/**
	 * Checks if an object has been visited (circular reference indicator)
	 * @param obj - Object to check
	 * @returns True if object was already marked as visited
	 */
	isVisited(obj: object): boolean;

	/** Forgets an object, for tracking only the current path of a traversal. */
	unmarkVisited(obj: object): void;
	/**
	 * Clears all visited object entries, resetting the detector
	 */
	clear(): void;
}

/**
 * Creates a circular reference detection utility using WeakSet
 *
 * Provides an efficient way to track visited objects during recursive traversal
 * of object graphs, enabling detection and handling of circular references.
 * The internal WeakSet allows garbage collection of visited objects when they
 * are no longer referenced elsewhere.
 *
 * @returns An {@link ICircularReferenceDetector} instance with methods to track visited objects
 *
 * @example
 * ```typescript
 * // Create detector once and reuse across multiple calls:
 * const detector = CreateCircularReferenceDetector();
 *
 * function traverse(obj: unknown): void {
 *   if (typeof obj !== 'object' || obj === null) return;
 *
 *   if (detector.isVisited(obj)) {
 *     console.log('Circular reference detected!');
 *     return;
 *   }
 *
 *   detector.markVisited(obj);
 *   // Process obj...
 * }
 *
 * for (const obj of objects) {
 *   detector.clear(); // Reset between unrelated traversals
 *   traverse(obj);
 * }
 * ```
 *
 * @remarks
 * Do NOT create a new detector inside a loop for each object. Create once and reuse,
 * calling `clear()` between unrelated traversals. Each call to this function creates
 * a new WeakSet instance, so reusing is more efficient.
 */
export function CreateCircularReferenceDetector(): ICircularReferenceDetector {
	let visited = new WeakSet<object>();
	return {
		/**
		 * Marks an object as visited
		 * @param obj - Object to mark as visited
		 */
		markVisited(obj: object) {
			visited.add(obj);
		},
		/**
		 * Checks if an object has been visited (circular reference)
		 * @param obj - Object to check
		 * @returns True if object was already visited
		 */
		isVisited(obj: object) {
			return visited.has(obj);
		},
		/**
		 * Clears the visited objects set
		 */
		unmarkVisited(obj: object) {
			visited.delete(obj);
		},
		clear() {
			// WeakSet doesn't have a clear method, so we create a new one
			visited = new WeakSet();
		},
	};
}
/** Free text is held to more than a key is: a forward slash is rejected too. */
const UNSAFE_INPUT_PATTERNS = [...PATH_TRAVERSAL_PATTERNS, /\//];

/** Default maximum input length for security validation */
const DEFAULT_MAX_INPUT_LENGTH = 10000;
/**
 * Validates input for common security issues
 *
 * Checks for:
 * - String length exceeding `maxLength` (default: 10,000 chars) to prevent DoS
 * - Path traversal patterns: `/`, `..`, encoded variants, null bytes, unicode attacks
 * - Null/undefined are considered safe (falsy validation only)
 *
 * Stricter than {@link IsPropertyKeySafe}, which allows `/` in a property name. Not a general-purpose
 * string validator.
 *
 * @param input - Input to validate (typically a property path or key string)
 * @param maxLength - Maximum allowed string length in characters (default: 10,000)
 * @returns True if input is safe, false if it exceeds length or contains attack patterns
 *
 * @example
 * ```typescript
 * IsInputSafe('user.profile.name');     // true
 * IsInputSafe('user..name');            // false (path traversal)
 * IsInputSafe('a'.repeat(20000));       // false (exceeds default length)
 * IsInputSafe(null);                    // true (null is safe)
 * IsInputSafe('%2e%2e');                // false (encoded traversal)
 * ```
 */
export function IsInputSafe(input: unknown, maxLength: number = DEFAULT_MAX_INPUT_LENGTH): boolean {
	// Check for null/undefined
	if (input === null || input === undefined) {
		return true;
	}
	assertCount(maxLength, 'IsInputSafe maxLength');

	// Check string length to prevent DoS
	if (typeof input === 'string' && input.length > maxLength) {
		return false;
	}
	// Check for dangerous string patterns
	if (typeof input === 'string') {
		for (const pattern of UNSAFE_INPUT_PATTERNS) {
			if (pattern.test(input)) {
				return false;
			}
		}
	}
	return true;
}
