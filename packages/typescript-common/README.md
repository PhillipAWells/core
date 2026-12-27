# TypeScript Common Utility Library

[![npm version](https://img.shields.io/npm/v/@pawells/typescript-common.svg)](https://www.npmjs.com/package/@pawells/typescript-common)
[![Node](https://img.shields.io/badge/node-%3E%3D22-brightgreen)](https://nodejs.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](./LICENSE)
[![Sponsor](https://img.shields.io/github/sponsors/PhillipAWells)](https://github.com/sponsors/PhillipAWells)

## Description

General-purpose TypeScript utility library organized into seven domain modules and four standalone modules. Everything is strongly typed and exported from a single entry point.

**Domain modules:** array, enum, error, function, object, string, time

**Standalone modules:** LRU cache, JSON sanitization, Zod schemas, async retry with exponential backoff

The package is ESM-only, supports Node.js 22 and later, and ships with full TypeScript declarations and source maps.

## Requirements

- **Node.js**: >= 22.x
- **TypeScript**: optional; the declarations are built with 6.0. `@types/semver` is installed with the package, because the types of `SEMVER_SCHEMA` refer to `semver`
- **Module system**: ESM (`"type": "module"` — CommonJS is not supported)
- **Runtime dependencies**: `zod` (`^4.4.3`) and `semver` (`^7.8.1`) are installed automatically; neither is a peer dependency.

## Installation

```bash
npm install @pawells/typescript-common
# or
yarn add @pawells/typescript-common
```

## Quick Start

```typescript
import {
  ArrayChunk,
  ArrayPartition,
  ObjectPick,
  ObjectMerge,
  CamelCase,
  IsBlankString,
  EnumValues,
  BaseError,
  GetErrorMessage,
  Debounce,
  WithRetry,
  ElapsedTime,
  Stopwatch,
  LRUCache,
} from '@pawells/typescript-common';

// --- Array ---
ArrayChunk([1, 2, 3, 4, 5], 2);
// → [[1, 2], [3, 4], [5]]

const [evens, odds] = ArrayPartition([1, 2, 3, 4], (n) => n % 2 === 0);
// evens → [2, 4], odds → [1, 3]

// --- Object ---
ObjectPick({ a: 1, b: 2, c: 3 }, ['a', 'c']);
// → { a: 1, c: 3 }

// --- String ---
CamelCase('hello-world'); // → 'helloWorld'
IsBlankString('   '); // → true

// --- Function ---
const debouncedSave = Debounce(save, 300);
debouncedSave(); // fires after 300 ms of silence
debouncedSave.cancel(); // cancels any pending invocation

// --- Retry ---
const data = await WithRetry(() => fetchFromApi(), {
  maxRetries: 3,
  initialDelay: 500,
});

// --- Time ---
const sw = new Stopwatch();
sw.Start();
// ... work ...
sw.Stop();
console.log(sw.Elapsed.Format('short')); // e.g. '1sec 234ms'

// --- LRU Cache ---
const cache = new LRUCache<string, number>(100);
cache.set('key', 42);
cache.get('key'); // → 42

// --- Object / Enum / Error ---
const merged = ObjectMerge({ a: 1 }, { b: 2 }); // → { a: 1, b: 2 }

enum Status { Active = 'active', Inactive = 'inactive' }
EnumValues(Status); // → ['active', 'inactive']

try {
  throw new BaseError('Something failed', { code: 'EXAMPLE_ERROR' });
}
catch (error) {
  console.log(GetErrorMessage(error)); // → 'Something failed'
}
```

## API Reference

All symbols are re-exported from the single package entry point `@pawells/typescript-common`. There are no supported deep import paths.

---

### Array

Functions for transforming, filtering, and querying arrays.

| Symbol                                                          | Kind            | Description                                                                                              |
| --------------------------------------------------------------- | --------------- | -------------------------------------------------------------------------------------------------------- |
| `ArrayChunk<T>(array, size)`                                    | function        | Splits an array into sub-arrays of `size`. Returns `[]` for null/undefined input or non-positive size.   |
| `ArrayCompact<T>(array)`                                        | function        | Removes `null` and `undefined` elements, narrowing the return type to `T[]`.                             |
| `ArrayContains<T>(array, predicate)`                            | function        | Returns `true` if any element satisfies the predicate.                                                   |
| `ArrayCountBy<T, K>(array, keyFn)`                              | function        | Groups elements by key and returns a count map.                                                          |
| `ArrayDifference<T>(a, b, options?)`                            | function        | Returns elements in `a` that are not in `b`. Supports custom comparator, deep equality, or key function. |
| `TArrayElement<A>`                                              | type            | Extracts the element type of an array type: `TArrayElement<string[]>` → `string`.                        |
| `ArrayFilter<T>(array, criteria)`                       | function        | Filters by a predicate, or by a criteria object whose keys may use dot notation; an array property matches when it contains the value. |
| `ArrayFlatten<T>(array, depth?)`                                | function        | Flattens a nested array to the given depth (default: all levels). |
| `ArrayGroupBy<T, K>(array, keyFn)`                              | function        | Groups elements by a derived key, returning a `Record<K, T[]>`.                                          |
| `ArrayIntersection<T>(a, b, options?)`                          | function        | Returns elements present in both arrays. Supports comparator, deep equality, or key function.            |
| `ArrayPartition<T>(array, predicate)`                           | function        | Splits into `[passing, failing]` — a typed tuple.                                                        |
| `ArrayRange(start, end, step?)`                                 | function        | Generates a numeric range array.                                                                         |
| `ArraySample<T>(array)` / `ArraySample<T>(array, n, random?)`            | function        | Returns one random element or `n` random elements without replacement.                                   |
| `ArrayShuffle<T>(array, random?)`                               | function        | Returns a new array with elements in random order (Fisher-Yates).                                        |
| `ArraySortBy<T>(array, keyFn, direction?)`                          | function        | Returns a sorted copy using a key extractor; `direction` is `'asc'` (default) or `'desc'`. |
| `ArrayZip<T>(...arrays)`                                        | function        | Zips multiple arrays into an array of tuples.                                                            |
| `Unique<T>(array)`                                              | function        | Removes duplicate elements using strict equality.                                                        |
| `FilteredIterator<TObject, TArgs>(iterator, args?, validator?)` | async generator | Async generator that filters an async iterable by optional criteria object and/or predicate.             |
| `TPredicate<T>`                                                 | type            | `(value: T) => boolean`                                                                                  |
| `TTransform<TInput, TOutput>`                                   | type            | `(input: TInput) => TOutput`                                                                             |
| `TComparator<T>`                                                | type            | `(a: T, b: T) => number`                                                                                 |
| `TEqualityComparator<T>`                                        | type            | `(a: T, b: T) => boolean`                                                                                |
| `TArrayComparisonOptions<T>`                                    | type            | Discriminated union for array comparison strategy: `comparator`, `useDeepEqual`, or `keyFn`.             |

---

### Enum

Type-safe helpers for querying and coercing TypeScript enum members.

| Symbol                                 | Kind     | Description                                                                        |
| -------------------------------------- | -------- | ---------------------------------------------------------------------------------- |
| `EnumEntries<T>(e)`                    | function | Returns `[key, value]` pairs for all enum members, filtering reverse-mapping keys. |
| `EnumKeyByValue<T>(e, value)`          | function | Looks up the key name for a given enum value; returns `undefined` if not found.    |
| `EnumKeys<O>(obj)`                     | function | Returns the string keys of an enum, filtering out numeric reverse-mapping keys.    |
| `EnumSafeValue<T>(e, value, fallback)` | function | Returns `value` if it is a valid enum member, otherwise `fallback`.                |
| `EnumValues<TEnum>(e)`                 | function | Returns the values of an enum as a typed array.                                    |
| `ValidateEnumValue<T>(e, value)`       | function | Returns `true` if `value` is a member of the enum.                                 |
| `TEnumValue`                           | type     | `string \| number`                                                                 |
| `TEnumType`                            | type     | `Record<string, TEnumValue>`                                                       |

---

### Error

Custom error base class and safe extraction utilities.

| Symbol                            | Kind     | Description                                                                                                                                                                               |
| --------------------------------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `BaseError<TMetadata>`            | class    | Extends `Error` with optional `Code`, `Cause` and typed `Metadata`, validated on construction. `instanceof` works for subclasses. |
| `TErrorMetadata`                  | type     | `{ code?: string; cause?: Error }`                                                                                                                                                        |
| `AssertErrorMetadata(metadata)`   | function | Asserts (throws via Zod) that `metadata` conforms to `TErrorMetadata`.                                                                                                                    |
| `ValidateErrorMetadata(metadata)` | function | Returns `true` if `metadata` conforms to `TErrorMetadata`, `false` otherwise.                                                                                                             |
| `ERROR_METADATA_SCHEMA`           | const    | Zod schema backing `TErrorMetadata`; validates `{ code?: string; cause?: Error }`.                                                                                                                          |
| `GetErrorMessage(error)`          | function | Returns `error.message` for `Error` instances; `String(error)` for everything else. Safe to call in `catch` blocks with `unknown`.                                                        |
| `GetErrorStack(error)`            | function | Returns `error.stack` for `Error` instances when defined; `undefined` otherwise.                                                                                                          |

---

### Function

Higher-order utilities for controlling function execution.

| Symbol                      | Kind     | Description                                                                                                                                          |
| --------------------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Compose(...fns)`           | function | Right-to-left function composition. Up to five type-safe overloads; falls back to untyped for more.                                                  |
| `Debounce<T>(fn, ms)`     | function | Returns a function that calls `fn` once `ms` milliseconds have passed since the last call. It has a `.cancel()` method. |
| `Memoize<T>(fn, keyFn?, maxCacheSize?)` | function | Caches results in an LRU cache (default size 1000), keyed by `keyFn` or `JSON.stringify` of the arguments. |
| `Once<T>(fn)`               | function | Calls `fn` on the first invocation only and returns that result afterwards. If the first call throws, later calls rethrow the same error. |
| `Pipe(...fns)`              | function | Left-to-right function composition. Up to five type-safe overloads.                                                                                  |
| `Sleep(ms)`                 | function | Returns a `Promise<void>` that resolves after `ms` milliseconds.                                                                                     |
| `Throttle<T>(fn, ms)`    | function | Calls `fn` at most once per `ms` milliseconds, with one trailing call using the latest arguments. It has no cancel method. |
| `TAnyFunction`              | type     | `(...args: any[]) => any`                                                                                                                            |
| `TAsyncFunction<T>`         | type     | `(...args: any[]) => Promise<T>`                                                                                                                     |
| `TConstructorFunction<T>`   | type     | `new (...args: never[]) => T`                                                                                                                        |

---

### Object

Utilities for cloning, diffing, picking, merging, hashing, and filtering plain objects.

| Symbol                                                 | Kind      | Description                                                                                           |
| ------------------------------------------------------ | --------- | ----------------------------------------------------------------------------------------------------- |
| `CreateCircularReferenceDetector()`                    | function  | Returns a detector object that records visited objects. |
| `CreateJsonCircularReplacer(placeholder?)`                         | function  | Returns a `JSON.stringify` replacer that replaces circular references with `'[Circular]'`.            |
| `FilterDangerousKeys<T>(obj)`                          | function  | Removes keys that could enable prototype pollution (`__proto__`, `constructor`, `prototype`).         |
| `FilterObject<T>(obj, predicate)`                      | function  | Returns a `Partial<T>` containing only the properties for which `predicate` returns `true`.           |
| `IsInputSafe(input, maxLength?)`                       | function  | Returns `false` for strings longer than `maxLength` (default 10000) or containing path traversal, null byte or BOM patterns; otherwise `true`. |
| `IsObject(item)`                                       | function  | Type guard — returns `true` if `item` is a plain object (not `null`, not an array).                   |
| `IsPropertyKeySafe(key)`                               | function  | Returns `true` if `key` is safe to use as a property name (no prototype-pollution risk).              |
| `IsPropertyPathSafe(path)`                             | function  | Returns `true` if every segment of a dot-notation path is safe.                                       |
| `ObjectClone<T>(obj)`                                  | function  | Deep-clones primitives, arrays, dates and plain objects, dropping dangerous and symbol keys. Throws on circular references and other object types. |
| `ObjectDiff(a, b)`                                     | function  | Returns an `IObjectDiffResult` describing added, removed, and changed keys.                           |
| `ObjectEquals(a, b)`                                   | function  | Deep structural equality check.                                                                       |
| `ObjectFilter<T>(object, filter, options?)`            | function  | Returns `true` if `object` matches all key/value pairs in `filter`.                                   |
| `ObjectFilterCached<T>(options?)`                      | function  | Returns a filter function that caches results by the JSON of the filter and object. Function values in a filter are not part of the cache key. |
| `ObjectFlatten(obj, separator?)`                       | function  | Flattens a nested object to dot-notation keys.                                                        |
| `ObjectFromKeyValuePairs<T>(entries)`                  | function  | Constructs a `Record<string, T>` from `[key, value]` pairs.                                           |
| `ObjectGetPropertyByPath<T>(obj, path, defaultValue?)` | function  | Reads a nested property by dot-notation path. Returns `defaultValue` (or `undefined`) on missing.     |
| `ObjectHash(obj, hashFunction?)`                       | function  | Returns a 16-character hash of `JSON.stringify(obj)`, so it depends on key order. Not cryptographic. |
| `ObjectHasCircularReference(obj)`                      | function  | Returns `true` if `obj` contains at least one circular reference.                                     |
| `ObjectInvert<T>(obj)`                                 | function  | Swaps keys and values, returning a new object.                                                        |
| `MapObjectCached<T>(options?)`                         | function  | Returns a map function that caches results by mapper key and object. Pass `mapperKey`; the default is the mapper's source text. |
| `ObjectMerge<T>(target, source)`                       | function  | Deeply merges `source` into `target` (nested plain objects recurse, arrays concatenate), returning a new object without mutating `target` or `source`. |
| `ObjectOmit<T, K>(obj, keys)`                          | function  | Returns a copy of `obj` with the specified keys removed.                                              |
| `ObjectPick<T, K>(obj, keys)`                          | function  | Returns a new object containing only the specified keys.                                              |
| `ObjectSetPropertyByPath<T>(obj, path, value)`         | function  | Sets a nested property by dot-notation path, creating intermediate objects as needed.                 |
| `ObjectSortKeys<T>(object)`                            | function  | Returns a copy of `object` with keys sorted alphabetically.                                           |
| `ObjectToKeyValuePairs<T>(obj)`                        | function  | Converts a `Record<string, T>` to `[key, value]` pairs.                                               |
| `SanitizePropertyKey(key)`                             | function  | Returns a safe version of `key`, or `undefined` if it cannot be sanitized.                             |
| `TransformObject<TInput, TOutput>(obj, transformer)`   | function  | Applies a transformation function to an object, returning a new object.                               |
| `MapObject<T>(obj, mapper)`                            | function  | Maps each property of `obj` through `mapper`, returning a new `Record`.                               |
| `IObjectDiffResult`                                    | interface | `{ added: Record<string, unknown>; removed: Record<string, unknown>; changed: Record<string, { from: unknown; to: unknown }> }` |
| `IObjectFilterOptions`                                 | interface | Options for `ObjectFilter`: `useDeepEqual`, `caseInsensitiveStrings`, `validatePaths`.                                               |
| `ICachedObjectFilterOptions`                           | interface | Options for `ObjectFilterCached`: `maxCacheSize`, plus the `IObjectFilterOptions` fields (`useDeepEqual`, `caseInsensitiveStrings`, `validatePaths`).                                                 |
| `ICachedObjectMapOptions`                              | interface | Options for `MapObjectCached`: `maxCacheSize`.                                                    |
| `ICircularReferenceDetector`                           | interface | Exposes `markVisited(obj)`, `isVisited(obj)`, and `clear()` for circular-reference tracking.                          |
| `TPropertyMapper<T, K>`                                | type      | `(key: K, value: T[K]) => unknown`                                                                     |
| `TPropertyFilter<T, K>`                                | type      | `(key: K, value: T[K]) => boolean`                                                                     |
| `DEFAULT_CACHED_OBJECT_MAX_SIZE`                       | const     | Default `maxCacheSize` (1000) used by `ObjectFilterCached` and `MapObjectCached` when not overridden.  |
| `TCachedObjectFilterFunction<T>`                       | type      | `(cursor: T, filter: Partial<Record<string, unknown>>) => boolean`                                     |
| `TCachedObjectMapperFunction<T>`                       | type      | `(cursor: T, mapper: TPropertyMapper<T>, mapperKey?: string) => Record<keyof T, unknown>`               |
| `TObjectPredicate<T>`                                  | type      | `(obj: T) => boolean`                                                                                   |
| `TObjectTransformer<TInput, TOutput>`                  | type      | `(input: TInput) => TOutput`                                                                            |
| `TObjectComparator<T>`                                 | type      | `(a: T, b: T) => number`                                                                                 |
| `TObjectEqualityComparator<T>`                         | type      | `(a: T, b: T) => boolean`                                                                                |

---

### String

Case conversion, formatting, transformation, validation, and comparison utilities.

| Symbol                                      | Kind     | Description                                                                                     |
| ------------------------------------------- | -------- | ----------------------------------------------------------------------------------------------- |
| `CamelCase(value)`                          | function | Converts a string to camelCase.                                                                 |
| `Capitalize(value)`                         | function | Uppercases the first character and leaves the rest unchanged. |
| `CountOccurrences(str, substr)`             | function | Counts non-overlapping occurrences of `substr` in `str`.                                        |
| `EscapeHTML(str)`                           | function | Replaces `&`, `<`, `>`, `"`, and `'` with HTML entities.                                        |
| `EscapeNewlines(s)`                         | function | Replaces CR, LF and CRLF line breaks with a literal `\n`. |
| `FormatString(template, params)`            | function | Interpolates named or positional placeholders in a template string.                             |
| `IsBlankString(value)`                      | function | Returns `true` if the value is not a string, is empty or contains only whitespace. |
| `IsHexString(value)`                        | function | Returns `true` if the string is a valid hexadecimal string.                                     |
| `KebabCase(value)`                          | function | Converts a string to kebab-case.                                                                |
| `PadString(str, length, char?, padEnd?)`    | function | Pads `str` to `length` with `char` on the start or end.                                         |
| `PascalCase(value)`                         | function | Converts a string to PascalCase.                                                                |
| `Pluralize(word, count, plural?)`           | function | Returns the singular or plural form of a word based on `count`.                                 |
| `ReverseString(input)`                      | function | Reverses the characters in a string.                                                            |
| `ScreamingSnakeCase(value)`                 | function | Converts a string to SCREAMING_SNAKE_CASE.                                                      |
| `Slugify(input)`                            | function | Converts a string to a URL-safe slug (lowercase, hyphens, no special characters).               |
| `SnakeCase(value)`                          | function | Converts a string to snake_case.                                                                |
| `StripHTML(str)`                            | function | Removes all HTML tags from a string.                                                            |
| `StringEquals(a, b, caseInsensitive?)`      | function | Compares two strings for equality, optionally case-insensitively.                               |
| `TruncateString(str, maxLength, ellipsis?)` | function | Keeps the first `maxLength` characters and appends `ellipsis` (default `'...'`) if anything was cut, so the result can be longer than `maxLength`. |
| `WordCount(str)`                            | function | Returns the number of whitespace-delimited words in `str`.                                      |
| `TCaseConverter`                            | type     | `(value: string) => string`                                                                     |
| `TFormatArgs`                               | type     | `TFormatValue[]`                                                                                |
| `TFormatParams`                             | type     | `Record<string, TFormatValue>`                                                                  |
| `TFormatValue`                              | type     | `string \| number \| boolean \| null \| undefined`                                              |
| `TStringFormatter`                          | type     | `(value: string, ...params: unknown[]) => string`                                               |
| `TStringPredicate`                          | type     | `(value: string) => boolean`                                                                    |
| `TStringTransformer`                        | type     | `(input: string) => string`                                                                     |
| `TStringValidator`                          | type     | `(value: string) => boolean`                                                                    |

---

### Time

Value-objects and classes for measuring and formatting durations.

| Symbol                                      | Kind      | Description                                                                                                                                          |
| ------------------------------------------- | --------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ElapsedTime`                               | class     | A duration in milliseconds with `Format(format?, options?)`, component and total getters, and padded variants. `TotalMilliseconds` can be reassigned. |
| `FormatElapsedTime(milliseconds, options?)` | function  | Formats a raw millisecond count as a human-readable duration string.                                                                                 |
| `Stopwatch`                                 | class     | Records timestamped events: `Start()`, `Stop()`, `Pause()`, `Resume()`, `Click()`, `Lap()`, and `Reset()`. Returns `ElapsedTime`/`StopwatchEntry` instances from timing methods. |
| `StopwatchEntry`                            | class     | Represents a single timestamped stopwatch event (`timestamp`, `Elapsed`, `ElapsedTotal`).                                                                         |
| `StopwatchError`                            | class     | Thrown by `Resume()` after `Stop()`. |
| `ITimeElapsedFormatOptions`                 | interface | Options for `ElapsedTime.Format()`: `negativeValueFormat`, `showZeroValues`, `maxUnits` and `unitLabels`. |
| `ITimeUnitValue`                            | interface | `{ unit: TTimeUnit; value: number }` — a single time unit with its numeric value.                                                                    |
| `IUnitLabelMap`                             | interface | Maps each `TTimeUnit` to a label string or a function of the value. |
| `TTimeElapsedFormats`                       | type      | `'concise' \| 'short' \| 'medium' \| 'long' \| 'mostSignificant' \| 'time' \| 'timeWithSeconds'`                                                     |
| `TTimeUnit`                                 | type      | `'week' \| 'day' \| 'hour' \| 'minute' \| 'second' \| 'millisecond'`                                                                                 |

---

### LRU Cache (standalone)

| Symbol           | Kind  | Description                                                                                                                                                                                                  |
| ---------------- | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `LRUCache<K, V>` | class | Fixed-capacity Least Recently Used cache. Both `get()` and `set()` update recency order. Evicts the least recently used entry when capacity is reached. Do not cache sensitive values such as tokens or PII. |

---

### JSON Sanitization (standalone)

| Symbol                       | Kind     | Description                                                                                                                                                                          |
| ---------------------------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `SanitizeJsonSchema(schema)` | function | Recursively removes all keys that begin with `$` from a plain object. Designed for stripping JSON Schema metadata before storage (e.g., MongoDB). Returns `Record<string, unknown>`. |

---

### Zod Utilities (standalone)

All schemas are built with the zod v4 API (`zod/v4`).

| Symbol                     | Kind  | Description                                                                                                                                                |
| -------------------------- | ----- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `OBJECT_ID_SCHEMA`         | const | Zod schema that validates a 24-character hexadecimal MongoDB ObjectId string.                                                                              |
| `TObjectId`                | type  | `z.infer<typeof OBJECT_ID_SCHEMA>`                                                                                                                         |
| `SEMVER_SCHEMA`            | const | Zod schema that validates and transforms a semver string into a `SemVer` instance.                                                                         |
| `ZOD_OBJECT_SCHEMA`        | const | Zod schema that validates a value is a `ZodObject` instance.                                                                                               |
| `TZodObjectSchema`         | type  | `z.infer<typeof ZOD_OBJECT_SCHEMA>`                                                                                                                        |
| `JSON_SERIALIZABLE_SCHEMA` | const | Recursive Zod schema accepting any JSON-serializable value.                                                                                                |
| `TJSONSerializable`        | type  | `string \| number \| boolean \| null \| TJSONSerializable[] \| { [key: string]: TJSONSerializable }`                                                       |
| `JSON_OBJECT_SCHEMA`       | const | Zod schema for a `Record<string, TJSONSerializable>`.                                                                                                      |
| `JSON_DATE_SCHEMA`         | const | Zod schema that parses an ISO date string into a `Date`. Does not reject `Invalid Date` — chain `.refine(d => !isNaN(d.getTime()))` for strict validation. |

---

### Retry (standalone)

| Symbol                      | Kind      | Description                                                                                                                       |
| --------------------------- | --------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `WithRetry<T>(fn, config?)` | function  | Wraps an async function with exponential backoff and ±20% jitter. Default: 3 retries, 1 s initial delay, 30 s cap, ×2 multiplier. |
| `IRetryConfig`              | interface | Options: `maxRetries`, `initialDelay`, `maxDelay`, `backoffMultiplier`, `onError` (return `false` to abort early).                |

## Development

Run these from the repository root:

```bash
yarn install
yarn build
yarn lint
yarn test
yarn format:check
```

## License

MIT — See [LICENSE](./LICENSE) for details.
