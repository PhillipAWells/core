//! Transport-security policy for URIs.
//!
//! `pawells_common::uri` answers one question before a client sends credentials to, or a server fetches, a
//! configured URI: is this endpoint acceptable? Three entry points cover the common cases:
//!
//! - [`secure_http_uri`] requires `https`, with narrow, explicit exemptions for `http`.
//! - [`secure_ws_uri`] requires `wss`, with `ws` only for localhost.
//! - [`secure_uri`] applies a caller-defined [`UriPolicy`]: a scheme allowlist, a plaintext
//!   policy and an optional private-host block (SSRF protection).
//!
//! [`classify_host`] and [`classify_private_host`] expose the host classification behind the
//! private-host block.
//!
//! Host names are **never resolved**. Only the special-use `localhost` names are classified (as
//! loopback); any other DNS name can still point at a private address, or be rebound to one after a
//! check. Callers who need that guarantee must resolve the name themselves, check the resulting
//! addresses and connect to the address they checked.
//!
//! ```
//! use pawells_common::uri::{HttpOptions, secure_http_uri};
//!
//! let url = secure_http_uri("https://api.example.com/graphql", &HttpOptions::default())?;
//! assert_eq!(url.host_str(), Some("api.example.com"));
//!
//! // Plaintext HTTP to a public host is rejected.
//! assert!(secure_http_uri("http://api.example.com/", &HttpOptions::default()).is_err());
//! # Ok::<(), pawells_common::uri::UriError>(())
//! ```

mod error;
mod host;
mod policy;
mod web;

pub use error::UriError;
pub use host::{HostClass, PrivateHost, classify_host, classify_private_host};
pub use policy::{UriPolicy, secure_uri, strip_userinfo};
pub use web::{HttpOptions, MAX_URI_LENGTH, secure_http_uri, secure_ws_uri};

/// Compiles and runs the fenced `rust` blocks of `README.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../../docs/uri/README.md")]
struct ReadmeDoctests;
