# pawells-common: uri module Specification

Public-API specification and invariants for `pawells_common::uri`. See `README.md` for usage examples.

## Purpose

`pawells_common::uri` decides whether a URI is acceptable as a network endpoint. It parses with the `url` crate, applies a scheme and transport policy, and optionally rejects hosts that are non-public IP addresses, the `localhost` names, and hosts it cannot classify. It performs no I/O: host names are never resolved.

## Public API

All items are exported from the module root, `pawells_common::uri`.

```rust
pub fn secure_http_uri(uri: &str, options: &HttpOptions) -> Result<Url, UriError>;
pub fn secure_ws_uri(uri: &str) -> Result<Url, UriError>;
pub fn secure_uri(uri: &str, policy: &UriPolicy) -> Result<Url, UriError>;
pub fn classify_host(host: &Host<&str>) -> Option<HostClass>;
pub fn classify_private_host(hostname: &str) -> Option<PrivateHost>;

pub const MAX_URI_LENGTH: usize = 8192;

#[non_exhaustive] pub struct HttpOptions { pub allow_private_ip_ranges: bool, pub allow_insecure_http: bool }   // Default, Copy
#[non_exhaustive] pub struct UriPolicy {
    pub allowed_schemes: Vec<String>,
    pub plaintext_schemes: Vec<String>,
    pub allow_plaintext: bool,
    pub block_private_hosts: bool,
}
#[non_exhaustive] pub enum HostClass { Loopback, Private, LinkLocal, UniqueLocal, Unspecified, Reserved, Multicast, Unclassifiable, Shared, Broadcast }
#[non_exhaustive] pub struct PrivateHost { pub hostname: String, pub class: HostClass, pub embedded_ipv4: Option<Ipv4Addr> }
#[non_exhaustive] pub enum UriError { Invalid { source }, TooLong { length, max }, DisallowedScheme { scheme, allowed }, Insecure { scheme, host }, PrivateHost(PrivateHost), MissingHost { scheme } }
pub fn strip_userinfo(url: &mut Url);   // clears username and password; a host-less URL is unchanged
```

- Every public struct and enum is `#[non_exhaustive]`: fields stay public for reading, but outside the module `HttpOptions` and `UriPolicy` are built with `Default` and their `with_*` builder methods (one per field), and `PrivateHost` is only produced by the module. Match `HostClass` and `UriError` with a wildcard arm. Every data type derives `Debug`, `Clone`, `PartialEq` and `Eq`; `Hash` is derived on all but `UriError`. `HostClass` is also `Copy`.
- `UriPolicy::default()`: `allowed_schemes = ["https", "http"]`, `plaintext_schemes = ["http", "ws"]`, `allow_plaintext = false`, `block_private_hosts = false`.
- Scheme names are lowercase without a colon and match case-insensitively; exactly one trailing colon on a policy entry is ignored (`"https:"` matches `https`, `"https::"` does not). The `Url` parser lowercases the URI's own scheme and (for special schemes) host.
- The returned `Url` is the parsed input, unmodified, including any userinfo: do not log or display it before `strip_userinfo`.
- Third-party types in the API, deliberately: `url::Url` (returned by every entry point and taken by `strip_userinfo`), `url::Host` (taken by `classify_host`) and `url::ParseError` (the source of `UriError::Invalid`). The `url` crate is not re-exported; a caller that names these types depends on `url` itself. Wrapping them would copy the `url` API for no gain.
- Every entry point first rejects input longer than `MAX_URI_LENGTH` (8192) bytes with `TooLong`, without parsing it.

## `secure_http_uri`

1. Length check (`TooLong`), then parse; failure is `Invalid`.
2. Scheme check first: only `https` and `http` are accepted; anything else is `DisallowedScheme` (`allowed = ["https", "http"]`), regardless of host or options.
3. `https` is accepted.
4. `http` is accepted when any of these holds, otherwise `Insecure`:
   - the host is a localhost name: the domain `localhost`, the address `127.0.0.1`, or `::1`;
   - `allow_private_ip_ranges` is set and the host is an IPv4 address in `127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12` or `192.168.0.0/16`;
   - `allow_insecure_http` is set.

Neither option can admit another scheme.

## `secure_ws_uri`

`wss` is accepted. `ws` is accepted only for a localhost name, otherwise `Insecure`. Any other scheme, including `http` and `https`, is `DisallowedScheme` (`allowed = ["wss", "ws"]`).

## `secure_uri`

Checks run in this order; the first failure decides the error.

1. Length (`TooLong`), then parse: `Invalid`.
2. Scheme in `allowed_schemes`: otherwise `DisallowedScheme` (`allowed` lists the policy's entries, lowercase, without colons).
3. Plaintext: if the scheme is in `plaintext_schemes` and `allow_plaintext` is `false`: `Insecure`. There is no localhost or private-address exemption. A scheme that is allowed but not plaintext (for example `nats`) is never `Insecure`.
4. Only when `block_private_hosts` is `true`: a URI without a host or with an empty host (`mailto:`, `urn:`, `file:///`) is `MissingHost`, because there is nothing to check; then, if the host classifies as non-public, `PrivateHost` (`hostname` as `Url::host_str` reports it, with the class and any embedded IPv4 address). A host that cannot be classified is rejected with class `Unclassifiable` and an empty `hostname`.

The private-host block does not force HTTPS. Without the block, a URI without a host (`mailto:ops@10.0.0.1`, `urn:isbn:0451450523`) passes; with it, such a URI is `MissingHost`, so a network scheme cannot slip past the block by omitting the host.

The block is a check on the URI text, not on the connection. A DNS name other than the `localhost` names is never resolved, so it passes even when it resolves to a private address, and a name that resolved to a public address at check time can be rebound to a private one before the connection (DNS rebinding). Callers that need SSRF protection against names must resolve the name, check every resulting address with `classify_host`, and connect to the address they checked.

## Host classification

| Address | Class |
|---|---|
| IPv4 `127.0.0.0/8` | `Loopback` |
| IPv4 `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16` | `Private` |
| IPv4 `169.254.0.0/16` | `LinkLocal` |
| IPv4 `0.0.0.0/8` | `Unspecified` |
| IPv4 `100.64.0.0/10` (shared address space) | `Shared` |
| IPv4 `255.255.255.255` | `Broadcast` |
| IPv4 `192.0.0.0/24` (except `192.0.0.9` and `192.0.0.10`, which are public), `192.0.2.0/24`, `192.88.99.0/24`, `198.51.100.0/24`, `203.0.113.0/24`, `198.18.0.0/15`, the rest of `240.0.0.0/4` | `Reserved` |
| IPv4 `224.0.0.0/4` | `Multicast` |
| the names `localhost` and `*.localhost`, either with one trailing dot, any case (RFC 6761 section 6.3) | `Loopback` |
| IPv6 `::1` | `Loopback` |
| IPv6 `::` | `Unspecified` |
| IPv6 `fc00::/7` | `UniqueLocal` |
| IPv6 `fe80::/10` | `LinkLocal` |
| IPv6 `fec0::/10` (deprecated site-local) | `Private` |
| IPv6 `ff00::/8` | `Multicast` |
| IPv6 `2001:db8::/32`, `3fff::/20` (documentation) | `Reserved` |
| IPv6 `2001::/23` (IETF protocol assignments, including `2001:2::/48` benchmarking and Teredo `2001::/32`), except the sub-allocations IANA lists as globally reachable: `2001:1::1`, `2001:1::2`, `2001:1::3`, `2001:3::/32`, `2001:4:112::/48`, `2001:20::/28`, `2001:30::/28` | `Reserved` |
| every other IPv6 address outside global unicast `2000::/3`, including `100::/64` and `64:ff9b:1::/48` | `Reserved` |
| IPv6 forms that embed an IPv4 address (below) | the class of the embedded IPv4 address, which is reported in `embedded_ipv4`; none when that address is public, except that an IPv4-compatible address is then `Reserved` |
| input that does not parse as a host (see below) | `Unclassifiable` |
| any other IP address, any other valid DNS name | none |

The IPv6 forms classified by their embedded IPv4 address, and where it sits:

| Form | Embedded address |
|---|---|
| IPv4-mapped `::ffff:0:0/96` | low 32 bits |
| IPv4-translated (SIIT) `::ffff:0:0:0/96` | low 32 bits |
| IPv4-compatible `::/96`, except `::` and `::1` (which keep `Unspecified` and `Loopback`) | low 32 bits |
| NAT64 well-known `64:ff9b::/96` | low 32 bits |
| 6to4 `2002::/16` | bits 16 to 47 (the second and third 16-bit groups) |

Not decoded: Teredo (`2001::/32`) embeds an obfuscated client address; the whole prefix is `Reserved`, with no `embedded_ipv4`. The NAT64 local-use prefix `64:ff9b:1::/48` is `Reserved` as a whole, with no `embedded_ipv4`. DNS names are never resolved.

- `classify_host` takes a parsed `Host`. `Ipv4` and `Ipv6` hosts are classified by their address; a `Domain` is re-parsed the way a special-scheme host is, so the opaque host of a non-special scheme (`nats://10.0.0.1`, `nats://0x7f.1`, `nats://2130706433`) is classified as the address it denotes. A `Domain` that does not parse that way (`127.0.0.1%00`, which decodes to a forbidden host code point) is `Unclassifiable`, so `block_private_hosts` rejects it. So is a name that cannot be a host name: after percent-decoding and IDNA processing it may hold only ASCII letters, digits, `-`, `_` and `.`, with no empty label other than one trailing dot (`10.0.0.1,example.com`, `localhost..` and `a..b` are `Unclassifiable`). Names that break IDNA rules (invalid punycode such as `xn--a`, some names mixing in right-to-left labels, and characters newer than the runtime's Unicode data) are refused here, although the TypeScript package may treat them as public names; none of them is an address. An empty `Domain` (a URI without a host) has no class. Ordinary names (`nats.internal`, `my_host`, `cache-1.example.com`, names with percent-encoded valid characters) have none.
- `classify_private_host` takes a URL hostname, not a URL or an authority. A bracketed IPv6 literal is parsed with an optional zone identifier (`%eth0`, matching `^[A-Za-z0-9._~-]+$` after the `%`) ignored; any other text after the `%` makes it `Unclassifiable`. Any other input is read as a URL host would be, so `0x7f.1`, `0177.0.0.1`, `2130706433`, `127.1` and `10.0.0` classify as the IPv4 addresses they denote. Input that does not parse as a valid host is `Unclassifiable`: the empty string, an unbracketed IPv6 address (`::1`), a host with a port (`127.0.0.1:8080`, `[::1]:8080`), an unterminated bracket (`[::1`), input holding whitespace, a control character or U+FEFF (`127.0.0.1 `, `\u{feff}example.com`), a malformed bracketed literal, an invalid IPv4 spelling (`10.0.0.256`) and a name that cannot be a host name (see above). `None` is returned only for valid host names and public addresses.
- `PrivateHost::hostname` is the hostname as passed to `classify_private_host` (a bracketed literal without its zone identifier: `[fe80::1%eth0]` gives `[fe80::1]`), or the normalised form from `Url::host_str` when produced by `secure_uri` (`https://[::ffff:127.0.0.1]` gives `[::ffff:7f00:1]`). For an `Unclassifiable` host, from either function, the hostname is empty, because input that does not parse as a host may carry userinfo or other secrets; `Display` then omits it.

## Invariants

- No name is ever resolved; no I/O happens.
- Hosts of special schemes (`http`, `https`, `ws`, `wss`, `ftp`, `file`) reach the policy already normalised by the URL parser: hex, octal, decimal-integer and short IPv4 forms are the dotted quad, and IPv6 text is in canonical compressed form. They cannot evade a host rule by spelling. The host of a non-special scheme is kept as written and re-parsed for classification, so every IPv4 spelling of it is recognised too (see `classify_host`).
- Two meanings of localhost, on purpose. The plaintext exemption of `secure_http_uri` and `secure_ws_uri` matches localhost exactly (the domain `localhost`, `127.0.0.1`, `::1`): `localhost.` (trailing dot), `api.localhost`, `127.0.0.2` and `::ffff:127.0.0.1` are not localhost names there, because an exemption admits as little as possible. Classification (`classify_host`, the private-host block) is broad: every RFC 6761 `localhost` name and all of `127.0.0.0/8` (also embedded in IPv6) is `Loopback`, because a block catches as much as possible.
- No `UriError` variant, `Display` output or `Debug` output contains the userinfo of the input URI. `Invalid` does not echo the input.
- `Insecure::host` and the `PrivateHost::hostname` of a `secure_uri` error come from the parsed host, never from the raw input. `classify_private_host` echoes its input only when the input parsed as a host (without a zone identifier). Neither it nor `secure_uri` repeats an `Unclassifiable` host.
- Library code does not panic and uses no `unsafe`.

## Errors

`UriError` messages:

| Variant | Message |
|---|---|
| `Invalid` | ``invalid URI`` (the parser reason is the `source`, not repeated in the message) |
| `TooLong` | ``invalid URI: <length> bytes exceeds the limit of <max> bytes`` |
| `DisallowedScheme` | ``URI scheme `<s>` is not allowed; expected one of: <a>, <b>`` |
| `Insecure` | ``plaintext scheme `<s>` for host `<h>` is not permitted; use a secure scheme (for example https or wss) or explicitly opt in to plaintext transport`` (the host clause is omitted when there is no host) |
| `MissingHost` | ``URI with scheme `<s>` has no host; a host is required when private hosts are blocked`` |
| `PrivateHost` | ``URI host <h> is blocked (class: <c>[, embedded IPv4 <a>]) to prevent server-side request forgery`` (``URI host is blocked ...`` when the hostname is empty) |

`Invalid` carries the `url::ParseError` as its `source`.

## Design notes

- NAT64 local-use `64:ff9b:1::/48` is not decoded: it is not globally reachable whatever it carries, and its RFC 6052 prefix length is not visible in an address.
- The class table matches the TypeScript package; `testdata/vectors/private-hosts.json` and `secure-uri.json` at the repository root are run by both.
- Teredo is deliberately not decoded; its prefix is `Reserved`.
