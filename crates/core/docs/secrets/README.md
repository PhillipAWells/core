# pawells-core: secrets module

## Description

`pawells_core::secrets` is a dependency-light content-scanning engine that detects secret- and sensitive-information-shaped substrings in free text and JSON values: API keys, tokens, passwords, URL-embedded credentials, private keys, and PII such as SSNs, emails and credit card numbers. One extensible pattern registry backs a scanner, a block/allow storage gate and string/object redaction, so there is exactly one definition of what a secret looks like. See [`SPEC.md`](./SPEC.md) for the contract.

**This is a best-effort scanner, not a compliance guarantee.** Its false-negative rate is not zero. Consumers with regulatory requirements (PCI-DSS, HIPAA, ...) need a dedicated, audited DLP product in addition to it.

## Usage

Add the crate from the `pawells` registry:

```toml
[dependencies]
pawells-core = { version = "4.0.0-dev.2", registry = "pawells", features = ["secrets"] }
```

`pawells` is the registry set up as in the [crate README](../../README.md#usage). `4.0.0-dev.2` is the next dev build and is not published yet.

```rust
use pawells_core::secrets::{StorePolicy, is_safe_to_store, redact_object, redact_string, scan};
use serde_json::json;

// Scan: every non-overlapping match, with offsets and a redacted excerpt.
let result = scan(concat!("My OpenAI key is sk", "-abcdefghijklmnopqrstuvwx"));
assert!(result.found);

// Gate: decide whether content may be persisted.
let safety = is_safe_to_store("Database URL: postgres://user:pass@host/db", &StorePolicy::default());
assert!(!safety.safe);

// Redact: strings and JSON values.
assert_eq!(redact_string(concat!("key is sk", "-abcdefghijklmnopqrstuvwx")), "key is [REDACTED_OPENAI_KEY]");
let redacted = redact_object(&json!({ "user": "alice", "password": "hunter2" }));
assert_eq!(redacted, json!({ "user": "alice", "password": "[REDACTED]" }));
```

Input over the scan limit (by default `MAX_SCAN_INPUT_LENGTH`, 1 MiB) is never scanned and fails closed: `scan` sets `oversized`, `is_safe_to_store` reports not safe, and redaction returns `[REDACTED: oversized input]`. Gate on `ScanResult::is_clean()`, which is `false` for an oversized input, never on `found` alone.

`SecretMatch::context` can carry undetected text next to a match; pass `ScanOptions::default().with_omit_context(true)` when matches are logged or stored. JWTs are detected signed or unsigned (`header.payload.`), and compact JWEs (five segments) too.

A bare `Bearer <token>` is detected only when the token is plausible (at least 20 bytes, or at least 8 bytes with a digit or an interior upper-case letter, or at least two dots with no empty segment), so "the bearer token is required" is left alone; an `Authorization: Bearer <value>` header is detected whatever the value.

Redaction never truncates a value: `password=`, `token=` and `Bearer` values, URL credentials and JWTs are redacted to the next whitespace however long they are, a quoted value is redacted to its closing quote, a nested `-----BEGIN ... PRIVATE KEY-----` marker is consumed with the outer key, a private-key body of any length is redacted through its `END` marker, and a `BEGIN` marker with no `END` is redacted through the end of its base64 armor and at least through the next 16 KiB (fail closed).

`redact_object` also scans numbers: a number holding a card number becomes a redacted string, while timestamps and ids stay numbers. Values of keys such as `password`, `token`, `apiKey`, `cookie`, `sessionId`, `dsn` or `connection_string` are replaced by `[REDACTED]` whatever they hold.

The default `StorePolicy` blocks on any high-confidence match, so one assignment of a clear secret name is not safe to store: `password=...`, `api_key=...`, `private_key: "..."`, `signing_key=...`, `secret_key=...`, `access_key=...` or `credential=...` (a value of at least 8 bytes that is not a placeholder, code or, when unquoted, a plain word; an unquoted `credentials` value also needs `=`, so `Failed to load credentials: Permission denied` is not a match). Low-signal names such as `session_key` or `public_key` are medium and block only from the third medium match; lower `block_confidence_at_or_above` to `Medium` for a stricter gate.

`ScanOptions` and `StorePolicy` are `#[non_exhaustive]`; build them from `Default` with their `with_*` methods:

```rust
use pawells_core::secrets::{Confidence, ScanOptions, StorePolicy, is_safe_to_store_with};

let options = ScanOptions::default().with_excluded_pattern("email-address");
let policy = StorePolicy::default().with_block_confidence_at_or_above(Confidence::Medium);
assert!(is_safe_to_store_with("mail jane@example.com", &policy, &options).safe);
```

A confidence override changes how one pattern counts for one call, before overlap resolution and the store policy; `SecretScanner::check_options` rejects ids that name no pattern:

```rust
use pawells_core::secrets::{
    Confidence, ScanOptions, SecretScanner, StorePolicy, is_safe_to_store, is_safe_to_store_with,
};

let policy = StorePolicy::default();
// Treat an email address as high confidence for this call only.
let strict = ScanOptions::default().with_confidence("email-address", Confidence::High);
assert!(is_safe_to_store("mail jane@example.com", &policy).safe);
assert!(!is_safe_to_store_with("mail jane@example.com", &policy, &strict).safe);
assert!(SecretScanner::new().check_options(&strict).is_ok());
```

The default limit can be raised per call, up to `MAX_SCAN_INPUT_LENGTH_HARD` (16 MiB); larger input still fails closed:

```rust
use pawells_core::secrets::{OVERSIZED_INPUT_MARKER, ScanOptions, redact_string, redact_string_with};

let big = format!(concat!("{}AKIA", "ABCDEFGHIJKLMNOP"), " ".repeat(2 * 1_048_576));
assert_eq!(redact_string(&big), OVERSIZED_INPUT_MARKER); // over the 1 MiB default
let raised = ScanOptions::default().with_max_input_length(4 * 1_048_576);
assert!(redact_string_with(&big, &raised).ends_with("[REDACTED_AWS_ACCESS_KEY]"));
```

Placeholder values (`password=<your-password>`, `token=***`, `api_key=${API_KEY}`, `secret=changeme`, `OPENAI_API_KEY=...`) are not reported by the High `generic-token`, `generic-api-key`, `generic-password` and `generic-secret` patterns. Short real values such as `password=hunter2` are detected by default; to ignore values under a length for one call, set a minimum. It also applies to the Medium `generic-compound-secret-keyword` (`client_secret=short` is then not matched); with the default of 0 nothing changes:

```rust
use pawells_core::secrets::{Confidence, ScanOptions, scan, scan_with};

let high = |matches: Vec<pawells_core::secrets::SecretMatch>| {
    matches.iter().any(|m| m.confidence == Confidence::High)
};
assert!(high(scan("password=hunter2").matches));
let options = ScanOptions::default().with_min_assignment_value_length(8);
assert!(!high(scan_with("password=hunter2", &options).matches));
assert!(high(scan_with("password=hunter22", &options).matches));
```

Custom patterns go in the process-wide registry with `register_pattern`, or in an isolated `SecretScanner` from `create_secret_scanner`:

```rust
use pawells_core::secrets::{Confidence, SecretPattern, SecretPatternClass, create_secret_scanner};
use regex::Regex;

let ticket = SecretPattern::new(
    "internal-ticket-id",
    SecretPatternClass::GenericSecret,
    "Internal ticket id",
    Confidence::Low,
    Regex::new(r"TICKET-\d{6}").unwrap(),
);
let scanner = create_secret_scanner([ticket]).unwrap();
assert!(scanner.scan("see TICKET-123456").found);
```

## API

| Item | Description |
|---|---|
| `scan(content) -> ScanResult`, `scan_with(content, &ScanOptions)` | Scan against the default registry. Gate the result on `ScanResult::is_clean()`. |
| `ScanResult::is_clean() -> bool` | `true` only when nothing was found and the input was not oversized (fail closed). |
| `contains_secret(content) -> bool`, `contains_secret_with(content, &ScanOptions)` | `true` when a secret was found or the input was oversized (fail closed). |
| `is_safe_to_store(content, &StorePolicy) -> StoreSafetyResult`, `is_safe_to_store_with(..)` | Scan, then apply the threshold policy. |
| `apply_store_policy(&ScanResult, &StorePolicy) -> StoreSafetyResult` | The pure threshold logic, for callers holding a scan. |
| `redact_string(content) -> String`, `redact_string_with(..)` | Replace every match with `[REDACTED_<PATTERN_ID>]`; overlapping detections are replaced as a union. |
| `redact_object(&Value) -> Value`, `redact_object_with(..)` | Deep-copy a JSON value, redacting the values of sensitive keys, string leaves and the keys themselves (keys that redact to the same string get `#2`, `#3`, ... appended). |
| `is_sensitive_key_name(key) -> bool` | Whether an object key names a sensitive value; camelCase, snake_case, kebab-case and dotted names are normalised first (`privateKey`, `cardCVC`, `userPIN`), one-word key names such as `privatekey` and `ACCESSKEY` are matched as listed compounds, combining marks are dropped and common look-alike characters folded. |
| `register_pattern(SecretPattern) -> Result<(), SecretsError>` | Add a pattern to the default registry; rejects an id collision. |
| `registry_generation() -> u64` | Generation of the default registry, raised by every successful `register_pattern`; a memo of results drops itself when it changes. |
| `create_secret_scanner(patterns) -> Result<SecretScanner, SecretsError>`, `SecretScanner` | An isolated registry; the same operations as methods. |
| `built_in_patterns() -> &'static [SecretPattern]` | The built-in catalog. |
| `missing_built_in_patterns() -> Vec<&'static str>` | Built-ins whose regex failed to compile (empty when healthy); check it at start-up to fail closed. |
| `warm_up()` | Compile the built-in catalog and the default registry now, so the first scan does not pay for it; call it once at start-up in latency-sensitive code. |
| `SecretPattern`, `Matcher`, `Validator`, `SecretPatternClass`, `Confidence` | Pattern definition types. |
| `SecretMatch`, `ScanResult`, `ScanOptions`, `StorePolicy`, `StoreSafetyResult` | Result and option types. |
| `SecretsError` | The error enum; its variants are `DuplicatePatternId` (registration) and `UnknownConfidenceOverride` (`check_options`). |
| `MAX_SCAN_INPUT_LENGTH` (default scan limit), `MAX_SCAN_INPUT_LENGTH_HARD` (cap on the per-call limit), `MAX_REDACTION_DEPTH`, `REDACTED_MARKER`, `MAX_DEPTH_MARKER`, `OVERSIZED_INPUT_MARKER` | Limits and redaction markers. |

## Development

```bash
cargo test -p pawells-core --features secrets
cargo clippy -p pawells-core --features secrets --all-targets
```

## License

MIT; see [LICENSE](../../LICENSE).
