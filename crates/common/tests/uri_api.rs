#![cfg(feature = "uri")]
//! Integration tests of the `uri` module through its public `pawells_common::uri` paths only.

use std::net::Ipv4Addr;

use pawells_common::uri::{
    HostClass, HttpOptions, MAX_URI_LENGTH, UriError, UriPolicy, classify_host,
    classify_private_host, secure_http_uri, secure_uri, secure_ws_uri,
};
use url::Host;

fn blocking() -> UriPolicy {
    UriPolicy::default()
        .with_allow_plaintext(true)
        .with_block_private_hosts(true)
}

#[test]
fn http_and_ws_entry_points() {
    let options = HttpOptions::default();
    assert!(secure_http_uri("https://api.example.com/", &options).is_ok());
    assert!(secure_http_uri("http://localhost:3000/", &options).is_ok());
    assert!(matches!(
        secure_http_uri("http://10.0.0.1/", &options),
        Err(UriError::Insecure { .. })
    ));
    let private = HttpOptions::default().with_allow_private_ip_ranges(true);
    assert!(secure_http_uri("http://10.0.0.1/", &private).is_ok());
    let any = HttpOptions::default().with_allow_insecure_http(true);
    assert!(secure_http_uri("http://example.com/", &any).is_ok());

    assert!(secure_ws_uri("wss://api.example.com/").is_ok());
    assert!(secure_ws_uri("ws://localhost/").is_ok());
    assert!(matches!(
        secure_ws_uri("https://api.example.com/"),
        Err(UriError::DisallowedScheme { .. })
    ));
}

#[test]
fn policy_blocks_private_hosts_and_localhost_names() {
    for (uri, class) in [
        ("http://169.254.169.254/latest", HostClass::LinkLocal),
        ("http://localhost:8080/", HostClass::Loopback),
        ("http://api.localhost./", HostClass::Loopback),
        ("http://[::ffff:0:a00:1]/", HostClass::Private),
    ] {
        match secure_uri(uri, &blocking()) {
            Err(UriError::PrivateHost(host)) => assert_eq!(host.class, class, "{uri}"),
            other => panic!("{uri}: {other:?}"),
        }
    }
    assert!(secure_uri("http://collector.example.com/", &blocking()).is_ok());
}

#[test]
fn host_less_uris_fail_the_private_host_block_and_pass_without_it() {
    let policy = blocking().with_allowed_schemes(["mailto", "urn"]);
    let open = UriPolicy::default().with_allowed_schemes(["mailto", "urn"]);
    for uri in [
        "mailto:ops@10.0.0.1",
        "urn:uuid:6e8bc430-9c3a-11d9-9669-0800200c9a66",
    ] {
        assert!(
            matches!(secure_uri(uri, &policy), Err(UriError::MissingHost { .. })),
            "{uri}"
        );
        let url = secure_uri(uri, &open).unwrap();
        assert_eq!(url.host_str(), None, "{uri}");
    }
}

#[test]
fn classification_functions() {
    assert_eq!(
        classify_host(&Host::Ipv4(Ipv4Addr::new(10, 1, 2, 3))),
        Some(HostClass::Private)
    );
    assert_eq!(
        classify_host(&Host::Domain("localhost")),
        Some(HostClass::Loopback)
    );
    assert_eq!(classify_host(&Host::Domain("example.com")), None);

    let host = classify_private_host("[64:ff9b::7f00:1]").unwrap();
    assert_eq!(host.class, HostClass::Loopback);
    assert_eq!(host.embedded_ipv4, Some(Ipv4Addr::LOCALHOST));
    assert_eq!(host.hostname, "[64:ff9b::7f00:1]");

    let unclassifiable = classify_private_host("user:hunter2@host").unwrap();
    assert_eq!(unclassifiable.class, HostClass::Unclassifiable);
    assert!(!unclassifiable.to_string().contains("hunter2"));
}

#[test]
fn overlong_input_is_rejected() {
    let uri = format!("https://example.com/{}", "a".repeat(MAX_URI_LENGTH));
    assert!(matches!(
        secure_uri(&uri, &UriPolicy::default()),
        Err(UriError::TooLong { .. })
    ));
}

/// Deterministic xorshift64 generator, so failures reproduce from the seed.
struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }
}

/// Characters that exercise host parsing: brackets, separators, digits, hex, percent escapes,
/// userinfo, whitespace, controls and multi-byte code points (2, 3 and 4 bytes, combining marks).
const ALPHABET: &[char] = &[
    '[',
    ']',
    ':',
    '.',
    '%',
    '@',
    '/',
    '0',
    '1',
    '7',
    'f',
    'x',
    'a',
    'l',
    'o',
    'c',
    'h',
    's',
    't',
    ' ',
    '\0',
    '\u{7f}',
    '\u{a0}',
    'é',
    '\u{301}',
    'ſ',
    'İ',
    '\u{3000}',
    '日',
    '\u{1f600}',
    'Ａ',
    '．',
    '。',
];

const FRAGMENTS: &[&str] = &[
    "localhost",
    "127.0.0.1",
    "::ffff:",
    "64:ff9b::",
    "2002:",
    "0x7f",
    "[",
    "]",
    "%25",
    "user:pw@",
];

fn arbitrary(rng: &mut XorShift) -> String {
    let len = rng.below(40);
    let mut out = String::new();
    for _ in 0..len {
        if rng.below(4) == 0 {
            out.push_str(FRAGMENTS[rng.below(FRAGMENTS.len())]);
        } else {
            out.push(ALPHABET[rng.below(ALPHABET.len())]);
        }
    }
    out
}

#[test]
fn classification_and_policies_never_panic_on_arbitrary_text() {
    let mut rng = XorShift(0x9e37_79b9_7f4a_7c15);
    let policy = blocking().with_allowed_schemes(["https", "http", "nats", "mailto"]);
    for _ in 0..20_000 {
        let text = arbitrary(&mut rng);
        if let Some(host) = classify_private_host(&text) {
            if host.class == HostClass::Unclassifiable {
                assert!(host.hostname.is_empty(), "{text:?}");
            }
            let _ = host.to_string();
        }
        let _ = classify_host(&Host::Domain(&text));
        for scheme in ["https://", "nats://", "mailto:"] {
            let uri = format!("{scheme}{text}");
            let _ = secure_uri(&uri, &policy).map_err(|error| error.to_string());
        }
        let _ = secure_http_uri(&format!("http://{text}"), &HttpOptions::default());
        let _ = secure_ws_uri(&format!("ws://{text}"));
    }
}
