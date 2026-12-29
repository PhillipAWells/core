import { ObjectFilter } from '../object/filter.js';
/**
 * Async generator function that filters array elements based on a predicate and optional filter criteria.
 *
 * Yields only elements that pass both the optional validator function and the filter criteria object.
 * This is useful for streaming large datasets through memory-efficient async iteration.
 *
 * @template TObject The type of elements in the iterator
 * @template TArgs The type of filter criteria object (extends Record<string, unknown>)
 *
 * @param iterator - The async iterable to filter
 * @param args - Optional filter criteria object; if provided, only elements matching all criteria are yielded
 * @param validator - Optional predicate function returning true for elements to keep; called before filter criteria
 *
 * @returns {AsyncGenerator<TObject, void, unknown>} Async generator that yields filtered elements
 *
 * @remarks
 * Elements are evaluated one at a time without batching. The validator is applied first; if it rejects
 * an element, the filter criteria are not evaluated. If no args are provided, all elements (passing the
 * validator if present) are passed through unchanged.
 *
 * @example
 * async function* items() {
 *   yield { id: 1, status: 'active' };
 *   yield { id: 2, status: 'inactive' };
 *   yield { id: 3, status: 'active' };
 * }
 *
 * for await (const item of FilteredIterator(items(), { status: 'active' })) {
 *   console.log(item); // Only logs items with status: 'active'
 * }
 *
 * @example
 * for await (const item of FilteredIterator(items(), undefined, (obj) => obj.id > 1)) {
 *   console.log(item); // Only logs items with id > 1
 * }
 *
 * @throws {TypeError} if iterator is null or undefined
 */
export async function* FilteredIterator<TObject, TArgs extends Record<string, unknown>>(
	iterator: AsyncIterable<TObject>,
	args?: TArgs,
	validator?: (obj: TObject) => boolean,
): AsyncGenerator<TObject, void, unknown> {
	for await (const obj of iterator) {
		// Validate entity before filtering/yielding
		if (validator && !validator(obj)) continue;
		// If no filter args provided, pass through all events
		if (!args || typeof args !== 'object' || Object.keys(args).length === 0) {
			yield obj;
			continue;
		}
		// Apply filter criteria
		if (ObjectFilter(obj, args)) yield obj;
	}
}
