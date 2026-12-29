/**
 * Any function signature.
 *
 * A type alias for functions accepting any arguments and returning any type.
 * Used throughout the function domain for function wrappers and utilities
 * that operate on generic functions without type-specific constraints.
 */
export type TAnyFunction = (...args: any[]) => any;
/**
 * Any async function signature.
 *
 * A type alias for async functions accepting any arguments and returning
 * a Promise of the specified generic type (default `void`).
 *
 * @template T - The resolved value type of the returned Promise (default `void`)
 */
export type TAsyncFunction<T = void> = (...args: any[]) => Promise<T>;
/**
 * Constructor function signature.
 *
 * A type alias for constructor functions that return an instance of the
 * specified generic type. Used for storing and referencing class constructors
 * generically (e.g., as Map keys for metadata). Do not use this type for code
 * paths that require instantiation with specific arguments; use type-specific
 * constructors or factory functions instead.
 *
 * @template T - The type of instance created by the constructor
 *
 * @example
 * ```typescript
 * class MyClass {}
 *
 * const ctor: TConstructorFunction<MyClass> = MyClass;
 * // Safe: storing as a key or type identity
 * const metadata = new Map<TConstructorFunction<MyClass>, string>();
 * metadata.set(ctor, 'MyClass metadata');
 * ```
 *
 * @remarks
 * This type uses `never[]` for constructor parameters to prevent accidental
 * instantiation without proper type-specific argument handling. Code that needs
 * to instantiate types should use type-specific constructors or factory functions.
 */
export type TConstructorFunction<T> = new (...args: never[]) => T;
