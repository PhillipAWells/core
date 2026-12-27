import { describe, it, expect } from 'vitest';

import { AssertSecureUri, AssertSecureUriError } from '../src/index.js';

describe('AssertSecureUri', () => {
	describe('httpUri', () => {
		it('should return parsed URL for valid HTTPS URI', () => {
			const url = AssertSecureUri.httpUri('https://api.example.com/graphql', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.href).toBe('https://api.example.com/graphql');
			expect(url.protocol).toBe('https:');
		});

		it('should allow HTTP for localhost', () => {
			const url = AssertSecureUri.httpUri('http://localhost:3000/graphql', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.protocol).toBe('http:');
			expect(url.hostname).toBe('localhost');
		});

		it('should allow HTTP for 127.0.0.1', () => {
			const url = AssertSecureUri.httpUri('http://127.0.0.1:3000/graphql', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.protocol).toBe('http:');
			expect(url.hostname).toBe('127.0.0.1');
		});

		it('should allow HTTP for [::1]', () => {
			const url = AssertSecureUri.httpUri('http://[::1]:3000/graphql', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.protocol).toBe('http:');
			// URL.hostname for IPv6 includes or excludes brackets depending on the runtime
			expect(['::1', '[::1]']).toContain(url.hostname);
		});

		it('should throw for malformed HTTP URI', () => {
			let thrownMessage = '';
			let thrownCause: unknown;

			try {
				AssertSecureUri.httpUri('not-a-url', {
					onInvalidUri: (message, cause) => {
						thrownMessage = message;
						thrownCause = cause;
						throw new Error(message);
					},
					onInsecure: () => {
						throw new Error('should not be called');
					},
				});
			} catch {
				// Expected
			}

			expect(thrownMessage).toContain('Invalid HTTP URI');
			expect(thrownCause).toBeDefined();
		});

		it('should throw an AssertSecureUriError with CALLBACK_DID_NOT_THROW when onInvalidUri does not throw', () => {
			let thrown: unknown;

			try {
				AssertSecureUri.httpUri('not-a-url', {
					// Violates the documented `never`-returning contract on purpose, to exercise the safeguard.
					onInvalidUri: () => undefined as never,
					onInsecure: () => {
						throw new Error('should not be called');
					},
				});
			} catch (error) {
				thrown = error;
			}

			expect(thrown).toBeInstanceOf(AssertSecureUriError);
			expect((thrown as AssertSecureUriError).Code).toBe(AssertSecureUriError.Code.CALLBACK_DID_NOT_THROW);
		});

		it('should throw for insecure HTTP to non-localhost', () => {
			let thrownMessage = '';

			try {
				AssertSecureUri.httpUri('http://api.example.com/graphql', {
					onInvalidUri: () => {
						throw new Error('should not be called');
					},
					onInsecure: (message) => {
						thrownMessage = message;
						throw new Error(message);
					},
				});
			} catch {
				// Expected
			}

			expect(thrownMessage).toContain('HTTPS');
		});

		describe('scheme gate', () => {
			const callbacks = (insecure: string[]) => ({
				onInvalidUri: (message: string): never => {
					throw new Error(`unexpected invalid: ${message}`);
				},
				onInsecure: (message: string): never => {
					insecure.push(message);
					throw new Error(message);
				},
			});

			it.each([
				['ftp://localhost', {}],
				['file://127.0.0.1/x', {}],
				['ws://localhost', {}],
				['ftp://10.0.0.1', { allowPrivateIpRanges: true }],
				['ftp://api.example.com', { allowInsecureHttp: true }],
				['file:///etc/passwd', { allowInsecureHttp: true }],
				['wss://api.example.com', { allowInsecureHttp: true }],
			])('should call onInsecure for %s with options %j', (uri, extra) => {
				const insecure: string[] = [];

				expect(() => AssertSecureUri.httpUri(uri, { ...callbacks(insecure), ...extra })).toThrow(/not allowed/);
				expect(insecure).toHaveLength(1);
			});

			it.each(['http://localhost', 'http://[::1]:3000', 'https://x'])('should still accept %s', (uri) => {
				const insecure: string[] = [];

				const url = AssertSecureUri.httpUri(uri, callbacks(insecure));

				expect(url.protocol).toMatch(/^https?:$/);
				expect(insecure).toHaveLength(0);
			});

			it('should still honor allowInsecureHttp for http:// URIs', () => {
				const insecure: string[] = [];

				const url = AssertSecureUri.httpUri('http://api.example.com/graphql', { ...callbacks(insecure), allowInsecureHttp: true });

				expect(url.protocol).toBe('http:');
				expect(insecure).toHaveLength(0);
			});
		});

		it('should preserve URL components', () => {
			const url = AssertSecureUri.httpUri('https://api.example.com:8443/graphql?debug=true', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.protocol).toBe('https:');
			expect(url.hostname).toBe('api.example.com');
			expect(url.port).toBe('8443');
			expect(url.pathname).toBe('/graphql');
			expect(url.search).toBe('?debug=true');
		});

		describe('default secure-by-default behavior (no opt-in options passed)', () => {
			it('should still reject insecure HTTP to a private IP range when allowPrivateIpRanges is not passed', () => {
				let thrownMessage = '';

				try {
					AssertSecureUri.httpUri('http://10.0.4.12:4318/v1/traces', {
						onInvalidUri: () => {
							throw new Error('should not be called');
						},
						onInsecure: (message) => {
							thrownMessage = message;
							throw new Error(message);
						},
					});
				} catch {
					// Expected
				}

				expect(thrownMessage).toContain('HTTPS');
			});

			it('should still reject insecure HTTP to a private IP range when allowPrivateIpRanges is explicitly false', () => {
				let thrownMessage = '';

				try {
					AssertSecureUri.httpUri('http://192.168.1.5/v1/traces', {
						onInvalidUri: () => {
							throw new Error('should not be called');
						},
						onInsecure: (message) => {
							thrownMessage = message;
							throw new Error(message);
						},
						allowPrivateIpRanges: false,
					});
				} catch {
					// Expected
				}

				expect(thrownMessage).toContain('HTTPS');
			});

			it('should still reject insecure HTTP to a non-localhost, non-private host when allowInsecureHttp is not passed', () => {
				let thrownMessage = '';

				try {
					AssertSecureUri.httpUri('http://api.example.com/graphql', {
						onInvalidUri: () => {
							throw new Error('should not be called');
						},
						onInsecure: (message) => {
							thrownMessage = message;
							throw new Error(message);
						},
					});
				} catch {
					// Expected
				}

				expect(thrownMessage).toContain('HTTPS');
			});

			it('should still reject insecure HTTP to a non-localhost, non-private host when allowInsecureHttp is explicitly false', () => {
				let thrownMessage = '';

				try {
					AssertSecureUri.httpUri('http://api.example.com/graphql', {
						onInvalidUri: () => {
							throw new Error('should not be called');
						},
						onInsecure: (message) => {
							thrownMessage = message;
							throw new Error(message);
						},
						allowInsecureHttp: false,
					});
				} catch {
					// Expected
				}

				expect(thrownMessage).toContain('HTTPS');
			});
		});

		describe('allowPrivateIpRanges opt-in', () => {
			it.each([
				['127.5.5.5', 'loopback (127.0.0.0/8)'],
				['10.0.4.12', '10.0.0.0/8'],
				['172.16.0.1', '172.16.0.0/12 (low bound)'],
				['172.31.255.255', '172.16.0.0/12 (high bound)'],
				['192.168.1.5', '192.168.0.0/16'],
			])('should allow HTTP for private IP %s (%s) when allowPrivateIpRanges is true', (host) => {
				const url = AssertSecureUri.httpUri(`http://${host}:4318/v1/traces`, {
					onInvalidUri: () => {
						throw new Error('should not be called');
					},
					onInsecure: () => {
						throw new Error('should not be called');
					},
					allowPrivateIpRanges: true,
				});

				expect(url.protocol).toBe('http:');
				expect(url.hostname).toBe(host);
			});

			it('should NOT allow HTTP for a public IP even when allowPrivateIpRanges is true', () => {
				let thrownMessage = '';

				try {
					AssertSecureUri.httpUri('http://8.8.8.8/v1/traces', {
						onInvalidUri: () => {
							throw new Error('should not be called');
						},
						onInsecure: (message) => {
							thrownMessage = message;
							throw new Error(message);
						},
						allowPrivateIpRanges: true,
					});
				} catch {
					// Expected
				}

				expect(thrownMessage).toContain('HTTPS');
			});

			it('should NOT allow HTTP for a public hostname even when allowPrivateIpRanges is true', () => {
				let thrownMessage = '';

				try {
					AssertSecureUri.httpUri('http://api.example.com/v1/traces', {
						onInvalidUri: () => {
							throw new Error('should not be called');
						},
						onInsecure: (message) => {
							thrownMessage = message;
							throw new Error(message);
						},
						allowPrivateIpRanges: true,
					});
				} catch {
					// Expected
				}

				expect(thrownMessage).toContain('HTTPS');
			});

			it('172.15.255.255 is just outside 172.16.0.0/12 and should still be rejected', () => {
				let thrownMessage = '';

				try {
					AssertSecureUri.httpUri('http://172.15.255.255/v1/traces', {
						onInvalidUri: () => {
							throw new Error('should not be called');
						},
						onInsecure: (message) => {
							thrownMessage = message;
							throw new Error(message);
						},
						allowPrivateIpRanges: true,
					});
				} catch {
					// Expected
				}

				expect(thrownMessage).toContain('HTTPS');
			});

			it('172.32.0.0 is just outside 172.16.0.0/12 and should still be rejected', () => {
				let thrownMessage = '';

				try {
					AssertSecureUri.httpUri('http://172.32.0.0/v1/traces', {
						onInvalidUri: () => {
							throw new Error('should not be called');
						},
						onInsecure: (message) => {
							thrownMessage = message;
							throw new Error(message);
						},
						allowPrivateIpRanges: true,
					});
				} catch {
					// Expected
				}

				expect(thrownMessage).toContain('HTTPS');
			});
		});

		describe('allowInsecureHttp opt-in', () => {
			it('should allow HTTP for any host when allowInsecureHttp is true', () => {
				const url = AssertSecureUri.httpUri('http://api.example.com/graphql', {
					onInvalidUri: () => {
						throw new Error('should not be called');
					},
					onInsecure: () => {
						throw new Error('should not be called');
					},
					allowInsecureHttp: true,
				});

				expect(url.protocol).toBe('http:');
				expect(url.hostname).toBe('api.example.com');
			});

			it('should still accept HTTPS when allowInsecureHttp is true (no behavior change for secure URIs)', () => {
				const url = AssertSecureUri.httpUri('https://api.example.com/graphql', {
					onInvalidUri: () => {
						throw new Error('should not be called');
					},
					onInsecure: () => {
						throw new Error('should not be called');
					},
					allowInsecureHttp: true,
				});

				expect(url.protocol).toBe('https:');
			});
		});
	});

	describe('wsUri', () => {
		it('should return parsed URL for valid WSS URI', () => {
			const url = AssertSecureUri.wsUri('wss://api.example.com/graphql', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.href).toBe('wss://api.example.com/graphql');
			expect(url.protocol).toBe('wss:');
		});

		it('should allow WS for localhost', () => {
			const url = AssertSecureUri.wsUri('ws://localhost:3000/graphql', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.protocol).toBe('ws:');
			expect(url.hostname).toBe('localhost');
		});

		it('should allow WS for 127.0.0.1', () => {
			const url = AssertSecureUri.wsUri('ws://127.0.0.1:3000/graphql', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.protocol).toBe('ws:');
			expect(url.hostname).toBe('127.0.0.1');
		});

		it('should allow WS for [::1]', () => {
			const url = AssertSecureUri.wsUri('ws://[::1]:3000/graphql', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.protocol).toBe('ws:');
			// URL.hostname for IPv6 includes or excludes brackets depending on the runtime
			expect(['::1', '[::1]']).toContain(url.hostname);
		});

		it('should throw for malformed WebSocket URI', () => {
			let thrownMessage = '';
			let thrownCause: unknown;

			try {
				AssertSecureUri.wsUri('not-a-url', {
					onInvalidUri: (message, cause) => {
						thrownMessage = message;
						thrownCause = cause;
						throw new Error(message);
					},
					onInsecure: () => {
						throw new Error('should not be called');
					},
				});
			} catch {
				// Expected to throw
			}

			expect(thrownMessage).toContain('Invalid WebSocket URI');
			expect(thrownCause).toBeDefined();
		});

		it('should throw an AssertSecureUriError with CALLBACK_DID_NOT_THROW when onInvalidUri does not throw', () => {
			let thrown: unknown;

			try {
				AssertSecureUri.wsUri('not-a-url', {
					// Violates the documented `never`-returning contract on purpose, to exercise the safeguard.
					onInvalidUri: () => undefined as never,
					onInsecure: () => {
						throw new Error('should not be called');
					},
				});
			} catch (error) {
				thrown = error;
			}

			expect(thrown).toBeInstanceOf(AssertSecureUriError);
			expect((thrown as AssertSecureUriError).Code).toBe(AssertSecureUriError.Code.CALLBACK_DID_NOT_THROW);
		});

		it('should throw for insecure WS to non-localhost', () => {
			let thrownMessage = '';

			try {
				AssertSecureUri.wsUri('ws://api.example.com/graphql', {
					onInvalidUri: () => {
						throw new Error('should not be called');
					},
					onInsecure: (message) => {
						thrownMessage = message;
						throw new Error(message);
					},
				});
			} catch {
				// Expected
			}

			expect(thrownMessage).toContain('WSS');
		});

		it('should preserve URL components for WSS', () => {
			const url = AssertSecureUri.wsUri('wss://api.example.com:8443/graphql?debug=true', {
				onInvalidUri: () => {
					throw new Error('should not be called');
				},
				onInsecure: () => {
					throw new Error('should not be called');
				},
			});

			expect(url.protocol).toBe('wss:');
			expect(url.hostname).toBe('api.example.com');
			expect(url.port).toBe('8443');
			expect(url.pathname).toBe('/graphql');
			expect(url.search).toBe('?debug=true');
		});
	});

	describe('classifyPrivateHost', () => {
		const kindOf = (hostname: string): string | undefined => AssertSecureUri.classifyPrivateHost(hostname)?.kind;

		it.each([
			['127.0.0.1', 'loopback'],
			['127.255.255.254', 'loopback'],
			['10.0.0.1', 'private'],
			['172.16.0.1', 'private'],
			['172.31.255.255', 'private'],
			['192.168.1.1', 'private'],
			['169.254.169.254', 'link-local'],
			['0.0.0.0', 'unspecified'],
		])('should classify IPv4 %s as %s', (hostname, kind) => {
			expect(kindOf(hostname)).toBe(kind);
		});

		it.each(['8.8.8.8', '172.15.0.1', '172.32.0.1', '192.169.0.1', '169.253.0.1', '1.1.1.1', '11.0.0.1'])(
			'should not classify public IPv4 %s',
			(hostname) => {
				expect(AssertSecureUri.classifyPrivateHost(hostname)).toBeUndefined();
			},
		);

		it('should not classify other DNS names, and fail closed for malformed IPv4 text', () => {
			expect(AssertSecureUri.classifyPrivateHost('example.com')).toBeUndefined();
			expect(AssertSecureUri.classifyPrivateHost('10.0.0.256')).toEqual({ hostname: '', kind: 'unclassifiable' });
			// The short form of 10.0.0.0
			expect(AssertSecureUri.classifyPrivateHost('10.0.0')?.kind).toBe('private');
		});

		it.each([
			['[::1]', 'loopback'],
			['[::]', 'unspecified'],
			['[fc00::1]', 'unique-local'],
			['[fd12:3456::1]', 'unique-local'],
			['[fe80::1]', 'link-local'],
			['[febf::1]', 'link-local'],
			['[fe80::1%eth0]', 'link-local'],
		])('should classify IPv6 %s as %s', (hostname, kind) => {
			expect(kindOf(hostname)).toBe(kind);
		});

		it('should not classify public IPv6 literals, including a full 8-group literal', () => {
			expect(AssertSecureUri.classifyPrivateHost('[2606:4700::1111]')).toBeUndefined();
			expect(AssertSecureUri.classifyPrivateHost('[2606:4700:85a3:8d3:1319:8a2e:370:7348]')).toBeUndefined();
		});

		it('should classify the former site-local [fec0::1] as private', () => {
			expect(kindOf('[fec0::1]')).toBe('private');
		});

		it.each(['[fbff::1]'])('should classify %s, outside global unicast, as reserved', (hostname) => {
			expect(kindOf(hostname)).toBe('reserved');
		});

		it('should classify an IPv4-mapped IPv6 address by its embedded IPv4 address (hex form, as URL emits)', () => {
			const details = AssertSecureUri.classifyPrivateHost('[::ffff:7f00:1]');
			expect(details).toEqual({ hostname: '[::ffff:7f00:1]', kind: 'loopback', embeddedIPv4: '127.0.0.1' });
			expect(AssertSecureUri.classifyPrivateHost('[::ffff:a00:1]')?.embeddedIPv4).toBe('10.0.0.1');
			expect(AssertSecureUri.classifyPrivateHost('[::ffff:c0a8:101]')?.kind).toBe('private');
			expect(AssertSecureUri.classifyPrivateHost('[::ffff:a9fe:a9fe]')?.kind).toBe('link-local');
		});

		it('should classify an IPv4-mapped IPv6 address written with an embedded dotted quad', () => {
			expect(AssertSecureUri.classifyPrivateHost('[::ffff:127.0.0.1]')?.kind).toBe('loopback');
			expect(AssertSecureUri.classifyPrivateHost('[0:0:0:0:0:ffff:192.168.0.1]')?.kind).toBe('private');
		});

		it('should not classify an IPv4-mapped address whose embedded IPv4 is public', () => {
			expect(AssertSecureUri.classifyPrivateHost('[::ffff:808:808]')).toBeUndefined();
		});

		it.each([
			'[1:2:3:4:5:6:7:8:9]',
			'[1:2:3:4:5:6:7]',
			'[1::2::3]',
			'[:::]',
			'[:1:2:3:4:5:6:7]',
			'[1:2:3:4:5:6:7::8]',
			'[gggg::1]',
			'[]',
			'[::1.2.3]',
			'[::1.2.3.999]',
			'[1.2.3.4::]',
			'[12345::1]',
		])('should fail closed (unclassifiable) for the malformed bracketed literal %s', (hostname) => {
			expect(kindOf(hostname)).toBe('unclassifiable');
		});

		it('should agree with how URL canonicalizes non-canonical IPv4 forms', () => {
			expect(AssertSecureUri.classifyPrivateHost(new URL('http://0x7f.1').hostname)?.kind).toBe('loopback');
			expect(AssertSecureUri.classifyPrivateHost(new URL('http://2130706433').hostname)?.kind).toBe('loopback');
			expect(AssertSecureUri.classifyPrivateHost(new URL('http://[::ffff:127.0.0.1]').hostname)?.kind).toBe('loopback');
		});
	});

	describe('uri', () => {
		const forbidden = (name: string) => (): never => {
			throw new Error(`${name} should not be called`);
		};
		const throwing =
			(label: string) =>
			(message: string): never => {
				throw new Error(`${label}: ${message}`);
			};

		it('should default to allowing only http/https, rejecting plaintext http unless opted in', () => {
			expect(AssertSecureUri.uri('https://example.com/x', { onInvalidUri: forbidden('onInvalidUri') }).protocol).toBe('https:');
			expect(() => AssertSecureUri.uri('http://example.com', { onInvalidUri: throwing('invalid') })).toThrow(
				/invalid: .*plaintext scheme http:/,
			);
			expect(() => AssertSecureUri.uri('ftp://example.com', { onInvalidUri: throwing('invalid') })).toThrow(
				/invalid: .*scheme ftp: is not allowed/,
			);
		});

		it('should return the parsed URL, preserving components', () => {
			const url = AssertSecureUri.uri('https://example.com:8443/a/b?q=1', { onInvalidUri: forbidden('onInvalidUri') });
			expect(url.port).toBe('8443');
			expect(url.pathname).toBe('/a/b');
			expect(url.search).toBe('?q=1');
		});

		it('should call onInvalidUri with a cause for an unparsable URI', () => {
			let cause: unknown;
			expect(() =>
				AssertSecureUri.uri('not-a-url', {
					onInvalidUri: (message, err) => {
						cause = err;
						throw new Error(message);
					},
				}),
			).toThrow(/Invalid URI/);
			expect(cause).toBeInstanceOf(Error);
		});

		it('should honor a custom scheme allowlist, with or without trailing colon, case-insensitively', () => {
			const options = { allowedSchemes: ['NATS', 'tls:'], onInvalidUri: forbidden('onInvalidUri') };
			expect(AssertSecureUri.uri('nats://n:4222', options).protocol).toBe('nats:');
			expect(AssertSecureUri.uri('tls://n:4222', options).protocol).toBe('tls:');
			expect(AssertSecureUri.uri('NATS://n:4222', options).protocol).toBe('nats:');
		});

		it('should reject schemes outside a custom allowlist via onDisallowedScheme with the scheme', () => {
			let scheme = '';
			expect(() =>
				AssertSecureUri.uri('http://internal:4222', {
					allowedSchemes: ['nats:', 'tls:'],
					onInvalidUri: forbidden('onInvalidUri'),
					onDisallowedScheme: (message, received) => {
						scheme = received;
						throw new Error(message);
					},
				}),
			).toThrow(/not allowed/);
			expect(scheme).toBe('http:');
			for (const rejected of ['file:///etc/passwd', 'ftp://h', 'gopher://h', 'javascript:alert(1)', 'data:text/plain,hi']) {
				expect(() =>
					AssertSecureUri.uri(rejected, {
						allowedSchemes: ['nats:', 'tls:'],
						onInvalidUri: throwing('invalid'),
					}),
				).toThrow(/invalid: .*not allowed/);
			}
		});

		it('should not treat an allowed non-plaintext scheme as insecure', () => {
			expect(
				AssertSecureUri.uri('nats://plain:4222', {
					allowedSchemes: ['nats:'],
					onInvalidUri: forbidden('onInvalidUri'),
					onInsecure: forbidden('onInsecure'),
				}).protocol,
			).toBe('nats:');
		});

		it('should reject plaintext via onInsecure (even for localhost/private hosts) unless allowPlaintext is true', () => {
			for (const host of ['localhost', '127.0.0.1', '10.0.0.1', 'example.com']) {
				expect(() =>
					AssertSecureUri.uri(`http://${host}:4318`, {
						onInvalidUri: forbidden('onInvalidUri'),
						onInsecure: throwing('insecure'),
					}),
				).toThrow(/insecure: .*plaintext/);
			}
			expect(
				AssertSecureUri.uri('http://localhost:4318', {
					allowPlaintext: true,
					onInvalidUri: forbidden('onInvalidUri'),
					onInsecure: forbidden('onInsecure'),
				}).protocol,
			).toBe('http:');
		});

		it('should treat ws: as plaintext by default and honor a custom plaintextSchemes list', () => {
			expect(() =>
				AssertSecureUri.uri('ws://example.com', {
					allowedSchemes: ['wss:', 'ws:'],
					onInvalidUri: throwing('invalid'),
				}),
			).toThrow(/plaintext scheme ws:/);
			expect(() =>
				AssertSecureUri.uri('nats://example.com', {
					allowedSchemes: ['nats:', 'tls:'],
					plaintextSchemes: ['nats'],
					onInvalidUri: throwing('invalid'),
				}),
			).toThrow(/plaintext scheme nats:/);
		});

		it('should not block private hosts unless blockPrivateHosts is true', () => {
			expect(AssertSecureUri.uri('https://10.0.0.1', { onInvalidUri: forbidden('onInvalidUri') }).hostname).toBe('10.0.0.1');
			expect(
				AssertSecureUri.uri('https://[::1]', {
					blockPrivateHosts: false,
					onInvalidUri: forbidden('onInvalidUri'),
				}).protocol,
			).toBe('https:');
		});

		it('should block private/loopback/link-local hosts via onPrivateHost with details, without forcing HTTPS', () => {
			const seen: string[] = [];
			const options = {
				allowPlaintext: true,
				blockPrivateHosts: true,
				onInvalidUri: forbidden('onInvalidUri'),
				onPrivateHost: (message: string, details: { kind: string }): never => {
					seen.push(details.kind);
					throw new Error(message);
				},
			};
			for (const host of [
				'127.0.0.1',
				'10.1.2.3',
				'172.20.0.1',
				'192.168.0.9',
				'169.254.169.254',
				'0.0.0.0',
				'[::1]',
				'[fd00::1]',
				'[fe80::1]',
				'[::ffff:7f00:1]',
			]) {
				expect(() => AssertSecureUri.uri(`http://${host}:4318`, options)).toThrow(/blocked to prevent server-side request forgery/);
			}
			expect(seen).toEqual([
				'loopback',
				'private',
				'private',
				'private',
				'link-local',
				'unspecified',
				'loopback',
				'unique-local',
				'link-local',
				'loopback',
			]);
		});

		it('should mention the embedded IPv4 address in the message for a blocked IPv4-mapped host', () => {
			expect(() =>
				AssertSecureUri.uri('https://[::ffff:127.0.0.1]', {
					blockPrivateHosts: true,
					onInvalidUri: forbidden('onInvalidUri'),
					onPrivateHost: throwing('private'),
				}),
			).toThrow(/embedded IPv4 127\.0\.0\.1/);
		});

		it('should allow public IP literals and DNS names in blockPrivateHosts mode', () => {
			for (const host of ['8.8.8.8', '[2606:4700::1111]', 'collector.example.com']) {
				expect(
					AssertSecureUri.uri(`https://${host}`, {
						blockPrivateHosts: true,
						onInvalidUri: forbidden('onInvalidUri'),
						onPrivateHost: forbidden('onPrivateHost'),
					}).protocol,
				).toBe('https:');
			}
		});

		it('should fall back to onInvalidUri when a specific callback is omitted', () => {
			expect(() => AssertSecureUri.uri('ftp://h', { onInvalidUri: throwing('invalid') })).toThrow(/invalid: .*not allowed/);
			expect(() => AssertSecureUri.uri('http://h', { onInvalidUri: throwing('invalid') })).toThrow(/invalid: .*plaintext/);
			expect(() =>
				AssertSecureUri.uri('https://10.0.0.1', {
					blockPrivateHosts: true,
					onInvalidUri: throwing('invalid'),
				}),
			).toThrow(/invalid: .*private address/);
		});

		it('should check scheme before plaintext before private host', () => {
			const options = {
				allowedSchemes: ['http:'],
				blockPrivateHosts: true,
				onInvalidUri: forbidden('onInvalidUri'),
				onDisallowedScheme: throwing('scheme'),
				onInsecure: throwing('insecure'),
				onPrivateHost: throwing('private'),
			};
			expect(() => AssertSecureUri.uri('ftp://10.0.0.1', options)).toThrow(/^scheme:/);
			expect(() => AssertSecureUri.uri('http://10.0.0.1', options)).toThrow(/^insecure:/);
			expect(() => AssertSecureUri.uri('http://10.0.0.1', { ...options, allowPlaintext: true })).toThrow(/^private:/);
		});

		it.each([
			['onInvalidUri', 'not-a-url', {}],
			['onDisallowedScheme', 'ftp://h', { onDisallowedScheme: () => undefined as never }],
			['onInsecure', 'http://h', { onInsecure: () => undefined as never }],
			['onPrivateHost', 'https://10.0.0.1', { blockPrivateHosts: true, onPrivateHost: () => undefined as never }],
		])('should throw AssertSecureUriError(CALLBACK_DID_NOT_THROW) when %s returns normally', (name, uri, extra) => {
			let thrown: unknown;
			try {
				AssertSecureUri.uri(uri, { onInvalidUri: () => undefined as never, ...extra });
			} catch (error) {
				thrown = error;
			}
			expect(thrown).toBeInstanceOf(AssertSecureUriError);
			expect((thrown as AssertSecureUriError).Code).toBe(AssertSecureUriError.Code.CALLBACK_DID_NOT_THROW);
			expect((thrown as AssertSecureUriError).message).toContain(name);
		});

		it('should fall back to onInvalidUri for the no-throw guard when onDisallowedScheme is omitted', () => {
			expect(() => AssertSecureUri.uri('ftp://h', { onInvalidUri: () => undefined as never })).toThrow(AssertSecureUriError);
		});
	});

	describe('onInsecure returning normally', () => {
		const noop = (): never => undefined as never;
		const expectNoThrowGuard = (fn: () => unknown): void => {
			let thrown: unknown;
			try {
				fn();
			} catch (error) {
				thrown = error;
			}
			expect(thrown).toBeInstanceOf(AssertSecureUriError);
			expect((thrown as AssertSecureUriError).Code).toBe(AssertSecureUriError.Code.CALLBACK_DID_NOT_THROW);
		};

		it('httpUri throws CALLBACK_DID_NOT_THROW on the scheme-rejection path', () => {
			expectNoThrowGuard(() => AssertSecureUri.httpUri('ftp://example.com', { onInvalidUri: noop, onInsecure: noop }));
		});

		it('httpUri throws CALLBACK_DID_NOT_THROW on the plaintext path', () => {
			expectNoThrowGuard(() => AssertSecureUri.httpUri('http://example.com', { onInvalidUri: noop, onInsecure: noop }));
		});

		it('wsUri throws CALLBACK_DID_NOT_THROW', () => {
			expectNoThrowGuard(() => AssertSecureUri.wsUri('ws://example.com', { onInvalidUri: noop, onInsecure: noop }));
		});
	});
});
