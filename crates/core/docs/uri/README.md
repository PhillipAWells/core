# pawells-core: uri module

## Description

`pawells_core::uri` is a transport-security policy for URIs. Before a client sends credentials to an endpoint, or a server fetches a configured URL, it answers: is this URI acceptable? It covers the HTTP(S) and WebSocket cases directly, offers a general scheme-allowlist policy with optional SSRF protection (blocking private, loopback, link-local, shared, reserved and other non-public addresses, and hosts it cannot classify), and exposes the host classification behind that block. See [`SPEC.md`](./SPEC.md) for the contract.

**Host names are never resolved.** Only the special-use names `localhost` and `*.localhost` (RFC 6761) are classified, as loopback. Every other DNS name is not classified, so a name that points at a private address, or is rebound to one after the check (DNS rebinding), passes the private-host block. Callers who need that guarantee must resolve the name themselves, check the resulting addresses and connect to the address they checked. IP literals are classified as parsed addresses, so `0x7f.1`, `2130706433` and `[::ffff:7f00:1]` are all recognised as loopback. IPv6 forms that embed an IPv4 address (IPv4-mapped, SIIT IPv4-translated, IPv4-compatible, well-known NAT64, 6to4) are classified by that address, except that an IPv4-compatible address is never public; Teredo is not decoded and is `Reserved`. URIs longer than `MAX_URI_LENGTH` (8 KiB) are rejected unparsed. `100.64.0.0/10` is `Shared` and `255.255.255.255` is `Broadcast`; reserved and documentation ranges (for example `192.0.2.0/24` and `2001:db8::/32`) and IPv6 addresses outside `2000::/3` with no other class are `Reserved`; IPv4 `224.0.0.0/4` and IPv6 `ff00::/8` are `Multicast`. Input that does not parse as a host, or a name that cannot be one (`a,b`, `a..b`), is `Unclassifiable` and is blocked.

## Usage

Add the crate from the `pawells` registry:

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["uri"] }
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage). `4.0.0-dev.2` is the next dev build and is not published yet.

HTTP and WebSocket endpoints:

```rust
use pawells_core::uri::{HttpOptions, UriError, secure_http_uri, secure_ws_uri};

// https always passes; http only for localhost, unless opted in.
let options = HttpOptions::default();
assert!(secure_http_uri("https://api.example.com/graphql", &options).is_ok());
assert!(secure_http_uri("http://localhost:3000/graphql", &options).is_ok());
assert!(matches!(
    secure_http_uri("http://10.0.4.12:4318/v1/traces", &options),
    Err(UriError::Insecure { .. })
));

// Opt in to plaintext HTTP on a private network.
let private = HttpOptions::default().with_allow_private_ip_ranges(true);
assert!(secure_http_uri("http://10.0.4.12:4318/v1/traces", &private).is_ok());

// wss always passes; ws only for localhost.
assert!(secure_ws_uri("wss://api.example.com/graphql").is_ok());
assert!(secure_ws_uri("ws://api.example.com/graphql").is_err());
```

A general policy with a scheme allowlist, a plaintext policy and the private-host block:

```rust
use pawells_core::uri::{HostClass, UriError, UriPolicy, secure_uri};

let policy = UriPolicy::default()
    .with_allow_plaintext(true)
    .with_block_private_hosts(true);

assert!(secure_uri("http://collector.example.com:4318", &policy).is_ok());
match secure_uri("http://169.254.169.254/latest/meta-data", &policy) {
    Err(UriError::PrivateHost(host)) => assert_eq!(host.class, HostClass::LinkLocal),
    other => panic!("unexpected: {other:?}"),
}

// Non-HTTP schemes: allow only what you expect.
let nats = UriPolicy::default().with_allowed_schemes(["nats", "tls"]);
assert!(secure_uri("nats://nats.internal:4222", &nats).is_ok());
```

Classifying a host yourself:

```rust
use pawells_core::uri::{HostClass, classify_private_host};

let host = classify_private_host("[::ffff:10.0.0.1]").unwrap();
assert_eq!(host.class, HostClass::Private);
assert_eq!(host.embedded_ipv4, Some("10.0.0.1".parse().unwrap()));
assert!(classify_private_host("example.com").is_none());
```

Errors never contain the userinfo (`user:password@`) of the input URI, so they are safe to log. The returned `Url` does keep it: call `strip_userinfo(&mut url)` before logging or displaying it. With `block_private_hosts`, a URI without a host (`mailto:`, `urn:`, `file:///`) is rejected as `MissingHost`.

## API

| Item | Description |
|---|---|
| `secure_http_uri(uri, &HttpOptions) -> Result<Url, UriError>` | `https` passes; `http` only for localhost or an opt-in; any other scheme is rejected. |
| `HttpOptions` | `allow_private_ip_ranges`, `allow_insecure_http` (both default `false`), with `with_*` builders; `#[non_exhaustive]`, so build it from `default()`. |
| `secure_ws_uri(uri) -> Result<Url, UriError>` | `wss` passes; `ws` only for localhost; any other scheme is rejected. |
| `secure_uri(uri, &UriPolicy) -> Result<Url, UriError>` | Parse, scheme allowlist, plaintext policy, then the optional private-host block. |
| `UriPolicy` | `allowed_schemes`, `plaintext_schemes`, `allow_plaintext`, `block_private_hosts`, with `with_*` builders; `#[non_exhaustive]`, so build it from `default()`. |
| `MAX_URI_LENGTH` | The longest accepted input, 8192 bytes. |
| `classify_host(&Host<&str>) -> Option<HostClass>` | Classify a parsed URL host. |
| `classify_private_host(&str) -> Option<PrivateHost>` | Classify a URL hostname (not a URL or `host:port`), including bracketed IPv6; input that is not a valid host is `Unclassifiable`. |
| `HostClass`, `PrivateHost` | The classification result types. |
| `UriError` | The error enum: `Invalid`, `TooLong`, `DisallowedScheme`, `Insecure`, `PrivateHost`, `MissingHost`. |
| `strip_userinfo(&mut Url)` | Removes the username and password before a `Url` is logged or displayed. |

## Development

```bash
cargo test -p pawells-core --features uri
cargo clippy -p pawells-core --all-targets --features uri
```

## License

MIT; see [LICENSE](../../LICENSE).
