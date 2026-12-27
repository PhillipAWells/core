# uri: maintenance rules

Contract: `SPEC.md`. Files: `src/uri/error.rs`, `host.rs`, `web.rs`, `policy.rs`. Tests: unit tests beside the code and `tests/uri_api.rs` (public paths only, no `proptest`).

- Never resolve names. The only names classified are `localhost` and `*.localhost`.
- Classify with `url::Host` and `std::net` types; use no regexes and no hand-written IP parsing.
- Classification fails closed: input that does not parse as a host is `Unclassifiable`, never `None`.
- `secure_http_uri` and `secure_ws_uri` check the scheme before any option. No option admits another scheme.
- Keep the plaintext exemption in `web.rs` exactly `localhost`, `127.0.0.1` and `::1`.
- `secure_uri` has no plaintext exemption and checks in this order: parse, scheme, plaintext, private host.
- Keep `classify_domain` re-parsing opaque hosts with `Host::parse`. Widen `is_plain_dns_name` only together with the test that compares it with the full parse.
- Do not use unstable `std::net` predicates (`is_shared`, `is_benchmarking`, `is_reserved`, IPv6 `is_documentation`).
- Do not decode Teredo or the NAT64 local-use prefix `64:ff9b:1::/48`, which is `Reserved`.
- Keep the class table equal to the TypeScript package's: change both together, with `testdata/vectors/private-hosts.json`.
- Never put the input URI or its userinfo into a `UriError`.
- Parse only through `parse`, which enforces `MAX_URI_LENGTH`.
- Remove exactly one trailing colon from policy entries (`without_colon`).
- Mark every public struct and enum `#[non_exhaustive]`; a new public field needs a `with_*` builder.
