# TypeScript Core Utility Library

[![npm version](https://img.shields.io/npm/v/@pawells/core.svg)](https://www.npmjs.com/package/@pawells/core)
[![Node](https://img.shields.io/badge/node-%3E%3D22-brightgreen)](https://nodejs.org)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](./LICENSE)
[![Sponsor](https://img.shields.io/github/sponsors/PhillipAWells)](https://github.com/sponsors/PhillipAWells)

## Description

General-purpose TypeScript utility library organized into seven domain modules and a set of standalone modules. Everything is strongly typed and exported from a single entry point.

**Domain modules:** array, enum, error, function, object, string, time

**Standalone modules:** LRU cache, JSON sanitization, Zod schemas, retry and backoff, circuit breaker, single-flight, deadlines, token hashing and CRC-32C, secure URI checks, validation helpers

The package is ESM-only, supports Node.js 22 and later, also runs in browsers and mobile JavaScript engines (loading it needs no Node.js globals or modules; hashing strings needs `TextEncoder`), and ships with full TypeScript declarations and source maps.

## Requirements

- **Node.js**: >= 22.x
- **TypeScript**: optional; the declarations are built with 6.0. `@types/semver` is installed with the package, because the types of `SEMVER_SCHEMA` refer to `semver`
- **Module system**: ESM (`"type": "module"` — CommonJS is not supported)
- **Runtime dependencies**: `zod` (`^4.4.3`) and `semver` (`^7.8.1`) are installed automatically; neither is a peer dependency.
- **Web types**: the declarations use `AbortSignal`, `AbortController`, `URL` and `setTimeout`, so a TypeScript project needs the `DOM` lib or `@types/node`.
- **`URL`**: `AssertSecureUri` relies on a standards-compliant `URL`. The one built into React Native is not, so it may need a polyfill.

## Installation

Install the dev build. Without `@dev` you get an empty placeholder until the first release.

```bash
npm install @pawells/core@dev
# or
yarn add @pawells/core@dev
```

## Upgrading from @pawells/typescript-common (3.x)

`@pawells/core` is the new name of `@pawells/typescript-common`. Replace the dependency:

```bash
npm uninstall @pawells/typescript-common
npm install @pawells/core@dev
# or
yarn remove @pawells/typescript-common
yarn add @pawells/core@dev
```

Then replace the specifier in every import. There are no deep import paths, so only the package name changes:

```diff
-import { LRUCache } from '@pawells/typescript-common';
+import { LRUCache } from '@pawells/core';
```

Every 3.1.1 export is still there, and there are many new ones. These behaviours changed.

**Invalid sizes and counts now throw an `Error`.** Negative, fractional, `NaN` or non-number values are rejected for: `ArraySample` `n`, `ArrayChunk` `size`, `ArrayFlatten` `depth`, `LRUCache` `maxSize` (and so `Memoize`, `ObjectFilterCached` and `MapObjectCached` cache sizes), `PadString` `length`, `TruncateString` `maxLength`, `IsInputSafe` `maxLength`, `ElapsedTime` `maxUnits` and padding lengths, and `WithRetry` `maxRetries` (as a rejection). `Infinity` still means no limit.

**Other invalid arguments now throw too.** `ArrayRange` rejects `NaN`, an infinite step and an infinite range. `ElapsedTime` (constructor, `TotalMilliseconds`, `From`, `Format`, `FormatElapsedTime`) rejects `NaN` and infinite milliseconds. `WithRetry` rejects a negative or `NaN` `initialDelay`, `maxDelay` or `backoffMultiplier`, and an infinite `initialDelay` or `backoffMultiplier`. `Sleep` rejects a negative or `NaN` delay.

**Errors**

- `GetErrorMessage` appends the cause: `'fetch failed (caused by: connect ECONNREFUSED)'`. Cause messages can carry internal detail such as hosts, paths or queries, so do not show the result to end users unchecked; use `error.message` if you only want the outer message.
- `ObjectClone`, `TransformObject` and `ObjectHash` throw `ObjectUtilsError`, still an `Error`, with a `Code`.

**Keys and paths**

- A `/` no longer makes a key unsafe, so names such as URLs and file paths work with the path, merge, filter and flatten functions. `IsInputSafe` still rejects `/`, as in 3.x. `__proto__`, `constructor`, `prototype`, `..`, encoded and look-alike separators stay unsafe.
- `SanitizePropertyKey` also rejects keys that are dangerous after trimming, such as `' constructor '`.
- `SanitizeJsonSchema` and `ObjectFlatten` leave out unsafe keys, including schema properties named `constructor` or `prototype`.
- An own `__proto__` property is kept as an ordinary property, without changing the prototype, by `MapObject`, `FilterObject`, `ObjectPick`, `ObjectInvert`, `ObjectSortKeys` and `ObjectDiff`.
- `ObjectSetPropertyByPath` does not write into inherited objects.

**Arrays**

- `ArrayRange` includes every step before `end`: `ArrayRange(0, 9, 4)` is `[0, 4, 8]`.
- `ArrayIntersection` with a comparator or deep equality keeps the order and items of the first array.
- `ArrayGroupBy` and `ArrayCountBy` work with keys such as `constructor` and `__proto__`.
- A function given as a criteria value to `ArrayFilter` is a predicate, not a value to compare with.
- `ArraySortBy` calls the key function once per item.

**Objects**

- `ObjectEquals` compares maps, sets, typed arrays, array buffers, boxed primitives, `URL`, `URLSearchParams` and `Headers` by content, and errors by name, message and cause. Values of different kinds or classes are unequal, as are two different `WeakMap`, `WeakSet`, `WeakRef` or `Promise` instances. It handles cycles. This also affects `ArrayDifference`, `ArrayIntersection`, `ObjectDiff` and deep filtering.
- `ObjectFilter` matches own properties only, not inherited members or class getters; a filter with an unsafe key matches nothing; and a `Date`, `Map`, `Set` or `RegExp` is compared by content instead of matching any object.
- `ObjectMerge` merges only plain objects and arrays, and at the top level a plain object into an instance of your own class, which keeps its class. Everything else is taken whole from the source. A plain object or array no longer merges into the other kind; two arrays are concatenated.
- `ObjectMerge` drops dangerous keys at every depth and returns copies: the result shares no plain object or array with the target or the source.
- `ObjectClone` returns the text of ObjectId-shaped values (with `toHexString()`, or `_bsontype: 'ObjectId'`; plain data with only that field is cloned as an object) instead of throwing, and accepts a plain object with an own `constructor` property, dropping that property.
- `ObjectFlatten` keeps maps, sets, regular expressions and other built-ins as values, and throws `ObjectUtilsError` for circular input.
- `ObjectSortKeys` keeps symbol keys.
- `ObjectHasCircularReference` also looks inside maps and sets.
- `ObjectFilterCached`, `MapObjectCached` and `Memoize` no longer share results between different functions, or between values that only look alike as JSON (`NaN` and `null`, a date and its text). The cached variants no longer throw for `bigint` values, and do not cache class instances.
- A circular reference detector of your own (`ICircularReferenceDetector`) also needs `unmarkVisited`.

**Strings**

- `PadString` never pads beyond `length`.
- `CountOccurrences` returns 0 and `IsHexString` returns `false` for non-strings.
- Case-insensitive `StringEquals` compares non-strings as they are instead of throwing a `TypeError`.
- `FormatString` reads only the own properties of the parameters, so placeholders such as `{constructor}` stay unless the parameters define them.

**Slugs and case conversion**

> **Warning:** slugs, keys and other identifiers that you stored or published with 3.x may no longer match what 4.x produces from the same input. Before upgrading, check the places that look values up by a converted string, and migrate the stored values or keep them as they are instead of converting again.

| Call | 3.x | 4.x |
| ---- | --- | --- |
| `CamelCase('HELLO_WORLD')` | `hELLOWORLD` | `helloWorld` |
| `CamelCase('user ID')` | `userID` | `userId` |
| `PascalCase('HTTPServer')` | `HTTPServer` | `HttpServer` |
| `KebabCase('HTTPServer')` | `httpserver` | `http-server` |
| `KebabCase('user.name')` | `user.name` | `user-name` |
| `KebabCase("don't")` | `don't` | `don-t` |
| `SnakeCase('_private')` | `_private` | `private` |
| `SnakeCase('version2Beta')` | `version2beta` | `version2_beta` |
| `ScreamingSnakeCase('hello, world')` | `HELLO,_WORLD` | `HELLO_WORLD` |
| `Slugify('Café Münster')` | `caf-mnster` | `cafe-munster` |
| `Slugify('Straße in Łódź')` | `strae-in-d` | `strasse-in-lodz` |

- `CamelCase`, `PascalCase`, `KebabCase`, `SnakeCase` and `ScreamingSnakeCase` find words the way the Rust `heck` crate does: punctuation and symbols separate words and are dropped, including leading and trailing ones, and acronyms and digits have their own boundaries (see [String](#string)).
- `Slugify` treats every dash and the fraction slash as a word separator (`x—y` gave `xy` and now gives `x-y`).
- `Slugify` keeps the base letter of an accented character instead of removing the character, spells out `ß`, `æ`, `ø` and other Latin letters that do not decompose, and converts compatibility characters such as ligatures and full-width forms to plain ones.

**Retry**

- `WithRetry` never waits longer than `maxDelay`, jitter included.
- `WithRetry` rejects a `backoffMultiplier` below 1 on the exponential curve.
- `WithRetry` passes `fn` an `AbortSignal`; 3.x passed no argument. An `fn` with an optional first parameter now receives the signal there, so wrap it: `WithRetry(() => load())`.
- `IRetryConfig` takes a type argument for `fallback`, and `onError` receives a `TResolvedRetryConfig`, with every default applied. An option set to `undefined` uses its default.

**Time**

- `Stopwatch` does not count paused time. `Stop()` also stops a paused stopwatch, after which `Resume()` throws. Pausing twice keeps the first pause. Entries recorded after `Stop()` do not advance the elapsed time.
- `StopwatchEntry` takes an optional fourth argument, the paused time to exclude.
- `ElapsedTime` `time` is always `H:MM` and `timeWithSeconds` always `H:MM:SS`, with total hours; string labels work with both. `maxUnits` limits the number of fields, `showZeroValues` has no effect on them, and a unit missing from custom labels keeps the clock layout.
- `long` uses custom labels, and every format keeps its own label for units missing from `unitLabels`.
- `maxUnits: 0` means no limit of its own, so the limit of the format applies.

**Other**

- A delay beyond the timer limit (2^31 - 1 ms, about 24.8 days) is waited out in full by `Sleep`, `Debounce`, `Throttle` and `WithRetry`, instead of ending almost at once. `Sleep(Infinity)` ends only when its signal aborts.
- `JSON_DATE_SCHEMA` accepts only ISO 8601 dates in the extended format (`2024-01-15`, not `20240115`) and rejects everything else.
- `GetErrorMessage`, `Slugify`, `ObjectSortKeys`, `Sleep` and `Once` gained an optional parameter, so TypeScript no longer accepts them point-free where more arguments are passed, as in `names.map(Slugify)`. Write `names.map((name) => Slugify(name))`.
- `LRUCache` evicts an `undefined` key and refreshes an `undefined` value when it is read.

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
} from '@pawells/core';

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

All symbols are re-exported from the single package entry point `@pawells/core`. There are no supported deep import paths.

---

### Array

Functions for transforming, filtering, and querying arrays.

| Symbol                                                          | Kind            | Description                                                                                              |
| --------------------------------------------------------------- | --------------- | -------------------------------------------------------------------------------------------------------- |
| `ArrayChunk<T>(array, size)`                                    | function        | Splits an array into sub-arrays of `size`. Returns `[]` for null/undefined input or a size of 0. |
| `ArrayCompact<T>(array)`                                        | function        | Removes `null` and `undefined` elements, narrowing the return type to `T[]`.                             |
| `ArrayContains<T>(array, predicate)`                            | function        | Returns `true` if any element satisfies the predicate.                                                   |
| `ArrayCountBy<T, K>(array, keyFn)`                              | function        | Groups elements by key and returns a count map. Any key is safe, including `constructor` and `__proto__`. |
| `ArrayDifference<T>(a, b, options?)`                            | function        | Returns elements in `a` that are not in `b`. Supports custom comparator, deep equality, or key function. |
| `TArrayElement<A>`                                              | type            | Extracts the element type of an array type: `TArrayElement<string[]>` → `string`.                        |
| `ArrayFilter<T>(array, criteria)` | function | Filters by a predicate, or by a criteria object whose keys may use dot notation. A function as a criteria value is a predicate on that property; an array property matches when it contains the value. |
| `ArrayFlatten<T>(array, depth?)`                                | function        | Flattens a nested array to the given depth (default: all levels). |
| `ArrayGroupBy<T, K>(array, keyFn)`                              | function        | Groups elements by a derived key, returning a `Record<K, T[]>`. Any key is safe. |
| `ArrayIntersection<T>(a, b, options?)`                          | function        | Returns the elements of `a`, in their order, that are also in `b`. Supports comparator, deep equality, or key function. |
| `ArrayPartition<T>(array, predicate)`                           | function        | Splits into `[passing, failing]` — a typed tuple.                                                        |
| `ArrayRange(start, end, step?)` | function | Numbers from `start` up to, but not including, `end`. Returns `[]` if the step is 0 or points the wrong way; throws for `NaN`, an infinite step or an infinite range. |
| `ArraySample<T>(array, random?)` / `ArraySample<T>(array, n, random?)` | function | Returns one random element, or `n` random elements without repetition. |
| `ArrayShuffle<T>(array, random?, mutate?)` | function | Fisher-Yates shuffle. Returns a new array, or shuffles `array` itself when `mutate` is `true`. |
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
| `GetErrorMessage(error, options?)` | function | Returns the message of an `Error`, followed by `(caused by: ...)` if it has a cause; `String(value)` otherwise (`jsonStringifyObjects` gives JSON for objects). Never throws. Cause text may carry internal detail: do not show it to end users unchecked. |
| `GetErrorStack(error)`            | function | Returns `error.stack` for `Error` instances when defined; `undefined` otherwise. Never throws.                                                                                                          |
| `ToError(value)` | function | Returns `value` if it is an `Error`, otherwise a new `Error` with its text. Never throws. |
| `IsErrnoException(error)` | function | Type guard for an `Error` with a string `code`. |
| `IErrnoException` | interface | An `Error` with `code`, and optional `errno`, `path` and `syscall`. |
| `IGetErrorMessageOptions` | interface | `{ jsonStringifyObjects?: boolean }` |
| `CreateCodedErrorClass(codes, defaultCode?, options?)` | function | Creates a `BaseError` subclass with a frozen static `Code` and a `(message, { code?, cause? })` constructor. |
| `CreateCodedForeignErrorClass(base, codes, buildBaseArgs, defaultCode?)` | function | The same contract on top of another `Error` class. |
| `ClassifyNativeError(error, mappings, factory, defaultCode)` | function | Returns the error built for the first matching mapping. |
| `ObjectUtilsError` | class | Thrown by object utilities; `ObjectUtilsError.Code` lists the codes. |
| `OBJECT_UTILS_ERROR_CODES` | const | The codes of `ObjectUtilsError`. |
| `ICodedErrorOptions`, `ICodedErrorClass`, `ICreateCodedErrorClassOptions`, `TCodedErrorBaseClass` | types | Types of `CreateCodedErrorClass`. |
| `ICodedForeignErrorClass`, `TCodedForeignBaseClass`, `TCodedForeignArgsBuilder` | types | Types of `CreateCodedForeignErrorClass`. |
| `IClassifyNativeErrorMapping` | interface | `{ test, code, message?, rethrow? }` |
| `MakeValidate(assert)` | function | Turns an assertion function into a boolean type guard. |

---

### Function

Higher-order utilities for controlling function execution.

| Symbol                      | Kind     | Description                                                                                                                                          |
| --------------------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Compose(...fns)`           | function | Right-to-left function composition. Up to five type-safe overloads; falls back to untyped for more.                                                  |
| `Debounce<T>(fn, ms)`     | function | Returns a function that calls `fn` once `ms` milliseconds have passed since the last call. It has a `.cancel()` method. |
| `Memoize<T>(fn, keyFn?, maxCacheSize?)` | function | Caches results in an LRU cache (default size 1000), keyed by `keyFn` or by the arguments, with functions told apart by identity. |
| `Once<T>(fn, options?)` | function | Calls `fn` on the first invocation only and returns that result afterwards. If the first call throws, later calls rethrow the same error, unless `retryOnError` is set: then a throw or rejection allows another call, and a thenable result is returned as a `Promise`. |
| `IOnceOptions` | interface | `{ retryOnError?: boolean }` |
| `Pipe(...fns)`              | function | Left-to-right function composition. Up to five type-safe overloads.                                                                                  |
| `Sleep(ms, signal?)` | function | Returns a `Promise<void>` that resolves after `ms` milliseconds, or rejects when `signal` aborts. Long delays are waited out in full; `Infinity` waits until aborted. Rejects a negative or `NaN` delay. |
| `Throttle<T>(fn, ms, options?)` | function | Calls `fn` at most once per `ms` milliseconds, with one trailing call using the latest arguments (`trailing: false` drops it). `cancel()` discards a pending call. |
| `KeyedThrottle<K, TArgs>(fn, ms, options?)` | function | `Throttle` kept separately per key: the result and `fn` both take `(key, ...args)`; with `cancel(key?)` and `size`. |
| `IThrottleOptions` | interface | `{ trailing?: boolean }` |
| `TAnyFunction`              | type     | `(...args: any[]) => any`                                                                                                                            |
| `TAsyncFunction<T>`         | type     | `(...args: any[]) => Promise<T>`                                                                                                                     |
| `TConstructorFunction<T>`   | type     | `new (...args: never[]) => T`                                                                                                                        |

---

### Object

Utilities for cloning, diffing, picking, merging, hashing, and filtering plain objects.

| Symbol                                                 | Kind      | Description                                                                                           |
| ------------------------------------------------------ | --------- | ----------------------------------------------------------------------------------------------------- |
| `CreateCircularReferenceDetector()`                    | function  | Returns a detector with `markVisited`, `isVisited`, `unmarkVisited` and `clear`. |
| `CreateJsonCircularReplacer(placeholder?)`                         | function  | Returns a `JSON.stringify` replacer that replaces circular references with `'[Circular]'`.            |
| `FilterDangerousKeys<T>(obj)`                          | function  | Removes keys that could enable prototype pollution (`__proto__`, `constructor`, `prototype`).         |
| `FilterObject<T>(obj, predicate)`                      | function  | Returns a `Partial<T>` containing only the properties for which `predicate` returns `true`.           |
| `IsInputSafe(input, maxLength?)`                       | function  | Returns `false` for strings longer than `maxLength` (default 10000) or containing a `/`, path traversal, null byte or BOM patterns; otherwise `true`. |
| `IsObject(item)`                                       | function  | Type guard — returns `true` if `item` is a plain object (not `null`, not an array).                   |
| `IsPropertyKeySafe(key)`                               | function  | Returns `true` if `key` is safe to use as a property name (no prototype-pollution risk).              |
| `IsPropertyPathSafe(path)`                             | function  | Returns `true` if every segment of a dot-notation path is safe.                                       |
| `ObjectClone<T>(obj)`                                  | function  | Deep-clones primitives, arrays, dates and plain objects, dropping dangerous and symbol keys. Throws on circular references and other object types. |
| `ObjectDiff(a, b)`                                     | function  | Returns an `IObjectDiffResult` describing added, removed, and changed keys.                           |
| `ObjectEquals(a, b)`                                   | function  | Deep equality by kind, including dates, regular expressions, maps, sets, typed arrays, array buffers, URLs, headers and errors. Handles cycles; different classes are unequal. |
| `ObjectFilter<T>(object, filter, options?)`            | function  | Returns `true` if `object` matches all key/value pairs in `filter`.                                   |
| `ObjectFilterCached<T>(options?)`                      | function  | Returns a filter function that caches results by the content of the filter and object; functions are told apart by identity. Cycles, class instances and accessors are not cached. |
| `ObjectFlatten(obj, separator?, options?)` | function | Flattens a nested object to dot-notation keys, leaving out unsafe keys. `maxDepth` limits the levels; `onCollision: 'throw'` rejects two paths with the same key. Circular input throws `ObjectUtilsError` (`CIRCULAR_REFERENCE`). |
| `IObjectFlattenOptions` | interface | `{ maxDepth?: number; onCollision?: 'overwrite' \| 'throw' }` |
| `ObjectFromKeyValuePairs<T>(entries)`                  | function  | Constructs a `Record<string, T>` from `[key, value]` pairs.                                           |
| `ObjectGetPropertyByPath<T>(obj, path, defaultValue?)` | function  | Reads a nested property by dot-notation path. Returns `defaultValue` (or `undefined`) on missing.     |
| `ObjectHash(obj, hashFunction?)`                       | function  | Returns a 16-character hash of `JSON.stringify(obj)`, so it depends on key order. Not cryptographic. |
| `ObjectHasCircularReference(obj)`                      | function  | Returns `true` if `obj` contains at least one circular reference.                                     |
| `ObjectInvert<T>(obj)`                                 | function  | Swaps keys and values, returning a new object.                                                        |
| `MapObjectCached<T>(options?)`                         | function  | Returns a map function that caches results by object content and by `mapperKey`, or by the mapper function itself if no key is given. |
| `ObjectMerge<T>(target, source)` | function | Returns a new object merging `source` into `target`: plain objects recurse and arrays concatenate; every other value is taken whole from `source`. An instance of your own class as `target` keeps its class when `source` is a plain object (private `#` fields cannot be copied). |
| `ObjectOmit<T, K>(obj, keys)`                          | function  | Returns a copy of `obj` with the specified keys removed.                                              |
| `ObjectPick<T, K>(obj, keys)`                          | function  | Returns a new object containing only the specified keys.                                              |
| `ObjectSetPropertyByPath<T>(obj, path, value)`         | function  | Sets a nested property by dot-notation path, creating intermediate objects as needed. Never throws: unsafe paths and properties that cannot be written are left alone.                 |
| `ObjectSortKeys<T>(object, options?)` | function | Returns a copy of `object` with keys sorted; `numeric: true` sorts keys that start with a number by that number, ahead of the others. Symbol keys are kept. |
| `IObjectSortKeysOptions` | interface | `{ numeric?: boolean }` |
| `StableStringify(value, options?)` | function | JSON text with object keys sorted, so equal content gives equal text. Data that came from JSON gives canonical JSON (RFC 8785), the same text as `canonical_json` of the Rust crate `pawells-core`, which refuses integers beyond `Number.MAX_SAFE_INTEGER`. Cycles, also through `toJSON`, become `circularPlaceholder` (`'[Circular]'`). Returns `undefined` and throws for `BigInt` where `JSON.stringify` would. |
| `IStableStringifyOptions` | interface | `{ circularPlaceholder?: string }` |
| `ObjectToKeyValuePairs<T>(obj)`                        | function  | Converts a `Record<string, T>` to `[key, value]` pairs.                                               |
| `SanitizePropertyKey(key)`                             | function  | Returns the trimmed key, or `undefined` if the key is dangerous before or after trimming. |
| `TransformObject<TInput, TOutput>(obj, transformer)`   | function  | Applies a transformation function to an object, returning a new object.                               |
| `MapObject<T>(obj, mapper)`                            | function  | Maps each property of `obj` through `mapper`, returning a new `Record`.                               |
| `IObjectDiffResult`                                    | interface | `{ added: Record<string, unknown>; removed: Record<string, unknown>; changed: Record<string, { from: unknown; to: unknown }> }` |
| `IObjectFilterOptions`                                 | interface | Options for `ObjectFilter`: `useDeepEqual`, `caseInsensitiveStrings`, `validatePaths`.                                               |
| `ICachedObjectFilterOptions`                           | interface | Options for `ObjectFilterCached`: `maxCacheSize`, plus the `IObjectFilterOptions` fields (`useDeepEqual`, `caseInsensitiveStrings`, `validatePaths`).                                                 |
| `ICachedObjectMapOptions`                              | interface | Options for `MapObjectCached`: `maxCacheSize`.                                                    |
| `ICircularReferenceDetector`                           | interface | Exposes `markVisited(obj)`, `isVisited(obj)`, `unmarkVisited(obj)` and `clear()` for circular-reference tracking.                          |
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

The five case conversions find words the same way, with the boundaries of the Rust `heck` crate:

- Anything but an alphabetic character (which includes circled letters), digit or combining mark separates words and is dropped.
- A word ends before a capital that follows a lower-case letter (`fooBar`), and the last capital of a run starts the next word when a lower-case letter follows it (`HTTPServer` is `HTTP`, `Server`).
- Digits stay with the word before them (`version2Beta` is `version2`, `Beta`; `version2beta` is one word).
- Unlike `heck`, a combining mark stays with its letter, so decomposed text splits like composed text.

`Slugify` decomposes its input (`String.prototype.normalize('NFKD')`, which the engine must provide) and removes combining marks, so `Café Münster` gives `cafe-munster`. Dashes of every kind and the fraction slash separate words (`x—y` gives `x-y`, `½ price` gives `1-2-price`). Latin letters that do not decompose are spelled out, in either case: `ß` as `ss`, `æ` as `ae`, `œ` as `oe`, `ø` as `o`, `đ` and `ð` as `d`, `ł` as `l`, `þ` as `th`, `ħ` as `h` and `ı` as `i`. No locale rules apply (`ü` gives `u`). Nothing else is transliterated: other letters, including all non-Latin scripts, are removed, so text in another script alone gives an empty slug.

| Symbol                                      | Kind     | Description                                                                                     |
| ------------------------------------------- | -------- | ----------------------------------------------------------------------------------------------- |
| `CamelCase(value)`                          | function | Converts a string to camelCase.                                                                 |
| `Capitalize(value)`                         | function | Uppercases the first character and leaves the rest unchanged. |
| `CountOccurrences(str, substr)`             | function | Counts non-overlapping occurrences of `substr` in `str`; 0 if either is empty or not a string. |
| `EscapeHTML(str)`                           | function | Replaces `&`, `<`, `>`, `"`, and `'` with HTML entities.                                        |
| `EscapeRegExp(str)` | function | Escapes regular expression metacharacters, for use outside character classes. |
| `EscapeNewlines(s)`                         | function | Replaces CR, LF and CRLF line breaks with a literal `\n`. |
| `FormatString(template, params)`            | function | Interpolates named or positional placeholders in a template string.                             |
| `IsBlankString(value)`                      | function | Returns `true` if the value is not a string, is empty or contains only whitespace. |
| `IsHexString(value)`                        | function | Returns `true` if the string is a valid hexadecimal string.                                     |
| `KebabCase(value)`                          | function | Converts a string to kebab-case.                                                                |
| `PadString(str, length, char?, padEnd?)`    | function | Pads `str` to `length` with `char`, on the end or the start; the padding is cut to fit. |
| `PascalCase(value)`                         | function | Converts a string to PascalCase.                                                                |
| `Pluralize(word, count, plural?)`           | function | Returns the singular or plural form of a word based on `count`.                                 |
| `ReverseString(input)`                      | function | Reverses the characters in a string.                                                            |
| `ScreamingSnakeCase(value)`                 | function | Converts a string to SCREAMING_SNAKE_CASE.                                                      |
| `Slugify(input, separator?)` | function | A lower-case slug of the ASCII letters and digits of `input`, with words joined by `separator` (default `-`). Accented letters keep their base letter. |
| `LineSplitter` | class | Splits chunked text into lines: `Push(chunk)` returns the completed lines, `Flush()` the rest. Longer lines than `maxLineLength` (default 8192) are truncated and flagged. |
| `ILineSplitterOptions` | interface | `{ maxLineLength?: number }` |
| `ISplitLine` | interface | `{ text: string; truncated: boolean }` |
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
| `Stopwatch`                                 | class     | Records timestamped events: `Start()`, `Stop()`, `Pause()`, `Resume()`, `Click()`, `Lap()` and `Reset()`. Time spent paused or stopped is not counted. |
| `StopwatchEntry`                            | class     | A single stopwatch event: wall-clock `timestamp`, and `Elapsed` and `ElapsedTotal` without paused time. |
| `StopwatchError`                            | class     | Thrown by `Resume()` after `Stop()`. |
| `ITimeElapsedFormatOptions`                 | interface | Options for `ElapsedTime.Format()`: `negativeValueFormat`, `showZeroValues`, `maxUnits` and `unitLabels`. A unit missing from `unitLabels` keeps the label of the format. |
| `ITimeUnitValue`                            | interface | `{ unit: TTimeUnit; value: number }` — a single time unit with its numeric value.                                                                    |
| `IUnitLabelMap`                             | interface | Maps each `TTimeUnit` to a label string or a function of the value. |
| `TTimeElapsedFormats`                       | type      | `'concise' \| 'short' \| 'medium' \| 'long' \| 'mostSignificant' \| 'time' \| 'timeWithSeconds'`. `time` is `H:MM` and `timeWithSeconds` is `H:MM:SS`, with total hours. |
| `TTimeUnit`                                 | type      | `'week' \| 'day' \| 'hour' \| 'minute' \| 'second' \| 'millisecond'`                                                                                 |

---

### Hashing (standalone)

| Symbol | Kind | Description |
| ------ | ---- | ----------- |
| `Sha256(input)` | function | SHA-256 of a string (as UTF-8) or `Uint8Array`, as a 32-byte `Uint8Array`, synchronous in any runtime. A plain digest: not a password hash and not a MAC. |
| `Sha256Hex(input)` | function | The same as 64 lowercase hexadecimal characters. |
| `HashToken(token)` | function | `Sha256Hex` for strings only. |
| `Crc32c(input)` | function | CRC-32C (Castagnoli) checksum of a string (as UTF-8) or `Uint8Array`, as an unsigned 32-bit number. |

---

### Secure URI (standalone)

| Symbol | Kind | Description |
| ------ | ---- | ----------- |
| `AssertSecureUri.httpUri(uri, options)` | function | Requires `https:`, or `http:` for localhost. |
| `AssertSecureUri.wsUri(uri, options)` | function | Requires `wss:`, or `ws:` for localhost. |
| `AssertSecureUri.uri(uri, options)` | function | Allowed schemes, plaintext policy and, with `blockPrivateHosts`, refusal of non-public IP addresses and of `localhost` names. |
| `AssertSecureUri.classifyPrivateHost(hostname)` | function | The kind of a non-public IP address or `localhost` name, `unclassifiable` for text that is not a host, or `undefined` for a public address or any other name. |
| `IAssertSecureUriOptions`, `IPrivateHostDetails`, `TPrivateHostKind` | types | Types of the above. |
| `AssertSecureUriError` | class | Thrown if a failure callback returns instead of throwing. |
| `ASSERT_SECURE_URI_ERROR_CODES` | const | Its codes. |

Failures are reported through callbacks, which must throw. A URI longer than 8192 bytes (UTF-8) is reported through `onInvalidUri` without being parsed. `blockPrivateHosts` refuses non-public IP addresses, in any spelling: loopback, private, carrier-grade NAT (`100.64.0.0/10`), link-local, unique-local, multicast, broadcast and reserved ranges (the former IPv6 site-local `fec0::/10` counts as private), and IPv6 forms that carry one of them (mapped, translated, NAT64, 6to4). The IETF protocol block `2001::/23` is reserved too, Teredo (`2001::/32`) included, apart from the assignments in it that are globally reachable. It also refuses `localhost` and `*.localhost` (with or without a trailing dot), and it fails closed: a host that cannot be classified (among them a comma list such as `a.example,10.0.0.1`, any character in a name other than a letter, digit, hyphen or underscore, an empty label as in `a..b`, a bare `xn--` label and a zone identifier with other characters than letters, digits, `.`, `_`, `~` and `-`) and a URI without a host (`mailto:`, `urn:`, `file:///`) are refused through `onPrivateHost`, with the kind `unclassifiable` and an empty `hostname`. Other names are never resolved, so a name that resolves to a private address is not refused: this is not a complete protection against server-side request forgery.

Known difference from the Rust crate `pawells-core`: some names that break IDNA rules (invalid punycode such as the label `xn--a`, some names mixing in right-to-left labels, and characters newer than the runtime's Unicode data) are refused there, but here the result depends on the `URL` of the runtime and they may be treated as public names. None of them is an address.

---

### LRU Cache (standalone)

| Symbol           | Kind  | Description                                                                                                                                                                                                  |
| ---------------- | ----- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `LRUCache<K, V>` | class | Fixed-capacity Least Recently Used cache: `new LRUCache(maxSize, { ttlMs?, onEvict? })`. `get()` and `set(key, value, ttlMs?)` update recency. Also `has`, `delete`, `clear`, `size`, `peekOldestKey()` and `entries()`. `maxSize` is a positive integer or `Infinity`. Do not cache sensitive values such as tokens or PII. |
| `ILRUCacheOptions<K, V>` | interface | `ttlMs` is the default lifetime of an entry; `onEvict(key, value)` runs after the cache is updated, on capacity eviction and when an expired entry is removed or overwritten. |
| `LRUCacheError` | class | Thrown for an invalid `maxSize` or `ttlMs`; `LRUCacheError.Code` lists the codes. |
| `LRU_CACHE_ERROR_CODES` | const | `INVALID_MAX_SIZE`, `INVALID_TTL` |

---

### JSON Sanitization (standalone)

| Symbol                       | Kind     | Description                                                                                                                                                                          |
| ---------------------------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `SanitizeJsonSchema(schema)` | function | Recursively removes all keys that begin with `$`, and `__proto__`, `constructor` and `prototype`, from a plain object. Designed for stripping JSON Schema metadata before storage (e.g., MongoDB). Returns `Record<string, unknown>`. |

---

### Zod Utilities (standalone)

All schemas are built with Zod 4, imported from `zod`.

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
| `JSON_DATE_SCHEMA`         | const | Zod schema that parses an ISO 8601 date or date-time string in the extended format (`2024-01-15`, not `20240115`) into a `Date` and rejects anything else. |

---

### Retry (standalone)

| Symbol                      | Kind      | Description                                                                                                                       |
| --------------------------- | --------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `WithRetry<T>(fn, config?)` | function | Retries an async function with backoff and jitter, never waiting longer than `maxDelay`. `fn` receives an `AbortSignal` that aborts when `timeoutMs` passes or `signal` aborts; `signal` in the config stops the attempt, the backoff waits and further retries. Defaults: 3 retries, 1 s initial delay, 30 s cap, ×2 multiplier, ±20% jitter. |
| `IRetryConfig<T>` | interface | `maxRetries`, `initialDelay`, `maxDelay`, `backoffMultiplier`, `backoffStrategy` (`exponential` or `linear`), `jitterFactor`, `timeoutMs` (per attempt), `fallback` (value or function used once retries are exhausted) and `onError` (return `false` to abort early). |
| `TResolvedRetryConfig<T>` | type | The configuration passed to `onError`, with defaults applied. |
| `RetryTimeoutError` | class | An attempt exceeded `timeoutMs` (code `RETRY_ATTEMPT_TIMEOUT`, `TimeoutMs`). |
| `TRetryTimeoutErrorMetadata` | type | Metadata of `RetryTimeoutError`. |
| `ComputeBackoffDelay(attempt, options, random?)` | function | The delay before the retry after zero-based `attempt`, with jitter, from 0 to `maxDelay`. A `random` value that is not finite counts as 0.5, and any other is clamped to 0 to 1. |
| `IBackoffOptions` | interface | `initialDelay`, `maxDelay`, `backoffMultiplier` (at least 1; ignored by `linear`), `backoffStrategy`, `jitterFactor` (0 to 1) |
| `CircuitBreaker` | class | `Execute(fn, signal?)`, `State`, `CanExecute`, `RecordSuccess()`, `RecordFailure()`, `Reset()`. Defaults: opens after 5 failures, half-opens after 30 s, closes after 1 success. While half-open, `Execute` runs one probe at a time and refuses other calls as if open. A probe holds its slot until `fn` settles; aborting `signal` gives the call up without recording an outcome. Outcomes of calls that started before the circuit last opened or was reset are ignored. Reads `performance.now`, so changes of the system clock have no effect, or `Date.now` where that is missing. |
| `ICircuitBreakerOptions` | interface | `failureThreshold`, `resetTimeoutMs`, `successThreshold` (thresholds at least 1), `maxHalfOpenProbes` (default 1; `Infinity` for no limit) |
| `TCircuitState` | type | `'closed' \| 'open' \| 'halfOpen'` |
| `CircuitOpenError` | class | Thrown by `Execute` while the circuit is open, or half-open with every probe slot taken (code `CIRCUIT_OPEN`). |
| `KeyedInFlightCache<K, V>` | class | Shares one pending promise per key: `Run(key, factory)`, `IsInFlight(key)`, `Delete(key)`. With `persistSuccess`, successful results stay cached. |
| `IKeyedInFlightCacheOptions` | interface | `{ persistSuccess?: boolean }` |
| `RunWithCompositeDeadline(config)` | function | An `AbortController` that aborts after `min(perAttemptTimeoutMs × maxAttempts + 500, maxTotalBudgetMs)`, with `cleanup()`. Pass `overallController.signal` to `WithRetry` as `signal` to enforce it. |
| `TRunWithCompositeDeadlineConfig` | interface | `perAttemptTimeoutMs`, `maxAttempts`, `maxTotalBudgetMs` |

A half-open probe holds its slot until it settles, so bound a call that may never settle. An abort of the `signal` given to `Execute` records nothing. To count a timeout as a failure, make the function itself reject:

```typescript
// Rejects with RetryTimeoutError if loadData takes longer than 2 s, which the breaker records as a failure
await breaker.Execute(() => WithRetry(() => loadData(), { timeoutMs: 2000, maxRetries: 0 }));
```

```typescript
// Gives the call up without recording an outcome, for example when the user cancels
const controller = new AbortController();
const message = breaker.Execute(() => nextMessage(), controller.signal);
controller.abort();
await message.catch(() => {}); // rejects with the signal's reason
```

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
