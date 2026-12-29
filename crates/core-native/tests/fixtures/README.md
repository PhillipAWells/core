# Test fixtures

Test-only certificates and keys for `tests/tls.rs`, `tests/http_client.rs` and the unit tests of `http_client`. They protect nothing: they are generated once with openssl and committed, and tests never generate keys. Never use any of them outside tests. Every certificate is valid for 100 years (`-days 36500`).

| File | Content |
|---|---|
| `ca.pem` | test CA certificate `CN=Test CA` (its key is not kept) |
| `other-ca.pem` | an unrelated CA certificate `CN=Other Test CA` (its key is not kept) |
| `server.pem`, `server.key` | `localhost` server certificate issued by `ca.pem`, and its PKCS#8 P-256 key |
| `mismatch.key` | a PKCS#8 P-256 key that belongs to no certificate here |
| `rsa-pkcs1.pem`, `rsa-pkcs1.key` | self-signed `localhost` certificate and its RSA key in PKCS#1 form (`BEGIN RSA PRIVATE KEY`) |
| `ec-sec1.pem`, `ec-sec1.key` | self-signed `localhost` certificate and its P-256 key in SEC1 form (`BEGIN EC PRIVATE KEY`) |

The files were generated with the commands below, in an empty directory. In Git Bash on Windows, first `export MSYS_NO_PATHCONV=1` so that `-subj` is not rewritten as a path. Keep only the files listed above. Line endings must be LF: an OpenSSL built for Windows writes CRLF, so convert the output (for example `sed -i 's/\r$//' *.pem *.key`).

```sh
# The two CAs.
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout ca-tmp.key -out ca.pem \
  -sha256 -days 36500 -subj "/CN=Test CA" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout other-ca-tmp.key -out other-ca.pem \
  -sha256 -days 36500 -subj "/CN=Other Test CA" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign"

# The server certificate, issued by `ca.pem`.
openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout server.key -out server.csr \
  -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost" \
  -addext "basicConstraints=critical,CA:FALSE" -addext "extendedKeyUsage=serverAuth"
openssl x509 -req -in server.csr -CA ca.pem -CAkey ca-tmp.key -copy_extensions copy \
  -sha256 -days 36500 -out server.pem

# A key that matches no certificate.
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out mismatch.key

# PKCS#1.
openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out rsa-tmp.key
openssl pkey -in rsa-tmp.key -traditional -out rsa-pkcs1.key
openssl req -x509 -new -key rsa-pkcs1.key -sha256 -days 36500 -subj "/CN=localhost" \
  -addext "subjectAltName=DNS:localhost" -addext "basicConstraints=critical,CA:FALSE" -out rsa-pkcs1.pem

# SEC1.
openssl ecparam -name prime256v1 -genkey -noout -out ec-sec1.key
openssl req -x509 -new -key ec-sec1.key -sha256 -days 36500 -subj "/CN=localhost" \
  -addext "subjectAltName=DNS:localhost" -addext "basicConstraints=critical,CA:FALSE" -out ec-sec1.pem
```

The path `absent-marker.pem` and the directory `absent-dir` are named by tests on purpose and must not exist.
