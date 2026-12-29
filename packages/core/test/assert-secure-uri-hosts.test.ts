import { describe, expect, it } from 'vitest';
import { AssertSecureUri } from '../src/index.js';

const fail = (message: string): never => {
	throw new Error(message);
};
const check = (uri: string): URL =>
	AssertSecureUri.uri(uri, {
		allowedSchemes: ['http', 'redis'],
		allowPlaintext: true,
		blockPrivateHosts: true,
		onInvalidUri: fail,
	});

const refused = [
	'localhost',
	'LocalHost',
	'localhost.',
	'api.localhost',
	'a.b.localhost.',
	'%6c%6fcalhost',
	'127.0.0.1',
	'127.0.0.1.',
	'2130706433',
	'0x7f000001',
	'0x7f.0.0.1',
	'017700000001',
	'0177.0.0.01',
	'127.1',
	'127.0.1',
	'0',
	'10.1',
	'0xc0.0xa8.1.1',
	'2852039166',
	'%31%32%37.0.0.1',
	'[::1]',
	'[0:0:0:0:0:0:0:1]',
	'[::ffff:127.0.0.1]',
	'[::ffff:7f00:1]',
	'[0:0:0:0:0:FFFF:10.0.0.1]',
	'[::ffff:a9fe:a9fe]',
];

describe.each(['http', 'redis'])('blockPrivateHosts with a %s URI', (scheme) => {
	it.each(refused)('refuses %s', (host) => {
		expect(() => check(`${scheme}://${host}:80/`)).toThrow('blocked');
	});

	it.each(['example.com', 'localhost.example.com', 'notlocalhost', '8.8.8.8', '134744072', '[::ffff:8.8.8.8]'])('accepts %s', (host) => {
		expect(check(`${scheme}://${host}/`)).toBeInstanceOf(URL);
	});
});

describe('the localhost exemption', () => {
	it('stays for httpUri and wsUri', () => {
		const options = { onInvalidUri: fail, onInsecure: fail };
		expect(AssertSecureUri.httpUri('http://localhost:3000/', options).hostname).toBe('localhost');
		expect(AssertSecureUri.wsUri('ws://127.1/', options).hostname).toBe('127.0.0.1');
	});
});

describe('input that cannot be classified', () => {
	it.each(['', '::1', '127.0.0.1:8080', 'user:hunter2@10.0.0.1', '[::1', 'hunter2 x'])('gives no hostname back for %j', (host) => {
		expect(AssertSecureUri.classifyPrivateHost(host)).toEqual({ hostname: '', kind: 'unclassifiable' });
	});

	const messageFor = (uri: string): string => {
		try {
			AssertSecureUri.uri(uri, {
				allowedSchemes: ['mailto', 'nats'],
				blockPrivateHosts: true,
				onInvalidUri: fail,
				onPrivateHost: (message, details) => fail(`${details.kind}|${details.hostname}|${message}`),
			});
		} catch (error) {
			return (error as Error).message;
		}
		return 'accepted';
	};

	it('blocks a URI without a host', () => {
		expect(messageFor('mailto:ops@10.0.0.1')).toBe(
			'unclassifiable||URI has no host to check, so it is blocked to prevent server-side request forgery.',
		);
	});

	it('blocks a host that cannot be classified, without repeating it', () => {
		expect(messageFor('nats://127.0.0.1%00')).toBe(
			'unclassifiable||URI host cannot be classified, so it is blocked to prevent server-side request forgery.',
		);
	});
});

describe('the URI length limit', () => {
	// Accepts nothing and returns nothing: each callback must throw, so this shows the guard
	const silent = (() => undefined) as unknown as (message: string) => never;
	const long = `https://example.com/${'a'.repeat(8192)}`;

	it.each([
		['httpUri', () => AssertSecureUri.httpUri(long, { onInvalidUri: silent, onInsecure: fail })],
		['wsUri', () => AssertSecureUri.wsUri(long, { onInvalidUri: silent, onInsecure: fail })],
		['uri', () => AssertSecureUri.uri(long, { onInvalidUri: silent })],
	])('holds in %s even if the callback returns', (_name, call) => {
		expect(call).toThrow('did not throw');
	});

	it('counts bytes of UTF-8, not characters', () => {
		// 2,000 astral characters are 8,000 bytes; 2,048 are 8,192 before the prefix
		expect(check(`http://example.com/${'\u{1f600}'.repeat(2000)}`)).toBeInstanceOf(URL);
		expect(() => check(`http://example.com/${'\u{1f600}'.repeat(2048)}`)).toThrow('longer than 8192 bytes');
		expect(() => check(`http://example.com/${'\u20ac'.repeat(2730)}`)).toThrow('longer than 8192 bytes');
	});
});

describe('input that is not a string, from an untyped caller', () => {
	const invalid = (message: string): never => {
		throw new Error(`invalid: ${message}`);
	};
	const entries: [string, (input: unknown) => URL][] = [
		['httpUri', (input) => AssertSecureUri.httpUri(input as string, { onInvalidUri: invalid, onInsecure: fail })],
		['wsUri', (input) => AssertSecureUri.wsUri(input as string, { onInvalidUri: invalid, onInsecure: fail })],
		['uri', (input) => AssertSecureUri.uri(input as string, { allowedSchemes: ['https', 'wss'], onInvalidUri: invalid })],
	];

	describe.each(entries)('%s', (name, call) => {
		const base = name === 'wsUri' ? 'wss://example.com/' : 'https://example.com/';

		it.each([undefined, null, Object.create(null) as unknown])('reports %j through onInvalidUri', (input) => {
			expect(() => call(input)).toThrow('invalid: ');
		});

		it('takes a URL, within the length limit', () => {
			expect(call(new URL(base)).href).toBe(base);
			expect(() => call(new URL(base + 'a'.repeat(8192)))).toThrow('longer than 8192 bytes');
		});
	});
});

describe('a zone identifier', () => {
	it('is left out of the hostname', () => {
		expect(AssertSecureUri.classifyPrivateHost('[fe80::1%hunter2]')).toEqual({ hostname: '[fe80::1]', kind: 'link-local' });
	});
});
