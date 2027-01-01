#![cfg(feature = "tls")]

//! Handshakes between rustls ends built by this crate, using certificates generated once with
//! openssl and committed under `tests/fixtures` (see `tests/fixtures/README.md`: a test-only CA,
//! a `localhost` server certificate and key, an unrelated CA, a key that matches no certificate,
//! and self-signed PKCS#1 and SEC1 key pairs; all valid for 100 years).

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use pawells_core_native::tls::{
    NativeRootsReport, TlsError, client_config, client_config_with_pem,
    client_config_with_pem_file, native_root_store, native_root_store_report, pem_root_store,
    pem_root_store_file, server_config,
};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, ClientConnection, NamedGroup, ServerConfig, ServerConnection};

const CA: &[u8] = include_bytes!("fixtures/ca.pem");
const OTHER_CA: &[u8] = include_bytes!("fixtures/other-ca.pem");
const SERVER_CERT: &[u8] = include_bytes!("fixtures/server.pem");
const SERVER_KEY: &[u8] = include_bytes!("fixtures/server.key");
const MISMATCH_KEY: &[u8] = include_bytes!("fixtures/mismatch.key");
const RSA_PKCS1_CERT: &[u8] = include_bytes!("fixtures/rsa-pkcs1.pem");
const RSA_PKCS1_KEY: &[u8] = include_bytes!("fixtures/rsa-pkcs1.key");
const EC_SEC1_CERT: &[u8] = include_bytes!("fixtures/ec-sec1.pem");
const EC_SEC1_KEY: &[u8] = include_bytes!("fixtures/ec-sec1.key");

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

/// Pumps bytes between the two ends until both finish the handshake.
fn handshake(
    client: &mut ClientConnection,
    server: &mut ServerConnection,
) -> Result<(), rustls::Error> {
    for _ in 0..16 {
        let mut buf = Vec::new();
        client.write_tls(&mut buf).unwrap();
        if !buf.is_empty() {
            server.read_tls(&mut buf.as_slice()).unwrap();
            server.process_new_packets()?;
        }
        let mut buf = Vec::new();
        server.write_tls(&mut buf).unwrap();
        if !buf.is_empty() {
            client.read_tls(&mut buf.as_slice()).unwrap();
            client.process_new_packets()?;
        }
        if !client.is_handshaking() && !server.is_handshaking() {
            return Ok(());
        }
    }
    Ok(())
}

fn connect(trusted_pem: &[u8], name: &'static str) -> (ClientConnection, ServerConnection) {
    let client_cfg = client_config_with_pem(trusted_pem).unwrap();
    let server_cfg = server_config(SERVER_CERT, SERVER_KEY).unwrap();
    let client =
        ClientConnection::new(Arc::new(client_cfg), ServerName::try_from(name).unwrap()).unwrap();
    let server = ServerConnection::new(Arc::new(server_cfg)).unwrap();
    (client, server)
}

#[test]
fn handshake_succeeds_with_generated_ca() {
    let (mut client, mut server) = connect(CA, "localhost");
    handshake(&mut client, &mut server).unwrap();
    assert!(!client.is_handshaking());
    assert!(!server.is_handshaking());
}

#[test]
fn handshake_uses_a_post_quantum_key_exchange() {
    let (mut client, mut server) = connect(CA, "localhost");
    handshake(&mut client, &mut server).unwrap();
    let group = client.negotiated_key_exchange_group().unwrap().name();
    assert_eq!(group, NamedGroup::X25519MLKEM768);
}

#[test]
fn either_end_falls_back_for_a_peer_without_post_quantum_groups() {
    let classical = || {
        let mut provider = rustls::crypto::aws_lc_rs::default_provider();
        provider
            .kx_groups
            .retain(|group| group.name() == NamedGroup::X25519);
        Arc::new(provider)
    };
    let name = || ServerName::try_from("localhost").unwrap();

    let client_cfg = ClientConfig::builder_with_provider(classical())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(pem_root_store(CA).unwrap())
        .with_no_client_auth();
    let mut client = ClientConnection::new(Arc::new(client_cfg), name()).unwrap();
    let (_, mut server) = connect(CA, "localhost");
    handshake(&mut client, &mut server).unwrap();
    let group = client.negotiated_key_exchange_group().unwrap().name();
    assert_eq!(group, NamedGroup::X25519);

    let chain = CertificateDer::pem_slice_iter(SERVER_CERT)
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let server_cfg = ServerConfig::builder_with_provider(classical())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, PrivateKeyDer::from_pem_slice(SERVER_KEY).unwrap())
        .unwrap();
    let mut server = ServerConnection::new(Arc::new(server_cfg)).unwrap();
    let (mut client, _) = connect(CA, "localhost");
    handshake(&mut client, &mut server).unwrap();
    let group = client.negotiated_key_exchange_group().unwrap().name();
    assert_eq!(group, NamedGroup::X25519);
}

#[test]
fn handshake_fails_with_unrelated_ca() {
    let (mut client, mut server) = connect(OTHER_CA, "localhost");
    assert!(handshake(&mut client, &mut server).is_err());
}

#[test]
fn handshake_fails_for_wrong_name() {
    let (mut client, mut server) = connect(CA, "example.invalid");
    assert!(handshake(&mut client, &mut server).is_err());
}

#[test]
fn pem_override_loads_from_file_and_bytes() {
    assert_eq!(pem_root_store(CA).unwrap().len(), 1);
    assert_eq!(pem_root_store_file(fixture("ca.pem")).unwrap().len(), 1);
    client_config_with_pem_file(fixture("ca.pem")).unwrap();
}

#[test]
fn bundle_with_several_certificates_loads_all() {
    let mut bundle = CA.to_vec();
    bundle.extend_from_slice(OTHER_CA);
    assert_eq!(pem_root_store(&bundle).unwrap().len(), 2);
}

#[test]
fn missing_file_is_rejected_without_echoing_the_path() {
    let err = pem_root_store_file(fixture("absent-marker.pem")).unwrap_err();
    assert_eq!(err, TlsError::BundleUnreadable);
    assert!(!format!("{err} {err:?}").contains("absent-marker"));
}

#[test]
fn directory_and_oversized_files_are_rejected() {
    let dir = std::env::temp_dir();
    assert_eq!(
        pem_root_store_file(&dir).unwrap_err(),
        TlsError::BundleUnreadable
    );
    let big = dir.join(format!("pawells-tls-big-{}.pem", std::process::id()));
    std::fs::write(&big, vec![b'#'; 10 * 1024 * 1024 + 1]).unwrap();
    let result = pem_root_store_file(&big);
    std::fs::remove_file(&big).unwrap();
    assert_eq!(result.unwrap_err(), TlsError::BundleUnreadable);
}

#[test]
fn empty_and_malformed_pem_are_rejected() {
    assert_eq!(
        pem_root_store(b"").unwrap_err(),
        TlsError::InvalidCertificates
    );
    assert_eq!(
        pem_root_store(b"not a pem file").unwrap_err(),
        TlsError::InvalidCertificates
    );
    let broken = b"-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n";
    assert_eq!(
        pem_root_store(broken).unwrap_err(),
        TlsError::InvalidCertificates
    );
}

#[test]
fn garbage_certificate_body_is_not_a_trust_anchor() {
    let junk = b"-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
    assert_eq!(
        pem_root_store(junk).unwrap_err(),
        TlsError::InvalidTrustAnchor
    );
}

#[test]
fn server_config_rejects_bad_inputs() {
    assert_eq!(
        server_config(b"", SERVER_KEY).unwrap_err(),
        TlsError::InvalidCertificates
    );
    assert_eq!(
        server_config(SERVER_CERT, b"").unwrap_err(),
        TlsError::InvalidKey
    );
    // A certificate in the key slot holds no private key.
    assert_eq!(
        server_config(SERVER_CERT, CA).unwrap_err(),
        TlsError::InvalidKey
    );
}

#[test]
fn errors_do_not_echo_key_material() {
    let err = server_config(SERVER_CERT, b"-----BEGIN PRIVATE KEY-----\nSECRETXX\n").unwrap_err();
    assert!(!format!("{err} {err:?}").contains("SECRETXX"));
}

#[test]
fn server_config_rejects_a_key_that_does_not_match_the_certificate() {
    assert_eq!(
        server_config(SERVER_CERT, MISMATCH_KEY).unwrap_err(),
        TlsError::Config
    );
}

#[test]
fn server_config_loads_pkcs1_and_sec1_keys() {
    assert!(RSA_PKCS1_KEY.starts_with(b"-----BEGIN RSA PRIVATE KEY-----"));
    assert!(EC_SEC1_KEY.starts_with(b"-----BEGIN EC PRIVATE KEY-----"));
    server_config(RSA_PKCS1_CERT, RSA_PKCS1_KEY).unwrap();
    server_config(EC_SEC1_CERT, EC_SEC1_KEY).unwrap();
}

#[test]
fn native_roots_report_message_is_fixed() {
    assert_eq!(
        TlsError::NoNativeRoots.to_string(),
        "no usable native root certificates"
    );
}

/// Names the child test a process should run; unset in the parent test process.
const CHILD: &str = "PAWELLS_TLS_CHILD";

/// Runs the test `name` of this binary in a child process with the given `SSL_CERT_FILE` and
/// `SSL_CERT_DIR`, so the environment of this process (shared with every other test) never
/// changes.
fn run_child(name: &str, file: Option<PathBuf>, dir: Option<PathBuf>) {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([name, "--exact", "--test-threads=1"])
        .env(CHILD, name)
        .env_remove("SSL_CERT_FILE")
        .env_remove("SSL_CERT_DIR");
    if let Some(file) = file {
        command.env("SSL_CERT_FILE", file);
    }
    if let Some(dir) = dir {
        command.env("SSL_CERT_DIR", dir);
    }
    let output = command.output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("1 passed"), "{stdout}");
}

fn is_child(name: &str) -> bool {
    std::env::var(CHILD).as_deref() == Ok(name)
}

#[test]
fn env_override_replaces_the_store_and_counts_load_errors() {
    run_child(
        "child_env_override_with_missing_dir",
        Some(fixture("ca.pem")),
        Some(fixture("absent-dir")),
    );
}

#[test]
fn child_env_override_with_missing_dir() {
    if !is_child("child_env_override_with_missing_dir") {
        return;
    }
    // `SSL_CERT_FILE` holds the one test CA; the missing `SSL_CERT_DIR` is one load error that
    // is not fatal because a root loaded.
    let (roots, report) = native_root_store_report().unwrap();
    assert_eq!(roots.len(), 1);
    let NativeRootsReport {
        added,
        skipped,
        load_errors,
        ..
    } = report;
    assert_eq!((added, skipped, load_errors), (1, 0, 1));
    assert_eq!(native_root_store().unwrap().len(), 1);
    client_config().unwrap();
}

#[test]
fn unreadable_env_override_leaves_no_roots() {
    run_child(
        "child_unreadable_env_override",
        Some(fixture("absent-marker.pem")),
        None,
    );
}

#[test]
fn child_unreadable_env_override() {
    if !is_child("child_unreadable_env_override") {
        return;
    }
    let err = native_root_store_report().unwrap_err();
    assert_eq!(err, TlsError::NoNativeRoots);
    assert!(!format!("{err} {err:?}").contains("absent-marker"));
    assert_eq!(native_root_store().unwrap_err(), TlsError::NoNativeRoots);
    assert_eq!(client_config().unwrap_err(), TlsError::NoNativeRoots);
}
