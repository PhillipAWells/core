//! rustls configuration builders with the `aws-lc-rs` crypto provider.
//!
//! Both ends prefer a hybrid post-quantum key exchange (X25519MLKEM768) in TLS 1.3 and fall back to
//! a classical one with a peer that does not support it.
//!
//! The builders return rustls types (`RootCertStore`, `ClientConfig`, `ServerConfig`), so callers
//! must use the same rustls major version as this crate.
//!
//! Native roots come from `rustls-native-certs`. When the `SSL_CERT_FILE` or `SSL_CERT_DIR`
//! environment variable is set, the certificates it names replace the platform store entirely.
//! Certificates that cannot be parsed are skipped, and a source that cannot be read (for example
//! an unreadable file or directory) is not fatal while at least one root loads; only a store with
//! no usable root is an error. [`native_root_store_report`] makes the skipped and failed counts
//! observable. For deterministic trust, use [`pem_root_store_file`] or
//! [`client_config_with_pem_file`].

use std::path::Path;
use std::sync::Arc;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore, ServerConfig};

/// Failure while building a TLS configuration.
///
/// Messages are fixed text; they never carry certificate or key bytes, file paths or operating
/// system detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum TlsError {
    /// The operating-system trust store yielded no usable root certificate.
    #[error("no usable native root certificates")]
    NoNativeRoots,
    /// A PEM CA bundle file could not be read.
    #[error("CA bundle could not be read")]
    BundleUnreadable,
    /// The PEM input is malformed or contains no certificate.
    #[error("invalid or empty PEM certificate data")]
    InvalidCertificates,
    /// A certificate in the PEM CA bundle was rejected as a trust anchor.
    #[error("CA bundle contains an unusable certificate")]
    InvalidTrustAnchor,
    /// The PEM input holds no private key or a malformed one.
    #[error("invalid or missing PEM private key")]
    InvalidKey,
    /// rustls rejected the configuration, for example a key that does not match the certificate.
    #[error("TLS configuration rejected")]
    Config,
}

/// Counts from loading the operating-system trust store.
///
/// Counts only: a report never carries paths, operating-system detail or certificate bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct NativeRootsReport {
    /// Certificates added to the root store.
    pub added: usize,
    /// Certificates found but skipped because they could not be parsed as trust anchors.
    pub skipped: usize,
    /// Sources (a file, a directory entry or a platform store query) that failed to load.
    pub load_errors: usize,
}

/// Builds a root store from the operating-system trust store.
///
/// `SSL_CERT_FILE` and `SSL_CERT_DIR`, when set, replace the platform store. Unparseable
/// certificates are skipped and load errors of individual sources are ignored while at least one
/// root loads. Use [`native_root_store_report`] to observe the skipped and failed counts, or
/// [`pem_root_store_file`] for deterministic trust.
///
/// # Errors
///
/// [`TlsError::NoNativeRoots`] when no certificate could be loaded and accepted.
pub fn native_root_store() -> Result<RootCertStore, TlsError> {
    native_root_store_report().map(|(roots, _)| roots)
}

/// Builds a root store from the operating-system trust store and reports what was added, skipped
/// and failed to load.
///
/// The store is the same as [`native_root_store`] returns. A caller that requires a clean load
/// checks `report.load_errors == 0` and `report.skipped == 0` itself.
///
/// # Errors
///
/// [`TlsError::NoNativeRoots`] when no certificate could be loaded and accepted.
///
/// # Examples
///
/// ```no_run
/// let (roots, report) = pawells_core_native::tls::native_root_store_report()?;
/// assert_eq!(roots.len(), report.added);
/// if report.load_errors > 0 {
///     // Part of the store (for example a path in `SSL_CERT_DIR`) could not be read.
/// }
/// # Ok::<(), pawells_core_native::tls::TlsError>(())
/// ```
pub fn native_root_store_report() -> Result<(RootCertStore, NativeRootsReport), TlsError> {
    let loaded = rustls_native_certs::load_native_certs();
    roots_with_report(loaded.certs, loaded.errors.len())
}

/// Adds the parsable certificates of `certs`; zero added is [`TlsError::NoNativeRoots`].
fn roots_with_report(
    certs: Vec<CertificateDer<'static>>,
    load_errors: usize,
) -> Result<(RootCertStore, NativeRootsReport), TlsError> {
    let mut roots = RootCertStore::empty();
    let (added, skipped) = roots.add_parsable_certificates(certs);
    if added == 0 {
        return Err(TlsError::NoNativeRoots);
    }
    Ok((
        roots,
        NativeRootsReport {
            added,
            skipped,
            load_errors,
        },
    ))
}

/// Builds a root store from a PEM CA bundle, replacing any default roots.
///
/// # Errors
///
/// [`TlsError::InvalidCertificates`] for malformed or empty input and
/// [`TlsError::InvalidTrustAnchor`] when a certificate cannot be used as a trust anchor.
pub fn pem_root_store(pem: &[u8]) -> Result<RootCertStore, TlsError> {
    let certs = parse_certs(pem)?;
    let mut roots = RootCertStore::empty();
    for cert in certs {
        roots.add(cert).map_err(|_| TlsError::InvalidTrustAnchor)?;
    }
    Ok(roots)
}

// Largest CA bundle file `pem_root_store_file` reads: 10 MiB.
const MAX_BUNDLE_BYTES: u64 = 10 * 1024 * 1024;

fn read_bundle(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::{Error, ErrorKind, Read};

    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(Error::from(ErrorKind::InvalidInput));
    }
    let mut bytes = Vec::new();
    file.take(MAX_BUNDLE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BUNDLE_BYTES {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    Ok(bytes)
}

/// Builds a root store from a PEM CA bundle file.
///
/// # Errors
///
/// [`TlsError::BundleUnreadable`] when the path is not a regular file, the file cannot be read
/// or it is larger than 10 MiB, plus the errors of [`pem_root_store`].
pub fn pem_root_store_file(path: impl AsRef<Path>) -> Result<RootCertStore, TlsError> {
    let bytes = read_bundle(path.as_ref()).map_err(|_| TlsError::BundleUnreadable)?;
    pem_root_store(&bytes)
}

/// Builds a client configuration trusting the operating-system roots (see [`native_root_store`],
/// including its `SSL_CERT_FILE` and `SSL_CERT_DIR` override and partial-load rules).
///
/// # Errors
///
/// See [`native_root_store`] and [`TlsError::Config`].
pub fn client_config() -> Result<ClientConfig, TlsError> {
    client_config_from_roots(native_root_store()?)
}

/// Builds a client configuration trusting only the roots in a PEM CA bundle.
///
/// # Errors
///
/// See [`pem_root_store`] and [`TlsError::Config`].
pub fn client_config_with_pem(pem: &[u8]) -> Result<ClientConfig, TlsError> {
    client_config_from_roots(pem_root_store(pem)?)
}

/// Builds a client configuration trusting only the roots in a PEM CA bundle file.
///
/// # Errors
///
/// See [`pem_root_store_file`] and [`TlsError::Config`].
pub fn client_config_with_pem_file(path: impl AsRef<Path>) -> Result<ClientConfig, TlsError> {
    client_config_from_roots(pem_root_store_file(path)?)
}

/// Builds a server configuration without client authentication from a PEM certificate chain and a
/// PEM private key (PKCS#8, PKCS#1 or SEC1).
///
/// # Errors
///
/// [`TlsError::InvalidCertificates`], [`TlsError::InvalidKey`] or [`TlsError::Config`].
pub fn server_config(cert_chain_pem: &[u8], key_pem: &[u8]) -> Result<ServerConfig, TlsError> {
    let chain = parse_certs(cert_chain_pem)?;
    let key = PrivateKeyDer::from_pem_slice(key_pem).map_err(|_| TlsError::InvalidKey)?;
    ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|_| TlsError::Config)?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(|_| TlsError::Config)
}

fn client_config_from_roots(roots: RootCertStore) -> Result<ClientConfig, TlsError> {
    Ok(ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|_| TlsError::Config)?
        .with_root_certificates(roots)
        .with_no_client_auth())
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

fn parse_certs(pem: &[u8]) -> Result<Vec<CertificateDer<'static>>, TlsError> {
    let certs = CertificateDer::pem_slice_iter(pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| TlsError::InvalidCertificates)?;
    if certs.is_empty() {
        return Err(TlsError::InvalidCertificates);
    }
    Ok(certs)
}

/// Compiles and runs the fenced `rust` blocks of `docs/tls.md` under `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../docs/tls.md")]
struct ReadmeDoctests;

#[cfg(test)]
mod tests {
    use super::*;

    const CA: &[u8] = include_bytes!("../tests/fixtures/ca.pem");
    const OTHER_CA: &[u8] = include_bytes!("../tests/fixtures/other-ca.pem");

    #[test]
    fn report_counts_added_skipped_and_load_errors() {
        let mut certs = parse_certs(CA).unwrap();
        certs.extend(parse_certs(OTHER_CA).unwrap());
        certs.push(CertificateDer::from(vec![0u8, 1, 2, 3]));
        let (roots, report) = roots_with_report(certs, 2).unwrap();
        assert_eq!(roots.len(), 2);
        assert_eq!(
            report,
            NativeRootsReport {
                added: 2,
                skipped: 1,
                load_errors: 2,
            }
        );
    }

    #[test]
    fn no_usable_root_is_an_error_whatever_the_load_errors() {
        assert_eq!(
            roots_with_report(Vec::new(), 0).unwrap_err(),
            TlsError::NoNativeRoots
        );
        let junk = vec![CertificateDer::from(vec![0u8; 8])];
        assert_eq!(
            roots_with_report(junk, 3).unwrap_err(),
            TlsError::NoNativeRoots
        );
    }
}
