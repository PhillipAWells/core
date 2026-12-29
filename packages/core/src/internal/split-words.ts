/** A run of alphabetic characters, digits and combining marks that does not start with a mark. */
const SEGMENT = /(?!\p{M})[\p{Alphabetic}\p{N}][\p{Alphabetic}\p{M}\p{N}]*/gu;
/** A character with the combining marks that follow it. */
const UNIT = /\P{M}\p{M}*/gu;
const LOWER = /^\p{Lowercase}/u;
const UPPER = /^\p{Uppercase}/u;

type TLetterCase = 'lower' | 'upper' | undefined;

function letterCase(unit: string): TLetterCase {
	if (LOWER.test(unit)) return 'lower';
	return UPPER.test(unit) ? 'upper' : undefined;
}

/**
 * Splits text into words for the case conversions, with the word boundaries of the Rust `heck` crate:
 *
 * - anything but an alphabetic character (which includes circled letters), digit or combining mark
 *   separates words and is dropped;
 * - a word ends before an upper-case letter that follows a lower-case one (`fooBar`);
 * - the last capital of a run starts the next word when a lower-case letter follows it (`HTTPServer`);
 * - a digit or uncased letter keeps the case seen before it, so `v2Beta` splits after the `2` and
 *   `v2beta` does not split.
 *
 * Unlike `heck`, a combining mark stays with its letter, so decomposed text splits like composed text.
 *
 * @param value - The input string
 * @returns The words in their original case
 */
export function splitWords(value: string): string[] {
	const words: string[] = [];
	for (const [segment] of value.matchAll(SEGMENT)) {
		const units = segment.match(UNIT)!;
		let start = 0;
		/** Case of the last cased character of the word so far. */
		let previous: TLetterCase;
		for (let index = 0; index < units.length - 1; index++) {
			const own = letterCase(units[index]!);
			const current = own ?? previous;
			const next = letterCase(units[index + 1]!);
			let end: number | undefined;
			if (current === 'lower' && next === 'upper') end = index + 1;
			else if (previous === 'upper' && own === 'upper' && next === 'lower') end = index;

			if (end === undefined) {
				previous = current;
				continue;
			}
			words.push(units.slice(start, end).join(''));
			start = end;
			previous = undefined;
		}
		words.push(units.slice(start).join(''));
	}
	return words;
}
