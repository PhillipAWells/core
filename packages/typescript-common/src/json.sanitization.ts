import { defineValue } from './internal/define-value.js';

const DANGEROUS_KEYS = new Set(['__proto__', 'constructor', 'prototype']);
/**
 * Sanitizes a JSON Schema object by recursively removing all keys that start with "$".
 * This prevents Mongoose Map field errors when storing JSON Schema definitions with
 * metadata properties like $schema, $id, $defs, etc. The keys `__proto__`, `constructor`
 * and `prototype` are removed too.
 *
 * @param schema - The JSON Schema object to sanitize
 * @returns The sanitized schema object, or `{}` if the input is not a plain object (e.g., primitives or arrays at root level).
 * @example
 * ```typescript
 * const schema = { type: 'object', $schema: 'http://...', properties: { ... } };
 * const clean = SanitizeJsonSchema(schema);
 * // Result: { type: 'object', properties: { ... } }
 * ```
 * @example
 * ```typescript
 * SanitizeJsonSchema([1, 2, 3]); // Returns {}
 * SanitizeJsonSchema('string'); // Returns {}
 * SanitizeJsonSchema(null); // Returns {}
 * ```
 */
export function SanitizeJsonSchema(schema: unknown): Record<string, unknown> {
	const result = sanitizeJsonSchemaInternal(schema);
	if (typeof result === 'object' && result !== null && !Array.isArray(result)) {
		return result as Record<string, unknown>;
	}
	return {};
}
function sanitizeJsonSchemaInternal(schema: unknown): unknown {
	if (schema === null || schema === undefined) {
		return schema;
	}
	if (Array.isArray(schema)) {
		return schema.map((item) => sanitizeJsonSchemaInternal(item));
	}
	if (typeof schema !== 'object') {
		return schema;
	}
	const cleanSchema: Record<string, unknown> = {};
	for (const [key, value] of Object.entries(schema)) {
		// Dangerous keys are dropped, as the other sanitisers do
		if (!key.startsWith('$') && !DANGEROUS_KEYS.has(key)) {
			defineValue(cleanSchema, key, sanitizeJsonSchemaInternal(value));
		}
	}
	return cleanSchema;
}
