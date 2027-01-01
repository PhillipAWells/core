import { readFileSync } from 'node:fs';
import { compare } from 'semver';
import { describe, expect, it } from 'vitest';

import { JSON_DATE_SCHEMA, SEMVER_SCHEMA, StableStringify } from '../src/index.js';

function load<T>(name: string): T {
	return JSON.parse(readFileSync(new URL(`../../../testdata/vectors/${name}.json`, import.meta.url), 'utf8')) as T;
}

describe('canonical-json vectors', () => {
	const { cases } = load<{ cases: { name: string; input: string; expected?: string }[] }>('canonical-json');
	const accepted = cases.filter((entry) => entry.expected !== undefined);

	it.each(accepted)('$name', ({ input, expected }) => {
		expect(StableStringify(JSON.parse(input))).toBe(expected);
	});
});

describe('iso8601 vectors', () => {
	const { cases } = load<{ cases: { unixMillis: number; text: string }[] }>('iso8601');

	it.each(cases)('$text', ({ unixMillis, text }) => {
		expect(new Date(unixMillis).toISOString()).toBe(text);
		expect(JSON_DATE_SCHEMA.parse(text).getTime()).toBe(unixMillis);
	});
});

describe('semver vectors', () => {
	const { versions, invalid, precedence } = load<{
		versions: { version: string; major: number; minor: number; patch: number; pre: string; build: string }[];
		invalid: string[];
		precedence: string[][];
	}>('semver');

	it.each(versions)('parses $version', ({ version, pre, build, ...numbers }) => {
		const parsed = SEMVER_SCHEMA.parse(version);
		expect(parsed).toMatchObject(numbers);
		expect(parsed.prerelease.join('.')).toBe(pre);
		expect(parsed.build.join('.')).toBe(build);
	});

	it.each(invalid)('rejects %j', (version) => {
		expect(SEMVER_SCHEMA.safeParse(version).success).toBe(false);
	});

	it('orders every pair of the precedence groups', () => {
		for (const [i, left] of precedence.entries()) {
			for (const [j, right] of precedence.entries()) {
				for (const a of left) for (const b of right) expect(compare(a, b), `${a} and ${b}`).toBe(Math.sign(i - j));
			}
		}
	});
});
