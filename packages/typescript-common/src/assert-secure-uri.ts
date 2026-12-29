import { CreateCodedErrorClass } from './error/base-error.js';

/**
 * Enumeration of `AssertSecureUri` internal-invariant error codes.
 *
 * - `CALLBACK_DID_NOT_THROW` — An `onInvalidUri`/`onInsecure` callback returned normally instead of
 *   throwing, violating its documented `never`-returning contract.
 * - `URL_PARSE_INVARIANT_VIOLATION` — `new URL(uri)` succeeded but the resulting value was
 *   unexpectedly `undefined`, an invariant that should be unreachable.
 */
export const ASSERT_SECURE_URI_ERROR_CODES = {
	CALLBACK_DID_NOT_THROW: 'CALLBACK_DID_NOT_THROW',
	URL_PARSE_INVARIANT_VIOLATION: 'URL_PARSE_INVARIANT_VIOLATION',
} as const;

/**
 * Concrete `BaseError` subclass for internal-invariant failures raised by {@link AssertSecureUri}
 * itself — never for ordinary caller-facing validation failures, which are always reported via the
 * caller-supplied `onInvalidUri`/`onInsecure` callbacks instead.
 *
 * @example
 * ```typescript
 * throw new AssertSecureUriError('onInvalidUri callback did not throw as expected', {
 *   code: AssertSecureUriError.Code.CALLBACK_DID_NOT_THROW
 * });
 * ```
 */
export class AssertSecureUriError extends CreateCodedErrorClass(
	ASSERT_SECURE_URI_ERROR_CODES,
	ASSERT_SECURE_URI_ERROR_CODES.CALLBACK_DID_NOT_THROW,
) {}

/**
 * Hostnames exempt from https:// / wss:// enforcement.
 * @internal
 */
const LOCALHOST_HOSTNAMES = new Set(['localhost', '127.0.0.1', '[::1]']);

/**
 * The longest URI, in bytes of UTF-8, that is parsed.
 * @internal
 */
const MAX_URI_BYTES = 8192;

/**
 * Whether the text of the input takes more than {@link MAX_URI_BYTES} bytes as UTF-8. Counted here,
 * so that no `TextEncoder` is needed. Untyped callers can pass other values than a string, such as a
 * `URL`; a value without a text is left for `URL` to refuse.
 * @internal
 */
function isTooLong(input: unknown): boolean {
	let text: string;
	try {
		text = typeof input === 'string' ? input : String(input);
	} catch {
		return false;
	}
	// Each UTF-16 code unit takes one to three bytes
	if (text.length > MAX_URI_BYTES) return true;
	if (text.length * 3 <= MAX_URI_BYTES) return false;
	let bytes = 0;
	for (const character of text) {
		const code = character.codePointAt(0) as number;
		if (code < 0x80) bytes += 1;
		else if (code < 0x800) bytes += 2;
		else bytes += code < 0x10000 ? 3 : 4;
	}
	return bytes > MAX_URI_BYTES;
}

/**
 * Determines whether a hostname is an IPv4 literal within one of the private/loopback ranges:
 * 127.0.0.0/8 (loopback), 10.0.0.0/8, 172.16.0.0/12, or 192.168.0.0/16 (RFC 1918).
 *
 * Used only when a caller opts in via `allowPrivateIpRanges` — never consulted by default.
 * @internal
 */
function isPrivateIPv4Address(hostname: string): boolean {
	const match = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(hostname);
	if (!match) return false;

	const octets = match.slice(1, 5).map(Number);
	if (octets.some((octet) => octet < 0 || octet > 255)) return false;

	const [first, second] = octets;
	if (first === 127) return true; // 127.0.0.0/8 (loopback)
	if (first === 10) return true; // 10.0.0.0/8 (private)
	if (first === 172 && second >= 16 && second <= 31) return true; // 172.16.0.0/12 (private)
	if (first === 192 && second === 168) return true; // 192.168.0.0/16 (private)
	return false;
}

/**
 * Category of a non-public host, as reported by
 * {@link AssertSecureUri.classifyPrivateHost} and passed to an `onPrivateHost` callback.
 *
 * - `loopback` — `127.0.0.0/8` or IPv6 `::1`.
 * - `private` — RFC 1918 IPv4 (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`) or the former IPv6
 *   site-local `fec0::/10`.
 * - `shared` — IPv4 `100.64.0.0/10` (carrier-grade NAT, also used by some cloud metadata services).
 * - `multicast` — IPv4 `224.0.0.0/4` or IPv6 `ff00::/8`.
 * - `broadcast` — IPv4 `255.255.255.255`.
 * - `reserved` — any other address that is not on the public internet: IPv4 `192.0.0.0/24` (bar the two
 *   public addresses in it), `192.0.2.0/24`, `192.88.99.0/24`, `198.18.0.0/15`, `198.51.100.0/24`,
 *   `203.0.113.0/24` and `240.0.0.0/4`; IPv6 addresses outside `2000::/3` that are not listed here,
 *   and `2001:db8::/32`, `3fff::/20` and `2001::/23` (Teredo included, bar the assignments in it that
 *   are globally reachable).
 * - `link-local` — IPv4 `169.254.0.0/16` (includes the cloud metadata address `169.254.169.254`) or IPv6 `fe80::/10`.
 * - `unique-local` — IPv6 `fc00::/7`.
 * - `unspecified` — IPv4 `0.0.0.0/8` or IPv6 `::` (routes to the local host on most platforms).
 * - `unclassifiable` — text that is not a host (a malformed address, an unbracketed IPv6 address, a
 *   host with a port, a comma list, a name with an empty label), or a URI without a host; reported so callers fail closed rather than letting
 *   what they cannot classify bypass the check.
 */
export type TPrivateHostKind =
	| 'loopback'
	| 'private'
	| 'shared'
	| 'link-local'
	| 'unique-local'
	| 'multicast'
	| 'broadcast'
	| 'reserved'
	| 'unspecified'
	| 'unclassifiable';

/**
 * Details about a host literal that {@link AssertSecureUri.classifyPrivateHost} classified as
 * private, loopback, link-local, or otherwise non-public.
 */
export interface IPrivateHostDetails {
	/**
	 * The hostname as supplied (IPv6 literals keep their brackets, as `URL.hostname` reports
	 * them), but without the zone identifier of an IPv6 literal. Empty when `kind` is `unclassifiable`: such text may hold credentials, so it is not
	 * passed on.
	 */
	readonly hostname: string;
	/** Which non-public category the host literal falls into. */
	readonly kind: TPrivateHostKind;
	/**
	 * For an IPv6 literal that carries an IPv4 address (IPv4-mapped `::ffff:0:0/96`, translated
	 * `::ffff:0:0:0/96`, NAT64 `64:ff9b::/96`, 6to4 `2002::/16` and IPv4-compatible `::/96`): that
	 * address in dotted-quad form, which was classified. Undefined for every other host.
	 */
	readonly embeddedIPv4?: string;
}

/**
 * Classifies four IPv4 octets against the non-public ranges. Returns `undefined` for a public address.
 * @internal
 */
function classifyIPv4Octets(octets: readonly number[]): TPrivateHostKind | undefined {
	const [first, second, third, fourth] = octets;
	if (first === 127) return 'loopback'; // 127.0.0.0/8
	if (first === 10) return 'private'; // 10.0.0.0/8
	if (first === 172 && second >= 16 && second <= 31) return 'private'; // 172.16.0.0/12
	if (first === 192 && second === 168) return 'private'; // 192.168.0.0/16
	if (first === 169 && second === 254) return 'link-local'; // 169.254.0.0/16
	if (first === 0) return 'unspecified'; // 0.0.0.0/8
	if (first === 100 && second >= 64 && second <= 127) return 'shared'; // 100.64.0.0/10
	if (first >= 224 && first <= 239) return 'multicast'; // 224.0.0.0/4
	if (octets.every((octet) => octet === 255)) return 'broadcast';
	if (first >= 240) return 'reserved'; // 240.0.0.0/4
	// 192.0.0.9 and 192.0.0.10 are public anycast addresses
	if (first === 192 && second === 0 && third === 0 && fourth !== 9 && fourth !== 10) return 'reserved';
	if (first === 192 && second === 0 && third === 2) return 'reserved'; // documentation
	if (first === 192 && second === 88 && third === 99) return 'reserved'; // former 6to4 relays
	if (first === 198 && (second === 18 || second === 19)) return 'reserved'; // benchmarking
	if (first === 198 && second === 51 && third === 100) return 'reserved'; // documentation
	if (first === 203 && second === 0 && third === 113) return 'reserved'; // documentation
	return undefined;
}

/**
 * Parses a dotted-quad IPv4 string into four octets, or `undefined` if it is not one.
 * @internal
 */
function parseIPv4Octets(text: string): number[] | undefined {
	const match = /^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(text);
	if (!match) return undefined;
	const octets = match.slice(1, 5).map(Number);
	return octets.some((octet) => octet > 255) ? undefined : octets;
}

/**
 * Expands an IPv6 literal (no brackets) into its eight 16-bit groups, resolving `::`
 * zero-compression and an optional trailing embedded dotted-quad. Returns `undefined` for any
 * text that is not a well-formed IPv6 address.
 *
 * Implemented here rather than with `node:net`, so that it runs outside Node.js.
 * @internal
 */
function expandIPv6Groups(address: string): number[] | undefined {
	if (address.length === 0 || !/^[0-9a-fA-F:.]+$/.test(address)) return undefined;

	const doubleColonIndex = address.indexOf('::');
	if (doubleColonIndex !== address.lastIndexOf('::')) return undefined; // more than one "::"

	const splitGroups = (text: string): string[] => (text.length > 0 ? text.split(':') : []);
	let head: string[];
	let tail: string[];
	if (doubleColonIndex === -1) {
		head = splitGroups(address);
		tail = [];
	} else {
		head = splitGroups(address.slice(0, doubleColonIndex));
		tail = splitGroups(address.slice(doubleColonIndex + 2));
	}

	// An embedded dotted-quad may only be the final group; it expands to two 16-bit groups.
	// A dotted-quad anywhere else fails the hex-group check below.
	const lastSegment = address.slice(address.lastIndexOf(':') + 1);
	let embeddedGroups: number[] = [];
	if (lastSegment.includes('.')) {
		const octets = parseIPv4Octets(lastSegment);
		// A leading zero is not part of the syntax, and some parsers read it as octal
		if (!octets || /(^|\.)0\d/.test(lastSegment)) return undefined;
		embeddedGroups = [(octets[0] << 8) | octets[1], (octets[2] << 8) | octets[3]];
		if (tail.length > 0) tail = tail.slice(0, -1);
		else head = head.slice(0, -1);
	}

	const parseHex = (group: string): number | undefined => (/^[0-9a-fA-F]{1,4}$/.test(group) ? parseInt(group, 16) : undefined);
	const headValues = head.map(parseHex);
	const tailValues = tail.map(parseHex);
	if (headValues.includes(undefined) || tailValues.includes(undefined)) return undefined;

	const explicitCount = headValues.length + tailValues.length + embeddedGroups.length;
	if (doubleColonIndex === -1) {
		return explicitCount === 8 ? [...(headValues as number[]), ...embeddedGroups] : undefined;
	}
	// "::" must stand in for at least one zero group.
	if (explicitCount > 7) return undefined;
	return [...(headValues as number[]), ...Array<number>(8 - explicitCount).fill(0), ...(tailValues as number[]), ...embeddedGroups];
}

/**
 * The IPv4 address that an IPv6 address carries, when it is one of the forms that a translator or
 * relay turns back into that IPv4 address.
 * @internal
 */
function carriedIPv4(groups: readonly number[]): number[] | undefined {
	const zero = (from: number, to: number): boolean => groups.slice(from, to).every((group) => group === 0);
	const octetsAt = (index: number): number[] => [
		groups[index] >> 8,
		groups[index] & 0xff,
		groups[index + 1] >> 8,
		groups[index + 1] & 0xff,
	];
	if (zero(0, 5) && groups[5] === 0xffff) return octetsAt(6); // ::ffff:0:0/96, mapped
	if (zero(0, 4) && groups[4] === 0xffff && groups[5] === 0) return octetsAt(6); // ::ffff:0:0:0/96, translated
	if (groups[0] === 0x64 && groups[1] === 0xff9b && zero(2, 6)) return octetsAt(6); // 64:ff9b::/96, NAT64
	if (groups[0] === 0x2002) return octetsAt(1); // 2002::/16, 6to4
	return undefined;
}

/**
 * Whether an address is in the part of `2001::/23`, set aside for IETF protocols, that is not on the
 * public internet: all of it, Teredo (`2001::/32`) included, but the assignments that IANA lists as
 * globally reachable.
 * @internal
 */
function isReservedProtocolAssignment(groups: readonly number[]): boolean {
	const [first, second, third] = groups;
	if (first !== 0x2001 || second >= 0x0200) return false;
	if (second === 3) return false; // 2001:3::/32, AMT
	// 2001:1::1, ::2 and ::3, anycast addresses
	if (second === 1 && groups.slice(2, 7).every((group) => group === 0) && groups[7] >= 1 && groups[7] <= 3) return false;
	if (second === 4 && third === 0x0112) return false; // 2001:4:112::/48, AS112
	const block = second & 0xfff0;
	return block !== 0x20 && block !== 0x30; // ORCHIDv2; drone identifiers
}

/**
 * Classifies the eight groups of an IPv6 address. Returns `undefined` for a public address.
 * @internal
 */
function classifyIPv6Groups(hostname: string, groups: readonly number[]): IPrivateHostDetails | undefined {
	const [first, second] = groups;
	if (groups.slice(0, 7).every((group) => group === 0)) {
		if (groups[7] === 1) return { hostname, kind: 'loopback' };
		if (groups[7] === 0) return { hostname, kind: 'unspecified' };
	}
	const carried = carriedIPv4(groups);
	if (carried) {
		const kind = classifyIPv4Octets(carried);
		return kind ? { hostname, kind, embeddedIPv4: carried.join('.') } : undefined;
	}
	// ::/96, IPv4-compatible: no longer in use, so never public
	if (groups.slice(0, 6).every((group) => group === 0)) {
		const embedded = [groups[6] >> 8, groups[6] & 0xff, groups[7] >> 8, groups[7] & 0xff];
		return { hostname, kind: classifyIPv4Octets(embedded) ?? 'reserved', embeddedIPv4: embedded.join('.') };
	}
	if ((first & 0xfe00) === 0xfc00) return { hostname, kind: 'unique-local' }; // fc00::/7
	if ((first & 0xffc0) === 0xfe80) return { hostname, kind: 'link-local' }; // fe80::/10
	if ((first & 0xffc0) === 0xfec0) return { hostname, kind: 'private' }; // fec0::/10, former site-local
	if ((first & 0xff00) === 0xff00) return { hostname, kind: 'multicast' }; // ff00::/8
	// Public unicast addresses are all in 2000::/3, less the parts kept for documentation and benchmarking
	const reserved =
		(first & 0xe000) !== 0x2000 ||
		(first === 0x2001 && second === 0x0db8) ||
		isReservedProtocolAssignment(groups) ||
		(first === 0x3fff && (second & 0xf000) === 0);
	return reserved ? { hostname, kind: 'reserved' } : undefined;
}

/**
 * The host as `URL` writes it for http, which settles percent-encoding, letter case and the decimal,
 * octal, hex and short forms of IPv4. Other schemes leave the host as typed, so it is done here.
 * Returns `undefined` for text that is not a host alone.
 * @internal
 */
function parseHost(hostname: string): string | undefined {
	// Characters that end the host or that `URL` drops, so that it would read something else
	if (/[/\\?#@:\s\p{Cc}]/u.test(hostname)) return undefined;
	try {
		return new URL(`http://${hostname}/`).hostname;
	} catch {
		return undefined;
	}
}

/**
 * Whether the host, as {@link parseHost} gives it, can be a host name or an IPv4 address: labels of
 * letters, digits, hyphens and underscores, none of them empty or a bare `xn--`, with at most one
 * trailing dot.
 * `URL` accepts more, such as a comma, which some clients read as a list of hosts.
 * @internal
 */
function isHostName(host: string): boolean {
	const labels = host.endsWith('.') ? host.slice(0, -1) : host;
	return labels.split('.').every((label) => label !== 'xn--' && /^[a-z0-9_-]+$/.test(label));
}

/**
 * The result for what cannot be classified. It never holds the input.
 * @internal
 */
function unclassifiable(): IPrivateHostDetails {
	return { hostname: '', kind: 'unclassifiable' };
}

/**
 * Classifies a host as a non-public address or a localhost name (`localhost` and anything under it,
 * with or without one trailing dot). No other name is looked at, and none is resolved. Text that is
 * not a host is `unclassifiable`.
 * @internal
 */
function classifyPrivateHost(hostname: string): IPrivateHostDetails | undefined {
	if (hostname.startsWith('[') && hostname.endsWith(']')) {
		// A zone identifier (`fe80::1%eth0`) does not affect the range, and is not passed on
		const [address, ...zone] = hostname.slice(1, -1).split('%');
		if (zone.length > 0 && !(zone.length === 1 && /^[A-Za-z0-9._~-]+$/.test(zone[0]))) return unclassifiable();
		const groups = expandIPv6Groups(address);
		return groups ? classifyIPv6Groups(`[${address}]`, groups) : unclassifiable();
	}

	const host = parseHost(hostname);
	if (host === undefined || !isHostName(host)) return unclassifiable();
	const name = host.endsWith('.') ? host.slice(0, -1) : host;
	if (name === 'localhost' || name.endsWith('.localhost')) return { hostname, kind: 'loopback' };
	const octets = parseIPv4Octets(host);
	const kind = octets ? classifyIPv4Octets(octets) : undefined;
	return kind ? { hostname, kind } : undefined;
}

/**
 * What is passed on about a URI that did not parse. The error of the runtime is not passed on, because
 * it can hold the whole URI, credentials included, in its message or in a property such as `input`.
 * @internal
 */
function parseFailure(error: unknown): TypeError {
	const failure = new TypeError('Invalid URL');
	const code = (error as { code?: unknown } | null)?.code;
	return typeof code === 'string' ? Object.assign(failure, { code }) : failure;
}

/**
 * The scheme as it can be shown in a message. Text such as `user:password@host`, without `//`,
 * parses with the user name as its scheme.
 * @internal
 */
function printableScheme(url: URL): string {
	return url.host === '' && url.pathname.includes('@') ? '(not shown)' : url.protocol;
}

function normalizeScheme(scheme: string): string {
	const lower = scheme.toLowerCase();
	return lower.endsWith(':') ? lower : `${lower}:`;
}

/**
 * Options for {@link AssertSecureUri.uri}.
 *
 * Only `onInvalidUri` is required. Each of `onDisallowedScheme`, `onInsecure` and `onPrivateHost`
 * falls back to `onInvalidUri` when omitted, so a caller that does not need distinct error types
 * can supply a single callback. Every callback must throw (`never`).
 */
export interface IAssertSecureUriOptions {
	/** Called if the URI is longer than 8192 bytes (UTF-8) or cannot be parsed; must throw. `cause` never holds the URI, which may carry credentials. */
	readonly onInvalidUri: (message: string, cause?: Error) => never;
	/**
	 * Schemes the URI may use, as `URL.protocol` values (`'https:'`) or bare names (`'https'`) —
	 * case-insensitive. Defaults to `['https:', 'http:']`.
	 */
	readonly allowedSchemes?: readonly string[];
	/** Called when the scheme is not in `allowedSchemes`; must throw. Falls back to `onInvalidUri`. */
	readonly onDisallowedScheme?: (message: string, scheme: string) => never;
	/**
	 * Schemes treated as plaintext transports, rejected via `onInsecure` unless `allowPlaintext` is
	 * `true`. Defaults to `['http:', 'ws:']`. A scheme that is allowed but not listed here (for
	 * example `nats:`) is never rejected as insecure.
	 */
	readonly plaintextSchemes?: readonly string[];
	/** When `true`, plaintext schemes are accepted. Defaults to `false`. */
	readonly allowPlaintext?: boolean;
	/** Called when a plaintext scheme is used and `allowPlaintext` is not `true`; must throw. Falls back to `onInvalidUri`. */
	readonly onInsecure?: (message: string) => never;
	/**
	 * When `true`, rejects non-public IP addresses, in any spelling (see {@link TPrivateHostKind}), and
	 * `localhost` names, via `onPrivateHost`. A URI without a host (`mailto:`, `urn:`, `file:///`) and
	 * a host that cannot be classified are refused too. Does not force HTTPS and does not resolve DNS,
	 * so other names that lead to a private address pass. Defaults to `false`.
	 */
	readonly blockPrivateHosts?: boolean;
	/** Called for a blocked private host; must throw. Falls back to `onInvalidUri`. */
	readonly onPrivateHost?: (message: string, details: IPrivateHostDetails) => never;
}

/**
 * Guards a `never`-returning callback: if it returns normally, throws
 * {@link AssertSecureUriError} instead of letting validation silently succeed.
 * @internal
 */
function callbackDidNotThrow(callbackName: string, cause?: Error): AssertSecureUriError {
	return new AssertSecureUriError(`${callbackName} callback did not throw as expected`, {
		code: AssertSecureUriError.Code.CALLBACK_DID_NOT_THROW,
		cause,
	});
}

/**
 * Checks that an endpoint URI uses an acceptable scheme and, optionally, host.
 *
 * - `httpUri` requires `https:`, or `http:` for localhost.
 * - `wsUri` requires `wss:`, or `ws:` for localhost.
 * - `uri` takes a list of allowed schemes, refuses plaintext ones unless allowed, and can refuse
 *   non-public IP addresses.
 * - `classifyPrivateHost` is the host classification behind that last check.
 *
 * All three refuse a URI longer than 8192 bytes (UTF-8) through `onInvalidUri`, without parsing it.
 *
 * Failures are reported through callbacks, which must throw, so that each caller raises its own
 * error type. Apart from `localhost` names, only IP addresses are classified: names are never
 * resolved, so a name that resolves to a private address is not refused. It is therefore not a
 * complete protection against server-side request forgery.
 *
 * @example
 * ```typescript
 * const url = AssertSecureUri.httpUri('https://api.example.com/', {
 *   onInvalidUri: (message, cause) => {
 *     throw new Error(message, { cause });
 *   },
 *   onInsecure: (message) => {
 *     throw new Error(message);
 *   },
 * });
 * ```
 */
export const AssertSecureUri = {
	/**
	 * Validates that an HTTP endpoint URI is secure. The scheme is checked first: only `https:` and
	 * `http:` are ever accepted, and any other scheme (`ftp:`, `file:`, `ws:`, ...) calls `onInsecure`,
	 * even for localhost, private ranges and `allowInsecureHttp`. `https:` always passes. `http:` passes
	 * only for localhost hosts (`localhost`, `127.0.0.1`, `[::1]`), or when an opt-in exemption applies.
	 * Callers that need other schemes use {@link AssertSecureUri.uri}.
	 *
	 * @param uri - The HTTP endpoint URI to validate
	 * @param options - Error constructor callbacks, plus opt-in exemptions from the HTTPS requirement
	 * @param options.onInvalidUri - Called if URI is malformed; must throw
	 * @param options.onInsecure - Called if the scheme is not `http:`/`https:`, or if URI uses http:// for non-localhost (and no exemption applies); must throw
	 * @param options.allowPrivateIpRanges - Opt-in. When `true`, also exempts RFC 1918 private IPv4
	 * ranges (10.0.0.0/8, 172.16.0.0/12, 192.168.0.0/16) and the 127.0.0.0/8 loopback range from the
	 * HTTPS requirement, in addition to the default localhost-only exemption. Defaults to `false` —
	 * existing callers that don't pass this option see no change in behavior. Intended for private-
	 * network deployments (e.g. a telemetry collector reachable only over an internal network) where
	 * plaintext HTTP to a non-localhost private address is an acceptable, deliberate choice.
	 * @param options.allowInsecureHttp - Opt-in. When `true`, unconditionally exempts this call from
	 * the HTTPS requirement for `http:` URIs — `onInsecure` is not invoked for any `http:` hostname (a
	 * non-http(s) scheme still calls `onInsecure`). Defaults to
	 * `false`. Intended for callers that have already made their own deliberate, informed decision to
	 * allow plaintext HTTP (e.g. gated behind their own explicit configuration flag) and want this
	 * function to stop re-enforcing HTTPS on top of that decision.
	 * @returns The parsed URL if validation passes
	 * @throws Whatever the invoked callback throws; an {@link AssertSecureUriError} with code
	 * `CALLBACK_DID_NOT_THROW` if a callback returns normally
	 *
	 * @example
	 * ```typescript
	 * const url = AssertSecureUri.httpUri('https://api.example.com/', {
	 *   onInvalidUri: (msg, cause) => { throw new Error(msg); },
	 *   onInsecure: (msg) => { throw new Error(msg); }
	 * });
	 * ```
	 *
	 * @example
	 * ```typescript
	 * // Opt-in: allow a telemetry collector reachable only over a private network.
	 * const url = AssertSecureUri.httpUri('http://10.0.4.12:4318/v1/traces', {
	 *   onInvalidUri: (msg, cause) => { throw new MyError(msg, { cause }); },
	 *   onInsecure: (msg) => { throw new MyError(msg); },
	 *   allowPrivateIpRanges: true
	 * });
	 * ```
	 */
	httpUri(
		uri: string,
		options: {
			onInvalidUri: (message: string, cause?: Error) => never;
			onInsecure: (message: string) => never;
			allowPrivateIpRanges?: boolean;
			allowInsecureHttp?: boolean;
		},
	): URL {
		if (isTooLong(uri)) {
			options.onInvalidUri(`Invalid HTTP URI: longer than ${MAX_URI_BYTES} bytes`);
			throw callbackDidNotThrow('onInvalidUri');
		}

		let parsed: URL | undefined;
		try {
			parsed = new URL(uri);
		} catch (error) {
			const causeError = parseFailure(error);
			options.onInvalidUri(`Invalid HTTP URI: ${causeError.message}`, causeError);
			// If onInvalidUri doesn't throw as its contract promises, safeguard here
			throw new AssertSecureUriError('onInvalidUri callback did not throw as expected', {
				code: AssertSecureUriError.Code.CALLBACK_DID_NOT_THROW,
				cause: causeError,
			});
		}

		// Type guard: ensure parsed is defined (should be, given try succeeded)
		if (!parsed) {
			throw new AssertSecureUriError('URL parsing unexpectedly failed', {
				code: AssertSecureUriError.Code.URL_PARSE_INVARIANT_VIOLATION,
			});
		}

		if (parsed.protocol !== 'https:' && parsed.protocol !== 'http:') {
			options.onInsecure(
				`HTTP endpoint must use https:// (or http:// for localhost/development); scheme ${printableScheme(parsed)} is not allowed. Use AssertSecureUri.uri for other schemes.`,
			);
			throw callbackDidNotThrow('onInsecure');
		}

		const isLocalhost = LOCALHOST_HOSTNAMES.has(parsed.hostname);

		const isAllowedPrivateIp = options.allowPrivateIpRanges === true && isPrivateIPv4Address(parsed.hostname);

		if (parsed.protocol !== 'https:' && !isLocalhost && !isAllowedPrivateIp && options.allowInsecureHttp !== true) {
			options.onInsecure(
				'HTTP endpoint requires HTTPS (https://) for secure token transmission. http:// is only permitted for localhost/development (or an allow-listed private network, if explicitly opted into). Configure a secure HTTPS endpoint for production.',
			);
			throw callbackDidNotThrow('onInsecure');
		}

		return parsed;
	},

	/**
	 * Validates that a WebSocket URI uses WSS (except for localhost variants, where WS is allowed).
	 * Every other scheme (including `http:` and `https:`) is rejected through `onInsecure`.
	 *
	 * @param uri - The WebSocket endpoint URI to validate
	 * @param options - Error constructor callbacks
	 * @param options.onInvalidUri - Called if URI is malformed; must throw
	 * @param options.onInsecure - Called if URI uses ws:// for non-localhost; must throw
	 * @returns The parsed URL if validation passes
	 * @throws Whatever the invoked callback throws; an {@link AssertSecureUriError} with code
	 * `CALLBACK_DID_NOT_THROW` if a callback returns normally
	 *
	 * @example
	 * ```typescript
	 * const url = AssertSecureUri.wsUri('wss://api.example.com/socket', {
	 *   onInvalidUri: (msg, cause) => { throw new Error(msg); },
	 *   onInsecure: (msg) => { throw new Error(msg); }
	 * });
	 * ```
	 */
	wsUri(
		uri: string,
		options: {
			onInvalidUri: (message: string, cause?: Error) => never;
			onInsecure: (message: string) => never;
		},
	): URL {
		if (isTooLong(uri)) {
			options.onInvalidUri(`Invalid WebSocket URI: longer than ${MAX_URI_BYTES} bytes`);
			throw callbackDidNotThrow('onInvalidUri');
		}

		let parsed: URL | undefined;
		try {
			parsed = new URL(uri);
		} catch (error) {
			const causeError = parseFailure(error);
			options.onInvalidUri(`Invalid WebSocket URI: ${causeError.message}`, causeError);
			// If onInvalidUri doesn't throw as its contract promises, safeguard here
			throw new AssertSecureUriError('onInvalidUri callback did not throw as expected', {
				code: AssertSecureUriError.Code.CALLBACK_DID_NOT_THROW,
				cause: causeError,
			});
		}

		// Type guard: ensure parsed is defined (should be, given try succeeded)
		if (!parsed) {
			throw new AssertSecureUriError('URL parsing unexpectedly failed', {
				code: AssertSecureUriError.Code.URL_PARSE_INVARIANT_VIOLATION,
			});
		}

		const isLocalhost = LOCALHOST_HOSTNAMES.has(parsed.hostname);
		const isWss = parsed.protocol === 'wss:';
		const isWsLocalhost = parsed.protocol === 'ws:' && isLocalhost;

		if (!isWss && !isWsLocalhost) {
			options.onInsecure(
				'WebSocket endpoint requires WSS (wss://) for secure token transmission. ws:// is only permitted for localhost/development. Configure a secure WSS endpoint for production.',
			);
			throw callbackDidNotThrow('onInsecure');
		}

		return parsed;
	},

	/**
	 * Validates a generic endpoint URI against a caller-defined scheme allowlist, an optional
	 * plaintext-transport policy, and an optional SSRF-oriented private-host block — without forcing
	 * HTTPS. Use this instead of {@link AssertSecureUri.httpUri} when the endpoint is not a plain HTTP or WebSocket
	 * HTTP endpoint or when the threat model is "server fetches a configured URL" rather than
	 * "client sends tokens to a URL".
	 *
	 * Checks run in this order, so the first failing rule decides which callback fires:
	 * 1. parse (`onInvalidUri`);
	 * 2. scheme allowlist (`onDisallowedScheme`);
	 * 3. plaintext-scheme policy (`onInsecure`);
	 * 4. private-host block, only when `blockPrivateHosts` is `true` (`onPrivateHost`).
	 *
	 * With no scheme options the allowlist is `['https:', 'http:']` and the plaintext set is
	 * `['http:', 'ws:']`, so `http:` URIs are rejected through `onInsecure` unless `allowPlaintext`
	 * is `true`. `https:` URIs always pass steps 2 and 3 under the defaults. An omitted
	 * `onDisallowedScheme`, `onInsecure` or `onPrivateHost` routes its message to `onInvalidUri`.
	 *
	 * @param uri - The URI to validate
	 * @param options - See {@link IAssertSecureUriOptions}
	 * @returns The parsed URL if validation passes
	 * @throws Whatever the invoked callback throws; an {@link AssertSecureUriError} with code
	 * `CALLBACK_DID_NOT_THROW` if a callback returns normally
	 *
	 * @example
	 * ```typescript
	 * // NATS-scheme-only (no HTTPS requirement, no host blocking).
	 * AssertSecureUri.uri('nats://nats.internal:4222', {
	 *   allowedSchemes: ['nats:', 'tls:'],
	 *   onInvalidUri: (msg, cause) => { throw new MyError(msg, { cause }); }
	 * });
	 * ```
	 *
	 * @example
	 * ```typescript
	 * // http/https collector endpoint: plaintext only when explicitly opted in, private hosts blocked.
	 * AssertSecureUri.uri(endpoint, {
	 *   allowPlaintext: config.allowInsecure,
	 *   blockPrivateHosts: !config.allowPrivateIps,
	 *   onInvalidUri: (msg, cause) => { throw new MyError(msg, { cause }); },
	 *   onInsecure: (msg) => { throw new MyInsecureError(msg); },
	 *   onPrivateHost: (msg, details) => { throw new MyPrivateHostError(msg); }
	 * });
	 * ```
	 */
	uri(uri: string, options: IAssertSecureUriOptions): URL {
		if (isTooLong(uri)) {
			options.onInvalidUri(`Invalid URI: longer than ${MAX_URI_BYTES} bytes`);
			throw callbackDidNotThrow('onInvalidUri');
		}

		let parsed: URL;
		try {
			parsed = new URL(uri);
		} catch (error) {
			const causeError = parseFailure(error);
			options.onInvalidUri(`Invalid URI: ${causeError.message}`, causeError);
			throw callbackDidNotThrow('onInvalidUri', causeError);
		}

		const allowedSchemes = (options.allowedSchemes ?? ['https:', 'http:']).map(normalizeScheme);
		if (!allowedSchemes.includes(parsed.protocol)) {
			const message = `URI scheme ${printableScheme(parsed)} is not allowed; expected one of: ${allowedSchemes.join(', ')}.`;
			if (options.onDisallowedScheme) options.onDisallowedScheme(message, parsed.protocol);
			else options.onInvalidUri(message);
			throw callbackDidNotThrow('onDisallowedScheme');
		}

		const plaintextSchemes = (options.plaintextSchemes ?? ['http:', 'ws:']).map(normalizeScheme);
		if (options.allowPlaintext !== true && plaintextSchemes.includes(parsed.protocol)) {
			const message = `URI uses plaintext scheme ${parsed.protocol}, which is not permitted. Use a secure scheme, or explicitly opt in to plaintext transport.`;
			if (options.onInsecure) options.onInsecure(message);
			else options.onInvalidUri(message);
			throw callbackDidNotThrow('onInsecure');
		}

		if (options.blockPrivateHosts === true) {
			const details = classifyPrivateHost(parsed.hostname);
			if (details) {
				let message = `URI host ${parsed.hostname} targets a ${details.kind} address${details.embeddedIPv4 ? ` (embedded IPv4 ${details.embeddedIPv4})` : ''}, which is blocked to prevent server-side request forgery.`;
				if (details.kind === 'unclassifiable') {
					const problem = parsed.hostname === '' ? 'URI has no host to check' : 'URI host cannot be classified';
					message = `${problem}, so it is blocked to prevent server-side request forgery.`;
				}
				if (options.onPrivateHost) options.onPrivateHost(message, details);
				else options.onInvalidUri(message);
				throw callbackDidNotThrow('onPrivateHost');
			}
		}

		return parsed;
	},

	/**
	 * Classifies a host as non-public: an IP address in any spelling `URL` accepts, an IPv6 address
	 * that carries a non-public IPv4 address, or a `localhost` name. Other names are never
	 * resolved, so they give `undefined`, as public addresses do. Text that is not a host alone (an
	 * empty string, an unbracketed IPv6 address such as `::1`, a host with a port, a malformed
	 * address, a name with an empty label or with a character other than a letter, digit, hyphen or
	 * underscore, such as a comma) is `unclassifiable` with an empty `hostname` (fail closed).
	 *
	 * @param hostname - A host alone, such as `URL.hostname` (IPv6 literals bracketed)
	 * @returns `undefined` only for a public address or a name other than a `localhost` one, otherwise
	 * details
	 */
	classifyPrivateHost(hostname: string): IPrivateHostDetails | undefined {
		return classifyPrivateHost(hostname);
	},
};
