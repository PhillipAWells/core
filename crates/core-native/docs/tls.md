# pawells-core-native: tls module

Builders for `rustls` client and server configurations, in `pawells_core_native::tls` behind the `tls` feature. Every builder uses the `aws-lc-rs` provider explicitly; no process-wide default provider is installed. In TLS 1.3 both ends prefer a hybrid post-quantum key exchange (X25519MLKEM768) and fall back to a classical one with a peer that does not support it. Protocol versions are the rustls safe defaults (TLS 1.2 and 1.3). The feature turns on `rustls`, `rustls-native-certs` and `thiserror`.

The builders return `rustls` types (`RootCertStore`, `ClientConfig`, `ServerConfig`) and do not wrap them. A caller that names these types must depend on the same `rustls` major version as this crate, and a `rustls` major (before 1.0, minor) upgrade is a breaking change of this crate.

The feature enables `aws_lc_rs` in `rustls`. A program that also enables its `ring` feature has two providers, so `rustls` cannot choose a default: pass one to its own builders (`builder_with_provider`) or call `CryptoProvider::install_default`. Building `aws-lc-rs` needs a C compiler; some targets need [more tools](https://aws.github.io/aws-lc-rs/requirements/).

## Usage

```rust,no_run
use pawells_core_native::tls::{client_config, client_config_with_pem_file};

// Operating-system trust roots.
let _default = client_config()?;

// A PEM CA bundle replaces the native roots.
let _private_ca = client_config_with_pem_file("/etc/ssl/private-ca.pem")?;
# Ok::<(), pawells_core_native::tls::TlsError>(())
```

## Contract

All items are exported from `pawells_core_native::tls`. Key material is never logged and never part of an error or `Debug` output.

- `native_root_store() -> Result<RootCertStore, TlsError>`: operating-system roots through `rustls-native-certs`. When the `SSL_CERT_FILE` or `SSL_CERT_DIR` environment variable is set, the certificates it names replace the platform store entirely. Unparseable certificates are skipped, and a source that fails to load (an unreadable file, directory or platform store query) is not fatal while at least one root loads; only zero usable roots is `NoNativeRoots`. For deterministic trust use `pem_root_store_file` or `client_config_with_pem_file`.
- `native_root_store_report() -> Result<(RootCertStore, NativeRootsReport), TlsError>`: the same store plus the load outcome, with the same error. A caller that requires a clean load checks the counts itself.
- `NativeRootsReport`: `#[non_exhaustive]`, `Debug + Clone + Copy + PartialEq + Eq`; public `usize` fields `added`, `skipped` (found but not usable as trust anchors) and `load_errors` (sources that failed to load). Counts only: never paths, operating-system detail or certificate bytes.
- `pem_root_store(&[u8])` and `pem_root_store_file(impl AsRef<Path>)`: roots from a PEM CA bundle with one or more certificates. Empty or malformed PEM is `InvalidCertificates`; a certificate that is not a valid trust anchor is `InvalidTrustAnchor`; an unreadable file, a path that is not a regular file or a file larger than 10 MiB is `BundleUnreadable`.
- `client_config()`: native roots, under the rules of `native_root_store`. `client_config_with_pem(&[u8])` and `client_config_with_pem_file(path)`: the bundle replaces the native roots entirely. No client authentication.
- `server_config(cert_chain_pem, key_pem)`: a certificate chain and one private key (PKCS#8, PKCS#1 `BEGIN RSA PRIVATE KEY` or SEC1 `BEGIN EC PRIVATE KEY`); no client authentication. A missing or malformed key is `InvalidKey`; a key that does not match the end-entity certificate is `Config`.
- `TlsError`: `#[non_exhaustive]`, `Debug + Clone + Copy + PartialEq + Eq`; fixed messages that never echo paths, certificate bytes or key bytes.

## Tests

`tests/tls.rs` uses the committed openssl-generated files of `tests/fixtures/` (its `README.md` lists them and the commands). It covers handshakes, the post-quantum key exchange and its fallback, the PEM forms, rejected input, a mismatched key and, in child processes with `SSL_CERT_FILE` and `SSL_CERT_DIR` set, the environment override. Unit tests in `src/tls.rs` cover the native-roots counts with fixture certificates. No test reads the live platform store.
