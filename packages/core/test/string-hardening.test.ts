import { describe, expect, it } from 'vitest';

import { AssertSecureUri, LineSplitter, Slugify, StripHTML } from '../src/index.js';

function elapsed(run: () => void): number {
	const start = performance.now();
	run();
	return performance.now() - start;
}

describe('long input', () => {
	it.each([' ', '-', '_'])('Slugify stays fast for a long run of %j', (separator) => {
		let result = '';
		expect(elapsed(() => (result = Slugify(`a${separator.repeat(100_000)}b`)))).toBeLessThan(1000);
		expect(result).toBe('a-b');
	});

	it('StripHTML stays fast for many unclosed tags', () => {
		const input = '<'.repeat(100_000);
		let result = '';
		expect(elapsed(() => (result = StripHTML(input)))).toBeLessThan(1000);
		expect(result).toBe(input);
	});

	it('keeps the results of Slugify and StripHTML', () => {
		expect(Slugify('  __Hello,  World--  ')).toBe('hello-world');
		expect(Slugify(' a b ', '')).toBe('ab');
		expect(Slugify(' a b ', '+')).toBe('a+b');
		expect(StripHTML('<<a>b<c<d>e>f<')).toBe('be>f<');
	});
});

describe('LineSplitter and surrogate pairs', () => {
	const [high, low] = ['\uD83D', '\uDE00'];

	it('does not split a pair that arrives in two chunks', () => {
		const splitter = new LineSplitter({ maxLineLength: 2 });
		expect(splitter.Push(`a${high}`)).toEqual([]);
		expect(splitter.Push(`${low}\n`)).toEqual([{ text: 'a', truncated: true }]);
	});

	it('keeps a half pair that is never completed', () => {
		const splitter = new LineSplitter();
		splitter.Push(high);
		splitter.Push('');
		expect(splitter.Flush()).toEqual({ text: high, truncated: false });
		expect(splitter.Flush()).toBeUndefined();
	});
});

const refuse = (message: string): never => {
	throw new Error(message);
};

describe('blockPrivateHosts and non-public ranges', () => {
	const check = (uri: string): URL =>
		AssertSecureUri.uri(uri, {
			allowedSchemes: ['redis', 'https'],
			blockPrivateHosts: true,
			onInvalidUri: refuse,
		});

	it.each([
		'100.64.0.1',
		'100.100.100.200',
		'192.0.0.8',
		'192.0.2.1',
		'192.88.99.1',
		'198.18.0.1',
		'198.51.100.1',
		'203.0.113.1',
		'224.0.0.1',
		'239.255.255.250',
		'240.0.0.1',
		'255.255.255.255',
		'[64:ff9b::a9fe:a9fe]',
		'[64:ff9b::7f00:1]',
		'[64:ff9b:1::a00:1]',
		'[2002:7f00:1::]',
		'[2002:a00:1::1]',
		'[::127.0.0.1]',
		'[::8.8.8.8]',
		'[::ffff:0:127.0.0.1]',
		'[fec0::1]',
		'[ff02::1]',
		'[100::1]',
		'[2001:db8::1]',
		'[2001:2::1]',
		'[3fff::1]',
		'[5f00::1]',
	])('refuses %s', (host) => {
		expect(() => check(`https://${host}/`)).toThrow(/server-side request forgery/);
		expect(() => check(`redis://${host}:6379`)).toThrow(/server-side request forgery/);
	});

	it.each([
		'8.8.8.8',
		'100.63.255.255',
		'100.128.0.1',
		'192.0.1.1',
		'198.20.0.1',
		'223.255.255.255',
		'[2606:4700::1111]',
		'[64:ff9b::808:808]',
		'[2002:808:808::1]',
		'[::ffff:8.8.8.8]',
		'[::ffff:0:8.8.8.8]',
	])('accepts %s', (host) => {
		expect(() => check(`https://${host}/`)).not.toThrow();
		expect(() => check(`redis://${host}:6379`)).not.toThrow();
	});

	it.each(['2130706433', '127.1', '0x7f000001', '0177.0.0.1', '127.0.0.1.', '%31%32%37.0.0.1', '169.254.43518', '10.1'])(
		'refuses the numeric form %s with a non-special scheme',
		(host) => {
			expect(() => check(`redis://${host}:6379`)).toThrow(/server-side request forgery/);
		},
	);
});

describe('credentials in refused URIs', () => {
	const badUri = 'https://admin:hunter2@exa mple.com';

	it.each([
		['httpUri', AssertSecureUri.httpUri],
		['wsUri', AssertSecureUri.wsUri],
		['uri', AssertSecureUri.uri],
	])('%s does not pass them to onInvalidUri', (_name, assert) => {
		let received: (Error & { input?: unknown }) | undefined;
		let text = '';
		expect(() =>
			assert(badUri, {
				onInvalidUri: (message, cause) => {
					received = cause;
					text = message;
					throw new Error('refused');
				},
				onInsecure: refuse,
			}),
		).toThrow('refused');
		expect(received).toBeInstanceOf(TypeError);
		expect(received?.input).toBeUndefined();
		expect(`${text} ${received?.message} ${received?.stack} ${JSON.stringify(received)}`).not.toContain('hunter2');
	});

	it.each(['httpUri', 'wsUri', 'uri'] as const)('%s does not print a user name read as a scheme', (name) => {
		let text = '';
		const record = (message: string): never => {
			text = message;
			throw new Error('refused');
		};
		expect(() => AssertSecureUri[name]('admin:hunter2@db.example.com', { onInvalidUri: record, onInsecure: record })).toThrow('refused');
		expect(text).not.toMatch(/admin|hunter2/);
	});
});
