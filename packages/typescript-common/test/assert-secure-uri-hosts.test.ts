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
