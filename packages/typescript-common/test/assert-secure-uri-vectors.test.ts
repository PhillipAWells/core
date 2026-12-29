import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { AssertSecureUri } from '../src/index.js';
import type { IAssertSecureUriOptions } from '../src/index.js';

// Cases shared with the Rust crate, at the root of the repository
function cases<TCase>(name: string): TCase[] {
	const file = new URL(`../../../testdata/vectors/${name}.json`, import.meta.url);
	return (JSON.parse(readFileSync(file, 'utf8')) as { cases: TCase[] }).cases;
}

interface IHostCase {
	readonly host: string;
	readonly class: string | null;
	readonly embeddedIPv4: string | null;
}

interface IUriCase {
	readonly uri: string;
	readonly policy: Partial<IAssertSecureUriOptions> & {
		readonly entry: 'http' | 'ws' | 'uri';
		readonly allowPrivateIpRanges?: boolean;
		readonly allowInsecureHttp?: boolean;
	};
	readonly outcome: string;
}

class Outcome extends Error {}

// The options that each entry point takes; anything else in a vector would be ignored unnoticed
const POLICY_OPTIONS = new Map([
	['http', ['allowPrivateIpRanges', 'allowInsecureHttp']],
	['ws', []],
	['uri', ['allowedSchemes', 'plaintextSchemes', 'allowPlaintext', 'blockPrivateHosts']],
]);
const OUTCOMES = new Set(['ok', 'invalid', 'too-long', 'disallowed-scheme', 'insecure', 'private-host', 'missing-host']);

function assertKnown({ policy, outcome }: IUriCase): void {
	const known = POLICY_OPTIONS.get(policy.entry);
	if (!known) throw new Error(`unknown entry: ${policy.entry}`);
	const option = Object.keys(policy).find((key) => key !== 'entry' && !known.includes(key));
	if (option !== undefined) throw new Error(`unknown policy option for ${policy.entry}: ${option}`);
	if (!OUTCOMES.has(outcome)) throw new Error(`unknown outcome: ${outcome}`);
}

const fail = (outcome: string): never => {
	throw new Outcome(outcome);
};

const onInvalidUri = (message: string): never => fail(message.includes('longer than') ? 'too-long' : 'invalid');

function run({ uri, policy }: IUriCase): URL {
	const { entry, ...options } = policy;
	if (entry === 'uri') {
		return AssertSecureUri.uri(uri, {
			...options,
			onInvalidUri,
			onDisallowedScheme: () => fail('disallowed-scheme'),
			onInsecure: () => fail('insecure'),
			// A URI without a host has a category of its own
			onPrivateHost: () => fail(new URL(uri).hostname === '' ? 'missing-host' : 'private-host'),
		});
	}
	// httpUri and wsUri report a scheme of another kind through onInsecure as well
	const schemes = entry === 'http' ? ['http:', 'https:'] : ['ws:', 'wss:'];
	const onInsecure = (): never => fail(schemes.includes(new URL(uri).protocol) ? 'insecure' : 'disallowed-scheme');
	return entry === 'http'
		? AssertSecureUri.httpUri(uri, { ...options, onInvalidUri, onInsecure })
		: AssertSecureUri.wsUri(uri, { onInvalidUri, onInsecure });
}

function outcomeOf(testCase: IUriCase): string {
	try {
		run(testCase);
		return 'ok';
	} catch (error) {
		if (error instanceof Outcome) return error.message;
		throw error;
	}
}

describe('private-hosts vectors', () => {
	it.each(cases<IHostCase>('private-hosts'))('classifies $host as $class', (testCase) => {
		const details = AssertSecureUri.classifyPrivateHost(testCase.host);

		expect({ class: details?.kind ?? null, embeddedIPv4: details?.embeddedIPv4 ?? null }).toEqual({
			class: testCase.class,
			embeddedIPv4: testCase.embeddedIPv4,
		});
		// What cannot be classified is never passed on, and neither is a zone identifier
		if (details) expect(details.hostname).toBe(details.kind === 'unclassifiable' ? '' : testCase.host.replace(/%.*\]$/, ']'));
	});
});

describe('secure-uri vectors', () => {
	it.each([
		[{ entry: 'ftp' }, 'ok', 'unknown entry'],
		[{ entry: 'ws', blockPrivateHosts: true }, 'ok', 'unknown policy option'],
		[{ entry: 'uri' }, 'accepted', 'unknown outcome'],
	])('refuses the vector %j with outcome %s', (policy, outcome, message) => {
		expect(() => assertKnown({ uri: '', policy, outcome } as IUriCase)).toThrow(message);
	});

	it.each(cases<IUriCase>('secure-uri').map((testCase) => ({ ...testCase, label: testCase.uri.slice(0, 60) })))(
		'$policy.entry $label gives $outcome',
		(testCase) => {
			assertKnown(testCase);
			expect(outcomeOf(testCase)).toBe(testCase.outcome);
		},
	);
});
