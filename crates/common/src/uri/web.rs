//! HTTP(S) and WebSocket endpoint policies.

use std::net::{Ipv4Addr, Ipv6Addr};

use url::{Host, Url};

use crate::uri::error::UriError;

/// Opt-in exemptions from the HTTPS requirement of [`secure_http_uri`].
///
/// Both default to `false`. Neither can admit a scheme other than `http` and `https`.
///
/// The type is `#[non_exhaustive]`: build it with [`HttpOptions::default`] and the `with_*`
/// builders.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct HttpOptions {
    /// Also accept `http` for IPv4 literals in `127.0.0.0/8`, `10.0.0.0/8`, `172.16.0.0/12` and
    /// `192.168.0.0/16`, in addition to the localhost names. For private-network deployments
    /// where plaintext HTTP to an internal address is a deliberate choice.
    pub allow_private_ip_ranges: bool,
    /// Accept `http` for any host. For callers that have already made their own informed
    /// decision to allow plaintext HTTP and do not want it re-enforced here.
    pub allow_insecure_http: bool,
}

impl HttpOptions {
    /// Sets [`allow_private_ip_ranges`](Self::allow_private_ip_ranges).
    #[must_use]
    pub const fn with_allow_private_ip_ranges(mut self, allow: bool) -> Self {
        self.allow_private_ip_ranges = allow;
        self
    }

    /// Sets [`allow_insecure_http`](Self::allow_insecure_http).
    #[must_use]
    pub const fn with_allow_insecure_http(mut self, allow: bool) -> Self {
        self.allow_insecure_http = allow;
        self
    }
}

/// The longest URI, in bytes, that [`secure_http_uri`], [`secure_ws_uri`] and
/// [`secure_uri`](crate::uri::secure_uri) accept. A longer input is [`UriError::TooLong`] and is not
/// parsed.
pub const MAX_URI_LENGTH: usize = 8192;

pub(crate) fn parse(uri: &str) -> Result<Url, UriError> {
    if uri.len() > MAX_URI_LENGTH {
        return Err(UriError::TooLong {
            length: uri.len(),
            max: MAX_URI_LENGTH,
        });
    }
    Url::parse(uri).map_err(|source| UriError::Invalid { source })
}

/// Whether the host is one of the localhost names: the domain `localhost`, `127.0.0.1` or `::1`.
///
/// Only those exact addresses count, not the rest of `127.0.0.0/8`, and `localhost.` (with a
/// trailing dot) is a different name. This is deliberately narrower than the `Loopback` class of
/// the private-host block (`host::is_localhost_name` plus all of `127.0.0.0/8`): a plaintext
/// exemption must admit as little as possible, while a block must catch as much as possible.
/// `docs/uri/SPEC.md` ("Two meanings of localhost") records the difference.
fn is_localhost(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(name) => name.eq_ignore_ascii_case("localhost"),
        Host::Ipv4(ip) => *ip == Ipv4Addr::LOCALHOST,
        Host::Ipv6(ip) => *ip == Ipv6Addr::LOCALHOST,
    }
}

/// Whether the host is an IPv4 address in 127/8 or an RFC 1918 range.
fn is_private_ipv4(host: &Host<&str>) -> bool {
    matches!(host, Host::Ipv4(ip) if ip.is_loopback() || ip.is_private())
}

fn disallowed(url: &Url, allowed: &[&str]) -> UriError {
    UriError::DisallowedScheme {
        scheme: url.scheme().to_owned(),
        allowed: allowed.iter().map(|scheme| (*scheme).to_owned()).collect(),
    }
}

fn insecure(url: &Url) -> UriError {
    UriError::Insecure {
        scheme: url.scheme().to_owned(),
        host: url.host_str().map(str::to_owned),
    }
}

/// Validates an HTTP endpoint URI.
///
/// The scheme is checked first: only `https` and `http` are ever accepted, and any other scheme
/// is rejected with [`UriError::DisallowedScheme`] even for localhost, private ranges and
/// [`HttpOptions::allow_insecure_http`]. `https` always passes. `http` passes only for the
/// localhost names (`localhost`, `127.0.0.1`, `[::1]`), for private IPv4 literals when
/// [`HttpOptions::allow_private_ip_ranges`] is set, or for any host when
/// [`HttpOptions::allow_insecure_http`] is set; otherwise it is [`UriError::Insecure`].
///
/// Hosts are compared as parsed addresses, so `http://0x7f.1/` is `127.0.0.1`. A name is never
/// resolved: a DNS name that points at a private address is still just a name.
///
/// ```
/// use pawells_common::uri::{HttpOptions, UriError, secure_http_uri};
///
/// let options = HttpOptions::default();
/// assert!(secure_http_uri("https://api.example.com/graphql", &options).is_ok());
/// assert!(secure_http_uri("http://localhost:3000/graphql", &options).is_ok());
/// assert!(matches!(
///     secure_http_uri("http://10.0.4.12:4318/v1/traces", &options),
///     Err(UriError::Insecure { .. })
/// ));
///
/// let private = HttpOptions::default().with_allow_private_ip_ranges(true);
/// assert!(secure_http_uri("http://10.0.4.12:4318/v1/traces", &private).is_ok());
/// ```
///
/// # Errors
///
/// [`UriError::TooLong`] if `uri` is longer than [`MAX_URI_LENGTH`] bytes, [`UriError::Invalid`]
/// if it does not parse, [`UriError::DisallowedScheme`] for a scheme other than `http`/`https`, and [`UriError::Insecure`] for plaintext HTTP that no exemption
/// covers.
///
/// # Security
///
/// The returned [`Url`] keeps the userinfo of the input; call
/// [`strip_userinfo`](crate::uri::strip_userinfo) before logging or displaying it.
pub fn secure_http_uri(uri: &str, options: &HttpOptions) -> Result<Url, UriError> {
    let url = parse(uri)?;
    match url.scheme() {
        "https" => return Ok(url),
        "http" => {}
        _ => return Err(disallowed(&url, &["https", "http"])),
    }
    let exempt = options.allow_insecure_http
        || url.host().is_some_and(|host| {
            is_localhost(&host) || (options.allow_private_ip_ranges && is_private_ipv4(&host))
        });
    if exempt { Ok(url) } else { Err(insecure(&url)) }
}

/// Validates a WebSocket endpoint URI.
///
/// `wss` is accepted. `ws` is accepted only for the localhost names (`localhost`, `127.0.0.1`,
/// `[::1]`) and is otherwise [`UriError::Insecure`]. Every other scheme, including `http` and
/// `https`, is [`UriError::DisallowedScheme`].
///
/// ```
/// use pawells_common::uri::{UriError, secure_ws_uri};
///
/// assert!(secure_ws_uri("wss://api.example.com/graphql").is_ok());
/// assert!(secure_ws_uri("ws://localhost:3000/graphql").is_ok());
/// assert!(matches!(
///     secure_ws_uri("ws://api.example.com/graphql"),
///     Err(UriError::Insecure { .. })
/// ));
/// ```
///
/// # Errors
///
/// [`UriError::TooLong`] if `uri` is longer than [`MAX_URI_LENGTH`] bytes, [`UriError::Invalid`]
/// if it does not parse, [`UriError::DisallowedScheme`] for a scheme other than `ws`/`wss`, and [`UriError::Insecure`] for `ws` to a non-localhost host.
///
/// # Security
///
/// The returned [`Url`] keeps the userinfo of the input; call
/// [`strip_userinfo`](crate::uri::strip_userinfo) before logging or displaying it.
pub fn secure_ws_uri(uri: &str) -> Result<Url, UriError> {
    let url = parse(uri)?;
    match url.scheme() {
        "wss" => Ok(url),
        "ws" if url.host().is_some_and(|host| is_localhost(&host)) => Ok(url),
        "ws" => Err(insecure(&url)),
        _ => Err(disallowed(&url, &["wss", "ws"])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn http(uri: &str) -> Result<Url, UriError> {
        secure_http_uri(uri, &HttpOptions::default())
    }

    fn http_with(uri: &str, options: HttpOptions) -> Result<Url, UriError> {
        secure_http_uri(uri, &options)
    }

    fn is_insecure(result: &Result<Url, UriError>) -> bool {
        matches!(result, Err(UriError::Insecure { .. }))
    }

    fn is_disallowed(result: &Result<Url, UriError>) -> bool {
        matches!(result, Err(UriError::DisallowedScheme { .. }))
    }

    #[test]
    fn http_accepts_https_and_keeps_components() {
        let url = http("https://api.example.com:8443/graphql?debug=true").unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("api.example.com"));
        assert_eq!(url.port(), Some(8443));
        assert_eq!(url.path(), "/graphql");
        assert_eq!(url.query(), Some("debug=true"));
        assert_eq!(
            http("https://api.example.com/graphql").unwrap().as_str(),
            "https://api.example.com/graphql"
        );
    }

    #[test]
    fn http_accepts_plaintext_for_localhost_names() {
        assert_eq!(
            http("http://localhost:3000/graphql").unwrap().host_str(),
            Some("localhost")
        );
        assert_eq!(
            http("http://127.0.0.1:3000/graphql").unwrap().host_str(),
            Some("127.0.0.1")
        );
        assert_eq!(
            http("http://[::1]:3000/graphql").unwrap().host_str(),
            Some("[::1]")
        );
        assert!(http("http://localhost").is_ok());
        assert!(http("http://[::1]:3000").is_ok());
        assert!(http("https://x").is_ok());
    }

    #[test]
    fn http_rejects_malformed_uris() {
        assert!(matches!(http("not-a-url"), Err(UriError::Invalid { .. })));
        assert!(matches!(http(""), Err(UriError::Invalid { .. })));
    }

    #[test]
    fn http_rejects_plaintext_to_other_hosts() {
        let error = http("http://api.example.com/graphql").unwrap_err();
        assert_eq!(
            error,
            UriError::Insecure {
                scheme: "http".into(),
                host: Some("api.example.com".into()),
            }
        );
        assert!(error.to_string().contains("plaintext"));
    }

    #[test]
    fn http_scheme_is_checked_before_any_exemption() {
        let permissive = HttpOptions {
            allow_private_ip_ranges: true,
            allow_insecure_http: true,
        };
        for (uri, options) in [
            ("ftp://localhost", HttpOptions::default()),
            ("file://127.0.0.1/x", HttpOptions::default()),
            ("ws://localhost", HttpOptions::default()),
            (
                "ftp://10.0.0.1",
                HttpOptions::default().with_allow_private_ip_ranges(true),
            ),
            (
                "ftp://api.example.com",
                HttpOptions::default().with_allow_insecure_http(true),
            ),
            (
                "file:///etc/passwd",
                HttpOptions::default().with_allow_insecure_http(true),
            ),
            (
                "wss://api.example.com",
                HttpOptions::default().with_allow_insecure_http(true),
            ),
            ("ws://127.0.0.1", permissive),
        ] {
            let result = http_with(uri, options);
            assert!(is_disallowed(&result), "{uri}: {result:?}");
            assert!(
                result.unwrap_err().to_string().contains("not allowed"),
                "{uri}"
            );
        }
    }

    #[test]
    fn http_rejects_private_ranges_by_default() {
        assert!(is_insecure(&http("http://10.0.4.12:4318/v1/traces")));
        assert!(is_insecure(&http_with(
            "http://192.168.1.5/v1/traces",
            HttpOptions::default().with_allow_private_ip_ranges(false),
        )));
        assert!(is_insecure(&http("http://api.example.com/graphql")));
        assert!(is_insecure(&http_with(
            "http://api.example.com/graphql",
            HttpOptions::default().with_allow_insecure_http(false),
        )));
    }

    #[test]
    fn http_private_range_opt_in_covers_exactly_the_documented_ranges() {
        let options = HttpOptions::default().with_allow_private_ip_ranges(true);
        for host in [
            "127.5.5.5",
            "10.0.4.12",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.5",
        ] {
            let url = http_with(&format!("http://{host}:4318/v1/traces"), options).unwrap();
            assert_eq!(url.scheme(), "http");
            assert_eq!(url.host_str(), Some(host));
        }
        for host in [
            "8.8.8.8",
            "api.example.com",
            "172.15.255.255",
            "172.32.0.0",
            "169.254.169.254",
            "0.0.0.0",
        ] {
            let result = http_with(&format!("http://{host}/v1/traces"), options);
            assert!(is_insecure(&result), "{host}");
        }
        // IPv6 private ranges are not covered by the opt-in.
        assert!(is_insecure(&http_with("http://[fd00::1]/", options)));
        assert!(is_insecure(&http_with(
            "http://[::ffff:10.0.0.1]/",
            options
        )));
    }

    #[test]
    fn http_allow_insecure_http_admits_any_http_host() {
        let options = HttpOptions::default().with_allow_insecure_http(true);
        let url = http_with("http://api.example.com/graphql", options).unwrap();
        assert_eq!(url.scheme(), "http");
        assert_eq!(url.host_str(), Some("api.example.com"));
        assert!(http_with("https://api.example.com/graphql", options).is_ok());
    }

    #[test]
    fn http_options_builders_and_default() {
        assert_eq!(
            HttpOptions::default(),
            HttpOptions {
                allow_private_ip_ranges: false,
                allow_insecure_http: false,
            }
        );
        let options = HttpOptions::default()
            .with_allow_private_ip_ranges(true)
            .with_allow_insecure_http(true);
        assert!(options.allow_private_ip_ranges && options.allow_insecure_http);
    }

    #[test]
    fn http_normalised_ipv4_forms_cannot_dodge_the_policy() {
        // The URL parser collapses these to the dotted quad, so they are localhost / private.
        for uri in [
            "http://0x7f.1/",
            "http://0x7f.0.0.1/",
            "http://0177.0.0.1/",
            "http://2130706433/",
            "http://127.1/",
            "http://127.000.000.001/",
        ] {
            assert_eq!(http(uri).unwrap().host_str(), Some("127.0.0.1"), "{uri}");
        }
        // 0xa.0.0.1 is 10.0.0.1: private, not localhost.
        assert!(is_insecure(&http("http://0xa.0.0.1/")));
        let options = HttpOptions::default().with_allow_private_ip_ranges(true);
        assert!(http_with("http://0xa.0.0.1/", options).is_ok());
        assert!(http_with("http://167772161/", options).is_ok());
        // 0x08080808 is 8.8.8.8: public.
        assert!(is_insecure(&http_with("http://0x08080808/", options)));
    }

    #[test]
    fn http_compressed_ipv6_loopback_is_localhost() {
        assert!(http("http://[0:0:0:0:0:0:0:1]/").is_ok());
        assert!(http("http://[0::1]/").is_ok());
        // An IPv4-mapped loopback is not one of the localhost names.
        assert!(is_insecure(&http("http://[::ffff:127.0.0.1]/")));
        assert!(is_insecure(&http("http://[::ffff:7f00:1]/")));
    }

    #[test]
    fn http_ipv6_zone_identifiers_do_not_parse() {
        assert!(matches!(
            http("http://[fe80::1%25eth0]/"),
            Err(UriError::Invalid { .. })
        ));
        assert!(matches!(
            http("http://[fe80::1%eth0]/"),
            Err(UriError::Invalid { .. })
        ));
    }

    #[test]
    fn http_scheme_and_host_are_case_insensitive() {
        assert!(http("HTTP://LOCALHOST:3000/").is_ok());
        assert!(http("HTTPS://API.EXAMPLE.COM/").is_ok());
        assert!(is_insecure(&http("HTTP://API.EXAMPLE.COM/")));
    }

    #[test]
    fn http_trailing_dot_localhost_is_a_different_name() {
        // `localhost.` is not one of the localhost names; it is never resolved to find out.
        assert!(is_insecure(&http("http://localhost./")));
        let options = HttpOptions::default().with_allow_private_ip_ranges(true);
        assert!(is_insecure(&http_with("http://localhost./", options)));
    }

    #[test]
    fn userinfo_never_appears_in_errors() {
        let secret = "hunter2";
        let results = [
            http(&format!("http://user:{secret}@api.example.com/")),
            http(&format!("ftp://user:{secret}@api.example.com/")),
            secure_ws_uri(&format!("ws://user:{secret}@api.example.com/")),
            secure_ws_uri(&format!("ftp://user:{secret}@api.example.com/")),
            http(&format!("http://user:{secret}@[::1/")),
        ];
        for result in results {
            let error = result.unwrap_err();
            assert!(!error.to_string().contains(secret), "{error}");
            assert!(!format!("{error:?}").contains(secret), "{error:?}");
        }
    }

    #[test]
    fn userinfo_is_kept_on_an_accepted_url() {
        let url = http("https://user:pw@api.example.com/").unwrap();
        assert_eq!(url.username(), "user");
        assert_eq!(url.password(), Some("pw"));
    }

    #[test]
    fn ws_accepts_wss_and_keeps_components() {
        let url = secure_ws_uri("wss://api.example.com:8443/graphql?debug=true").unwrap();
        assert_eq!(url.scheme(), "wss");
        assert_eq!(url.host_str(), Some("api.example.com"));
        assert_eq!(url.port(), Some(8443));
        assert_eq!(url.path(), "/graphql");
        assert_eq!(url.query(), Some("debug=true"));
        assert_eq!(
            secure_ws_uri("wss://api.example.com/graphql")
                .unwrap()
                .as_str(),
            "wss://api.example.com/graphql"
        );
    }

    #[test]
    fn ws_accepts_plaintext_for_localhost_names() {
        assert_eq!(
            secure_ws_uri("ws://localhost:3000/graphql")
                .unwrap()
                .host_str(),
            Some("localhost")
        );
        assert_eq!(
            secure_ws_uri("ws://127.0.0.1:3000/graphql")
                .unwrap()
                .host_str(),
            Some("127.0.0.1")
        );
        assert_eq!(
            secure_ws_uri("ws://[::1]:3000/graphql").unwrap().host_str(),
            Some("[::1]")
        );
        assert!(secure_ws_uri("WS://LOCALHOST/").is_ok());
        assert!(secure_ws_uri("ws://0x7f.1/").is_ok());
    }

    #[test]
    fn ws_rejects_malformed_uris() {
        assert!(matches!(
            secure_ws_uri("not-a-url"),
            Err(UriError::Invalid { .. })
        ));
    }

    #[test]
    fn ws_rejects_plaintext_to_other_hosts() {
        let error = secure_ws_uri("ws://api.example.com/graphql").unwrap_err();
        assert_eq!(
            error,
            UriError::Insecure {
                scheme: "ws".into(),
                host: Some("api.example.com".into()),
            }
        );
        assert!(is_insecure(&secure_ws_uri("ws://10.0.0.1/")));
        assert!(is_insecure(&secure_ws_uri("ws://localhost./")));
        assert!(is_insecure(&secure_ws_uri("ws://[::ffff:127.0.0.1]/")));
    }

    #[test]
    fn ws_rejects_every_other_scheme() {
        for uri in [
            "http://localhost",
            "https://api.example.com",
            "ftp://localhost",
            "file:///x",
        ] {
            let result = secure_ws_uri(uri);
            assert!(is_disallowed(&result), "{uri}: {result:?}");
        }
    }

    #[test]
    fn overlong_uris_are_rejected_without_echoing_them() {
        let base = "https://user:hunter2@example.com/";
        let fits = format!("{base}{}", "a".repeat(MAX_URI_LENGTH - base.len()));
        assert!(http(&fits).is_ok());
        let over = format!("{fits}a");
        for result in [
            http(&over),
            secure_ws_uri(&format!("{}aa", over.replacen("https", "wss", 1))),
        ] {
            let error = result.unwrap_err();
            assert!(matches!(
                error,
                UriError::TooLong {
                    max: MAX_URI_LENGTH,
                    ..
                }
            ));
            assert!(!error.to_string().contains("hunter2"));
            assert!(!format!("{error:?}").contains("hunter2"));
        }
    }
}
