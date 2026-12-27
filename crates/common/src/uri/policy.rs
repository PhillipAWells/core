//! The general, caller-defined URI policy.

use url::Url;

use crate::uri::error::UriError;
use crate::uri::host::{self, HostClass, PrivateHost};
use crate::uri::web::parse;

/// A caller-defined URI policy for [`secure_uri`].
///
/// Scheme names are lowercase and written without a colon (`"https"`); they match
/// case-insensitively, and a trailing colon (`"https:"`) is tolerated so a misspelt entry cannot
/// silently stop matching.
///
/// The default allows `https` and `http`, treats `http` and `ws` as plaintext and rejects them,
/// and does not block private hosts.
///
/// The type is `#[non_exhaustive]`: build it with [`UriPolicy::default`] and the `with_*`
/// builders.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct UriPolicy {
    /// Schemes the URI may use. Default: `https`, `http`.
    pub allowed_schemes: Vec<String>,
    /// Schemes that are plaintext transports, rejected unless
    /// [`allow_plaintext`](Self::allow_plaintext) is set. Default: `http`, `ws`. A scheme that is
    /// allowed but not listed here (for example `nats`) is never rejected as insecure.
    pub plaintext_schemes: Vec<String>,
    /// Accept plaintext schemes. There is no localhost exemption: with this unset, plaintext is
    /// rejected for every host. Default: `false`.
    pub allow_plaintext: bool,
    /// Reject hosts that are IP addresses with a [`HostClass`](crate::uri::HostClass) (that is,
    /// not public: loopback, private, shared, link-local, reserved and so on),
    /// the `localhost` names (`localhost`, `*.localhost`, either with one trailing dot), and hosts
    /// that cannot be classified (SSRF protection). This neither forces HTTPS nor resolves names,
    /// so any other DNS name passes even if it resolves (or is rebound) to a private address.
    /// When set, a URI without a host (`mailto:`, `urn:`, `file:///`) is rejected with
    /// [`UriError::MissingHost`], since there is nothing to check. Default: `false`.
    pub block_private_hosts: bool,
}

impl Default for UriPolicy {
    fn default() -> Self {
        Self {
            allowed_schemes: vec!["https".to_owned(), "http".to_owned()],
            plaintext_schemes: vec!["http".to_owned(), "ws".to_owned()],
            allow_plaintext: false,
            block_private_hosts: false,
        }
    }
}

impl UriPolicy {
    /// Replaces [`allowed_schemes`](Self::allowed_schemes).
    #[must_use]
    pub fn with_allowed_schemes<I, S>(mut self, schemes: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.allowed_schemes = schemes.into_iter().map(Into::into).collect();
        self
    }

    /// Replaces [`plaintext_schemes`](Self::plaintext_schemes).
    #[must_use]
    pub fn with_plaintext_schemes<I, S>(mut self, schemes: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.plaintext_schemes = schemes.into_iter().map(Into::into).collect();
        self
    }

    /// Sets [`allow_plaintext`](Self::allow_plaintext).
    #[must_use]
    pub const fn with_allow_plaintext(mut self, allow: bool) -> Self {
        self.allow_plaintext = allow;
        self
    }

    /// Sets [`block_private_hosts`](Self::block_private_hosts).
    #[must_use]
    pub const fn with_block_private_hosts(mut self, block: bool) -> Self {
        self.block_private_hosts = block;
        self
    }
}

/// Removes the username and password from `url`, so it can be logged or displayed.
///
/// The entry points return the parsed input unchanged, userinfo included; call this before a
/// `Url` leaves the code that needs the credentials. A URL that cannot carry userinfo (no host)
/// is left as it is.
///
/// ```
/// use pawells_common::uri::{UriPolicy, secure_uri, strip_userinfo};
///
/// let mut url = secure_uri("https://user:hunter2@example.com/x", &UriPolicy::default())?;
/// strip_userinfo(&mut url);
/// assert_eq!(url.as_str(), "https://example.com/x");
/// # Ok::<(), pawells_common::uri::UriError>(())
/// ```
pub fn strip_userinfo(url: &mut Url) {
    // Both setters fail only for a URL without a host, which has no userinfo to remove.
    let _ = url.set_password(None);
    let _ = url.set_username("");
}

fn lists(schemes: &[String], scheme: &str) -> bool {
    schemes
        .iter()
        .any(|entry| without_colon(entry).eq_ignore_ascii_case(scheme))
}

/// A policy entry without its one optional trailing colon.
fn without_colon(entry: &str) -> &str {
    entry.strip_suffix(':').unwrap_or(entry)
}

/// Validates a URI against a [`UriPolicy`].
///
/// The checks run in a fixed order, and the first failure decides the error:
///
/// 1. the URI is at most [`MAX_URI_LENGTH`](crate::uri::MAX_URI_LENGTH) bytes
///    ([`UriError::TooLong`]) and parses ([`UriError::Invalid`]);
/// 2. the scheme is in `allowed_schemes` ([`UriError::DisallowedScheme`]);
/// 3. the scheme is not a plaintext scheme, unless `allow_plaintext` ([`UriError::Insecure`]);
/// 4. only when `block_private_hosts` is set, the URI has a non-empty host
///    ([`UriError::MissingHost`]) and the host has no [`HostClass`](crate::uri::HostClass): it is
///    not a non-public address, a `localhost` name or unclassifiable ([`UriError::PrivateHost`]).
///    Without the block, a URI without a host (`mailto:`, `urn:`) passes.
///
/// Hosts are classified as parsed addresses (see [`classify_host`](crate::uri::classify_host)), and
/// names are never resolved: a DNS name other than the `localhost` names that points at a private
/// address passes step 4, and so does one whose record is later changed to point there (DNS
/// rebinding). Callers who must exclude that resolve the name themselves, check the addresses and
/// connect to the checked address.
///
/// ```
/// use pawells_common::uri::{UriError, UriPolicy, secure_uri};
///
/// // Only messaging schemes, no HTTPS requirement.
/// let nats = UriPolicy::default().with_allowed_schemes(["nats", "tls"]);
/// assert!(secure_uri("nats://nats.internal:4222", &nats).is_ok());
///
/// // A collector endpoint: plaintext only when opted in, private hosts blocked.
/// let policy = UriPolicy::default()
///     .with_allow_plaintext(true)
///     .with_block_private_hosts(true);
/// assert!(secure_uri("http://collector.example.com:4318", &policy).is_ok());
/// assert!(matches!(
///     secure_uri("http://169.254.169.254/latest/meta-data", &policy),
///     Err(UriError::PrivateHost(_))
/// ));
/// ```
///
/// # Errors
///
/// See the check order above.
///
/// # Security
///
/// The returned [`Url`] is the parsed input and keeps its userinfo (`user:password@`). Do not log
/// or display it as is: call [`strip_userinfo`] first, or log only
/// [`Url::host_str`] and the path.
pub fn secure_uri(uri: &str, policy: &UriPolicy) -> Result<Url, UriError> {
    let url = parse(uri)?;
    let scheme = url.scheme();

    if !lists(&policy.allowed_schemes, scheme) {
        return Err(UriError::DisallowedScheme {
            scheme: scheme.to_owned(),
            allowed: policy
                .allowed_schemes
                .iter()
                .map(|entry| without_colon(entry).to_ascii_lowercase())
                .collect(),
        });
    }

    if !policy.allow_plaintext && lists(&policy.plaintext_schemes, scheme) {
        return Err(UriError::Insecure {
            scheme: scheme.to_owned(),
            host: url.host_str().map(str::to_owned),
        });
    }

    if policy.block_private_hosts && url.host_str().is_none_or(str::is_empty) {
        return Err(UriError::MissingHost {
            scheme: scheme.to_owned(),
        });
    }

    if policy.block_private_hosts
        && let Some(parsed) = url.host()
        && let Some((class, embedded_ipv4)) = host::classify(&parsed)
    {
        // An unclassifiable host is not repeated: it may hold something that is not a host.
        let hostname = match class {
            HostClass::Unclassifiable => String::new(),
            _ => url.host_str().unwrap_or_default().to_owned(),
        };
        return Err(UriError::PrivateHost(PrivateHost {
            hostname,
            class,
            embedded_ipv4,
        }));
    }

    Ok(url)
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn blocking() -> UriPolicy {
        UriPolicy::default().with_block_private_hosts(true)
    }

    fn private_class(uri: &str, policy: &UriPolicy) -> Option<HostClass> {
        match secure_uri(uri, policy) {
            Err(UriError::PrivateHost(host)) => Some(host.class),
            _ => None,
        }
    }

    #[test]
    fn defaults_allow_only_http_schemes_and_reject_plaintext() {
        let policy = UriPolicy::default();
        assert_eq!(
            secure_uri("https://example.com/x", &policy)
                .unwrap()
                .scheme(),
            "https"
        );
        let insecure = secure_uri("http://example.com", &policy).unwrap_err();
        assert_eq!(
            insecure,
            UriError::Insecure {
                scheme: "http".into(),
                host: Some("example.com".into()),
            }
        );
        assert!(insecure.to_string().contains("plaintext scheme `http`"));
        let disallowed = secure_uri("ftp://example.com", &policy).unwrap_err();
        assert!(
            disallowed
                .to_string()
                .contains("scheme `ftp` is not allowed")
        );
        assert_eq!(
            disallowed,
            UriError::DisallowedScheme {
                scheme: "ftp".into(),
                allowed: vec!["https".into(), "http".into()],
            }
        );
    }

    #[test]
    fn default_policy_values() {
        let policy = UriPolicy::default();
        assert_eq!(policy.allowed_schemes, ["https", "http"]);
        assert_eq!(policy.plaintext_schemes, ["http", "ws"]);
        assert!(!policy.allow_plaintext);
        assert!(!policy.block_private_hosts);
    }

    #[test]
    fn returns_the_parsed_url_with_components() {
        let url = secure_uri("https://example.com:8443/a/b?q=1", &UriPolicy::default()).unwrap();
        assert_eq!(url.port(), Some(8443));
        assert_eq!(url.path(), "/a/b");
        assert_eq!(url.query(), Some("q=1"));
    }

    #[test]
    fn rejects_unparsable_uris() {
        let error = secure_uri("not-a-url", &UriPolicy::default()).unwrap_err();
        assert!(matches!(error, UriError::Invalid { .. }));
        assert!(error.to_string().starts_with("invalid URI"));
    }

    #[test]
    fn custom_allowlist_ignores_case_and_trailing_colon() {
        let policy = UriPolicy::default().with_allowed_schemes(["NATS", "tls:"]);
        assert_eq!(
            secure_uri("nats://n:4222", &policy).unwrap().scheme(),
            "nats"
        );
        assert_eq!(secure_uri("tls://n:4222", &policy).unwrap().scheme(), "tls");
        assert_eq!(
            secure_uri("NATS://n:4222", &policy).unwrap().scheme(),
            "nats"
        );
    }

    #[test]
    fn rejects_schemes_outside_a_custom_allowlist() {
        let policy = UriPolicy::default().with_allowed_schemes(["nats", "tls:"]);
        let error = secure_uri("http://internal:4222", &policy).unwrap_err();
        assert_eq!(
            error,
            UriError::DisallowedScheme {
                scheme: "http".into(),
                allowed: vec!["nats".into(), "tls".into()],
            }
        );
        for rejected in [
            "file:///etc/passwd",
            "ftp://h",
            "gopher://h",
            "javascript:alert(1)",
            "data:text/plain,hi",
        ] {
            let result = secure_uri(rejected, &policy);
            assert!(
                matches!(result, Err(UriError::DisallowedScheme { .. })),
                "{rejected}"
            );
        }
    }

    #[test]
    fn allowed_non_plaintext_schemes_are_not_insecure() {
        let policy = UriPolicy::default().with_allowed_schemes(["nats"]);
        assert_eq!(
            secure_uri("nats://plain:4222", &policy).unwrap().scheme(),
            "nats"
        );
    }

    #[test]
    fn plaintext_has_no_localhost_exemption() {
        let policy = UriPolicy::default();
        for host in ["localhost", "127.0.0.1", "10.0.0.1", "[::1]", "example.com"] {
            let result = secure_uri(&format!("http://{host}:4318"), &policy);
            assert!(matches!(result, Err(UriError::Insecure { .. })), "{host}");
        }
        let allowed = UriPolicy::default().with_allow_plaintext(true);
        assert_eq!(
            secure_uri("http://localhost:4318", &allowed)
                .unwrap()
                .scheme(),
            "http"
        );
    }

    #[test]
    fn ws_is_plaintext_by_default_and_the_list_is_configurable() {
        let ws = UriPolicy::default().with_allowed_schemes(["wss", "ws"]);
        let error = secure_uri("ws://example.com", &ws).unwrap_err();
        assert!(error.to_string().contains("plaintext scheme `ws`"));
        assert!(secure_uri("wss://example.com", &ws).is_ok());

        let nats = UriPolicy::default()
            .with_allowed_schemes(["nats", "tls"])
            .with_plaintext_schemes(["nats"]);
        let error = secure_uri("nats://example.com", &nats).unwrap_err();
        assert!(error.to_string().contains("plaintext scheme `nats`"));
        assert!(secure_uri("tls://example.com", &nats).is_ok());
    }

    #[test]
    fn plaintext_entry_with_a_colon_still_matches() {
        let policy = UriPolicy::default().with_plaintext_schemes(["HTTP:"]);
        assert!(matches!(
            secure_uri("http://example.com", &policy),
            Err(UriError::Insecure { .. })
        ));
    }

    #[test]
    fn does_not_block_private_hosts_unless_asked() {
        let default = UriPolicy::default();
        assert_eq!(
            secure_uri("https://10.0.0.1", &default).unwrap().host_str(),
            Some("10.0.0.1")
        );
        let off = default.with_block_private_hosts(false);
        assert!(secure_uri("https://[::1]", &off).is_ok());
    }

    #[test]
    fn blocks_non_public_hosts_without_forcing_https() {
        let policy = blocking().with_allow_plaintext(true);
        let expected = [
            ("127.0.0.1", HostClass::Loopback),
            ("10.1.2.3", HostClass::Private),
            ("172.20.0.1", HostClass::Private),
            ("192.168.0.9", HostClass::Private),
            ("169.254.169.254", HostClass::LinkLocal),
            ("0.0.0.0", HostClass::Unspecified),
            ("[::1]", HostClass::Loopback),
            ("[fd00::1]", HostClass::UniqueLocal),
            ("[fe80::1]", HostClass::LinkLocal),
            ("[::ffff:7f00:1]", HostClass::Loopback),
        ];
        for (host, class) in expected {
            let error = secure_uri(&format!("http://{host}:4318"), &policy).unwrap_err();
            assert!(
                error.to_string().contains("server-side request forgery"),
                "{host}"
            );
            assert_eq!(
                private_class(&format!("http://{host}:4318"), &policy),
                Some(class),
                "{host}"
            );
        }
    }

    #[test]
    fn blocked_error_carries_the_host_and_embedded_address() {
        let error = secure_uri("https://[::ffff:127.0.0.1]", &blocking()).unwrap_err();
        assert_eq!(
            error,
            UriError::PrivateHost(PrivateHost {
                hostname: "[::ffff:7f00:1]".into(),
                class: HostClass::Loopback,
                embedded_ipv4: Some(Ipv4Addr::LOCALHOST),
            })
        );
        assert!(error.to_string().contains("embedded IPv4 127.0.0.1"));
    }

    #[test]
    fn ipv6_forms_embedding_ipv4_are_blocked() {
        for (uri, class) in [
            ("https://[64:ff9b::a9fe:a9fe]/", HostClass::LinkLocal),
            ("https://[64:ff9b::7f00:1]/", HostClass::Loopback),
            ("https://[2002:a9fe:a9fe::]/", HostClass::LinkLocal),
            ("https://[2002:7f00:1::]/", HostClass::Loopback),
            ("https://[::127.0.0.1]/", HostClass::Loopback),
            ("https://[fec0::1]/", HostClass::Private),
            ("https://100.100.100.200/", HostClass::Shared),
            ("https://255.255.255.255/", HostClass::Broadcast),
            ("https://[5f00::1]/", HostClass::Reserved),
            ("https://[64:ff9b:1::808:808]/", HostClass::Reserved),
            ("https://[::8.8.8.8]/", HostClass::Reserved),
            ("https://192.88.99.1/", HostClass::Reserved),
        ] {
            assert_eq!(private_class(uri, &blocking()), Some(class), "{uri}");
        }
        assert!(secure_uri("https://[64:ff9b::808:808]/", &blocking()).is_ok());
        assert!(secure_uri("https://8.8.8.8/", &blocking()).is_ok());
    }

    #[test]
    fn unclassifiable_hosts_are_blocked_without_being_repeated() {
        let policy = blocking().with_allowed_schemes(["https", "nats"]);
        for uri in [
            "nats://10.0.0.1,example.com",
            "https://a..b/",
            "nats://localhost..:4222",
        ] {
            let Err(UriError::PrivateHost(host)) = secure_uri(uri, &policy) else {
                panic!("{uri} is not blocked");
            };
            assert_eq!(host.class, HostClass::Unclassifiable, "{uri}");
            assert!(host.hostname.is_empty(), "{uri}");
        }
    }

    #[test]
    fn unparseable_opaque_hosts_are_blocked() {
        let policy = blocking().with_allowed_schemes(["nats", "redis"]);
        for uri in ["nats://127.0.0.1%00:4222", "nats://a%25b:4222"] {
            assert_eq!(
                private_class(uri, &policy),
                Some(HostClass::Unclassifiable),
                "{uri}"
            );
        }
        for uri in [
            "nats://nats.internal:4222",
            "nats://my_host:4222",
            "redis://cache-1.example.com",
            "nats://my%41host:4222",
        ] {
            assert!(secure_uri(uri, &policy).is_ok(), "{uri}");
        }
    }

    #[test]
    fn normalised_ipv4_forms_are_blocked() {
        for uri in [
            "https://0x7f.1",
            "https://2130706433",
            "https://0177.0.0.1",
            "https://127.1",
            "https://0xa.0.0.1",
        ] {
            assert!(private_class(uri, &blocking()).is_some(), "{uri}");
        }
    }

    #[test]
    fn dotted_quad_in_an_opaque_host_is_blocked() {
        // Non-special schemes keep the host as written, but a dotted quad is still recognised.
        let policy = blocking().with_allowed_schemes(["nats"]);
        assert_eq!(
            private_class("nats://10.0.0.1:4222", &policy),
            Some(HostClass::Private)
        );
        assert_eq!(private_class("nats://8.8.8.8:4222", &policy), None);
    }

    #[test]
    fn alternative_ipv4_spellings_in_an_opaque_host_are_blocked() {
        // A resolver reads these as addresses, so the block must not depend on the spelling.
        let policy = blocking().with_allowed_schemes(["nats"]);
        for uri in [
            "nats://0x7f.1:4222",
            "nats://0177.0.0.1:4222",
            "nats://2130706433:4222",
            "nats://127.1:4222",
        ] {
            assert_eq!(
                private_class(uri, &policy),
                Some(HostClass::Loopback),
                "{uri}"
            );
        }
        assert_eq!(
            private_class("nats://0xa.0.0.1:4222", &policy),
            Some(HostClass::Private)
        );
        assert_eq!(private_class("nats://0x08080808:4222", &policy), None);
    }

    #[test]
    fn blocking_rejects_host_less_uris_and_allows_them_otherwise() {
        let open = UriPolicy::default().with_allowed_schemes(["mailto", "urn", "file", "https"]);
        let blocked = open.clone().with_block_private_hosts(true);
        for uri in [
            "mailto:ops@10.0.0.1",
            "urn:isbn:0451450523",
            "file:///etc/passwd",
        ] {
            assert!(secure_uri(uri, &open).is_ok(), "{uri}");
            let error = secure_uri(uri, &blocked).unwrap_err();
            assert!(
                matches!(error, UriError::MissingHost { .. }),
                "{uri}: {error:?}"
            );
            assert!(!error.to_string().contains("10.0.0.1"), "{error}");
        }
        assert!(secure_uri("https://example.com/", &blocked).is_ok());
    }

    #[test]
    fn strip_userinfo_removes_credentials_only() {
        let mut url = secure_uri(
            "https://user:hunter2@example.com:8443/p?q=1",
            &UriPolicy::default(),
        )
        .unwrap();
        assert!(url.as_str().contains("hunter2"));
        strip_userinfo(&mut url);
        assert_eq!(url.as_str(), "https://example.com:8443/p?q=1");
        let mut urn = Url::parse("urn:isbn:0451450523").unwrap();
        strip_userinfo(&mut urn);
        assert_eq!(urn.as_str(), "urn:isbn:0451450523");
    }

    #[test]
    fn allows_public_addresses_and_dns_names_when_blocking() {
        for host in [
            "8.8.8.8",
            "[2606:4700:4700::1111]",
            "collector.example.com",
            "localhost.example.com",
        ] {
            let result = secure_uri(&format!("https://{host}"), &blocking());
            assert!(result.is_ok(), "{host}");
        }
    }

    #[test]
    fn blocks_localhost_names() {
        // RFC 6761: `localhost` and names under it are loopback, whatever the resolver says.
        let opaque = blocking().with_allowed_schemes(["https", "nats"]);
        for uri in [
            "https://localhost",
            "https://LOCALHOST:8443/",
            "https://localhost./",
            "https://api.localhost/",
            "nats://localhost:4222",
            "nats://Svc.LocalHost.:4222",
        ] {
            assert_eq!(
                private_class(uri, &opaque),
                Some(HostClass::Loopback),
                "{uri}"
            );
        }
    }

    #[test]
    fn uris_without_a_host_fail_the_block() {
        let policy = blocking().with_allowed_schemes(["mailto", "urn", "data"]);
        for uri in [
            "mailto:admin@10.0.0.1",
            "mailto:user@localhost",
            "urn:isbn:0451450523",
            "data:text/plain,127.0.0.1",
        ] {
            assert!(
                matches!(secure_uri(uri, &policy), Err(UriError::MissingHost { .. })),
                "{uri}"
            );
        }
    }

    #[test]
    fn only_one_trailing_colon_is_ignored() {
        let policy = UriPolicy::default().with_allowed_schemes(["https::", "nats:"]);
        assert!(matches!(
            secure_uri("https://example.com", &policy),
            Err(UriError::DisallowedScheme { .. })
        ));
        match secure_uri("ftp://example.com", &policy) {
            Err(UriError::DisallowedScheme { allowed, .. }) => {
                assert_eq!(allowed, ["https:", "nats"]);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn rejects_overlong_uris_before_parsing() {
        let limit = crate::uri::MAX_URI_LENGTH;
        let base = "https://example.com/";
        let fits = format!("{base}{}", "a".repeat(limit - base.len()));
        assert!(secure_uri(&fits, &UriPolicy::default()).is_ok());
        let over = format!("{fits}a");
        assert_eq!(
            secure_uri(&over, &UriPolicy::default()),
            Err(UriError::TooLong {
                length: limit + 1,
                max: limit,
            })
        );
    }

    #[test]
    fn uppercase_scheme_and_host_are_normalised() {
        assert_eq!(
            private_class("HTTPS://[FD00::1]", &blocking()),
            Some(HostClass::UniqueLocal)
        );
        assert!(matches!(
            secure_uri("HTTP://EXAMPLE.COM", &UriPolicy::default()),
            Err(UriError::Insecure { .. })
        ));
    }

    #[test]
    fn checks_run_in_order_scheme_then_plaintext_then_private() {
        let policy = blocking().with_allowed_schemes(["http"]);
        assert!(matches!(
            secure_uri("ftp://10.0.0.1", &policy),
            Err(UriError::DisallowedScheme { .. })
        ));
        assert!(matches!(
            secure_uri("http://10.0.0.1", &policy),
            Err(UriError::Insecure { .. })
        ));
        let allowed = policy.with_allow_plaintext(true);
        assert!(matches!(
            secure_uri("http://10.0.0.1", &allowed),
            Err(UriError::PrivateHost(_))
        ));
    }

    #[test]
    fn userinfo_never_appears_in_errors() {
        let secret = "hunter2";
        let plaintext = UriPolicy::default().with_allow_plaintext(false);
        let allowed = blocking().with_allow_plaintext(true);
        let errors = [
            secure_uri(&format!("ftp://user:{secret}@example.com"), &plaintext),
            secure_uri(&format!("http://user:{secret}@example.com"), &plaintext),
            secure_uri(&format!("http://user:{secret}@10.0.0.1"), &allowed),
            secure_uri(&format!("https://user:{secret}@[fe80::1]"), &blocking()),
            secure_uri(&format!("https://user:{secret}@[::1"), &plaintext),
        ];
        for result in errors {
            let error = result.unwrap_err();
            assert!(!error.to_string().contains(secret), "{error}");
            assert!(!format!("{error:?}").contains(secret), "{error:?}");
        }
    }

    #[test]
    fn builders_replace_each_field() {
        let policy = UriPolicy::default()
            .with_allowed_schemes(vec!["a".to_owned()])
            .with_plaintext_schemes(["b"])
            .with_allow_plaintext(true)
            .with_block_private_hosts(true);
        assert_eq!(policy.allowed_schemes, ["a"]);
        assert_eq!(policy.plaintext_schemes, ["b"]);
        assert!(policy.allow_plaintext && policy.block_private_hosts);
    }
}
