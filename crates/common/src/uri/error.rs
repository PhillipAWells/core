//! The error type returned by every policy check.

use crate::uri::host::PrivateHost;

/// Why a URI was rejected.
///
/// No variant carries or prints the userinfo (`user:password@`) of the input URI, so an error is
/// safe to log.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum UriError {
    /// The input is not a valid absolute URI. The input is not echoed, because it may contain
    /// credentials that cannot be separated out of text that does not parse. The parser's reason
    /// is the [`source`](std::error::Error::source), not part of the message, so an error chain
    /// prints it once.
    #[error("invalid URI")]
    Invalid {
        /// The parser's reason.
        source: url::ParseError,
    },

    /// The input is longer than [`MAX_URI_LENGTH`](crate::uri::MAX_URI_LENGTH) bytes and was not
    /// parsed. Only the lengths are reported, never the input.
    #[error("invalid URI: {length} bytes exceeds the limit of {max} bytes")]
    TooLong {
        /// The input length in bytes.
        length: usize,
        /// The limit in bytes.
        max: usize,
    },

    /// The scheme is not one the check accepts.
    #[error("URI scheme `{scheme}` is not allowed; expected one of: {}", .allowed.join(", "))]
    DisallowedScheme {
        /// The rejected scheme, lowercase and without a colon.
        scheme: String,
        /// The schemes the check would have accepted.
        allowed: Vec<String>,
    },

    /// The scheme is a plaintext transport that the policy does not permit for this host.
    #[error(
        "plaintext scheme `{scheme}`{} is not permitted; use a secure scheme (for example https or wss) or explicitly opt in to plaintext transport",
        host_suffix(.host)
    )]
    Insecure {
        /// The plaintext scheme, lowercase and without a colon.
        scheme: String,
        /// The URI's host, if it has one. Never includes userinfo.
        host: Option<String>,
    },

    /// The host is a private, loopback, link-local or unspecified address and the policy blocks
    /// those.
    #[error("{0}")]
    PrivateHost(PrivateHost),

    /// The URI has no host (or an empty one) and the policy blocks private hosts, so a host is
    /// required: a host-less URI cannot be checked.
    #[error(
        "URI with scheme `{scheme}` has no host; a host is required when private hosts are blocked"
    )]
    MissingHost {
        /// The scheme, lowercase and without a colon.
        scheme: String,
    },
}

/// Renders the optional host as ` for host `h``, or nothing.
fn host_suffix(host: &Option<String>) -> String {
    host.as_deref()
        .map_or_else(String::new, |host| format!(" for host `{host}`"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::uri::host::HostClass;

    #[test]
    fn display_of_each_variant() {
        let invalid = UriError::Invalid {
            source: url::ParseError::RelativeUrlWithoutBase,
        };
        assert_eq!(invalid.to_string(), "invalid URI");
        let source = std::error::Error::source(&invalid).map(ToString::to_string);
        assert_eq!(source.as_deref(), Some("relative URL without a base"));

        let missing = UriError::MissingHost {
            scheme: "mailto".into(),
        };
        assert_eq!(
            missing.to_string(),
            "URI with scheme `mailto` has no host; a host is required when private hosts are blocked"
        );

        let too_long = UriError::TooLong {
            length: 9000,
            max: 8192,
        };
        assert_eq!(
            too_long.to_string(),
            "invalid URI: 9000 bytes exceeds the limit of 8192 bytes"
        );

        let scheme = UriError::DisallowedScheme {
            scheme: "ftp".into(),
            allowed: vec!["https".into(), "http".into()],
        };
        assert_eq!(
            scheme.to_string(),
            "URI scheme `ftp` is not allowed; expected one of: https, http"
        );

        let insecure = UriError::Insecure {
            scheme: "http".into(),
            host: Some("example.com".into()),
        };
        assert!(
            insecure
                .to_string()
                .starts_with("plaintext scheme `http` for host `example.com` is not permitted")
        );

        let no_host = UriError::Insecure {
            scheme: "nats".into(),
            host: None,
        };
        assert!(
            no_host
                .to_string()
                .starts_with("plaintext scheme `nats` is not permitted")
        );

        let private = UriError::PrivateHost(PrivateHost {
            hostname: "10.0.0.1".into(),
            class: HostClass::Private,
            embedded_ipv4: None,
        });
        assert!(private.to_string().contains("10.0.0.1"));
    }
}
