# pawells-core: secrets module Specification

## Purpose

`pawells_core::secrets` is a dependency-light content-scanning engine that detects secret- and sensitive-information-shaped substrings in free text or JSON values. One extensible pattern registry backs three composed surfaces: scanning, a block/allow policy gate, and redaction. It is the single definition of what a secret looks like.

Dependencies: `regex`, `serde_json`, `thiserror`. The module depends on no other `pawells-core` module and is pure, synchronous and in-memory, with no I/O, no logging and no `unsafe`. It is a best-effort scanner, not a compliance-grade DLP product; its false-negative rate is not zero.

## Public API

Everything below is exported from the module root, `pawells_core::secrets`.

### Types

```rust
pub enum SecretPatternClass { Credential, VendorKey, GenericSecret, Pii }   // #[non_exhaustive]
pub enum Confidence { Low, Medium, High }                                    // #[non_exhaustive]; Ord: Low < Medium < High

pub type Validator = Arc<dyn Fn(&str) -> bool + Send + Sync>;

pub enum Matcher {                                                           // #[non_exhaustive]
    Text(regex::Regex),
    Bytes(regex::bytes::Regex),
    Custom(Arc<dyn Fn(&str) -> Vec<Range<usize>> + Send + Sync>),
}
impl Matcher {
    pub fn custom<F>(find_all: F) -> Self;
    pub fn find_all(&self, text: &str) -> Vec<Range<usize>>;
}

pub struct SecretPattern {                                                   // #[non_exhaustive]
    pub id: String, pub class: SecretPatternClass, pub description: String,
    pub confidence: Confidence, pub matcher: Matcher, pub validate: Option<Validator>,
}
impl SecretPattern {
    pub fn new(id, class, description, confidence, matcher: impl Into<Matcher>) -> Self;
    pub fn with_validator(self, validate: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self;
}

pub struct SecretMatch {                                                     // #[non_exhaustive]
    pub pattern_id: String, pub class: SecretPatternClass, pub description: String,
    pub confidence: Confidence,
    pub location: Range<usize>,   // byte offsets, end exclusive; its length is the secret's length
    pub context: String,          // redacted excerpt; the matched text is never included; sensitive (see below)
}
pub struct ScanOptions {                                                     // #[non_exhaustive]
    pub exclude_pattern_ids: Vec<String>,
    pub additional_patterns: Vec<SecretPattern>,
    pub confidence_overrides: Vec<(String, Confidence)>,      // per call; at most one entry per id
    pub max_input_length: Option<usize>,                      // per call; None = MAX_SCAN_INPUT_LENGTH
    pub min_assignment_value_length: usize,                   // per call; 0 = no minimum (default)
    pub omit_context: bool,                                   // per call; true leaves every context empty
}
impl ScanOptions {
    pub fn with_excluded_pattern(self, pattern_id: impl Into<String>) -> Self;
    pub fn with_additional_pattern(self, pattern: SecretPattern) -> Self;
    pub fn with_confidence(self, pattern_id: impl Into<String>, confidence: Confidence) -> Self;  // #[must_use]
    pub const fn with_max_input_length(self, limit: usize) -> Self;           // #[must_use]
    pub const fn with_min_assignment_value_length(self, length: usize) -> Self;  // #[must_use]
    pub const fn with_omit_context(self, omit: bool) -> Self;                  // #[must_use]
    pub const fn effective_max_input_length(&self) -> usize;                  // #[must_use]
}
pub struct ScanResult { pub found: bool, pub matches: Vec<SecretMatch>, pub oversized: bool }       // #[non_exhaustive]
impl ScanResult { pub const fn is_clean(&self) -> bool }                                         // !found && !oversized
pub struct StorePolicy {                                                     // #[non_exhaustive]
    pub block_confidence_at_or_above: Option<Confidence>,     // default High
    pub block_on_medium_confidence_count: Option<usize>,      // default 3
}
impl StorePolicy {
    pub const fn with_block_confidence_at_or_above(self, confidence: Confidence) -> Self;
    pub const fn with_block_on_medium_confidence_count(self, count: usize) -> Self;
}
pub struct StoreSafetyResult {                                               // #[non_exhaustive]
    pub safe: bool, pub reason: Option<String>,
    pub matches: Vec<SecretMatch>,   // empty when safe; subset of scan.matches
    pub scan: ScanResult,
}
```

Third-party types in the API, deliberately: `regex::Regex` and `regex::bytes::Regex` (the `Matcher::Text` and `Matcher::Bytes` payloads, and `impl From<Regex> for Matcher`) and `serde_json::Value` (the input and output of `redact_object`). The module does not re-export `regex` or `serde_json`; a caller that builds a regex matcher or a JSON value depends on those crates itself. Wrapping them would duplicate the `regex` builder and the JSON tree for no gain, and both sides should resolve to one version of each.

`SecretMatch::context` is sensitive: masking covers only detected spans, so undetected text next to a match (a password split by a space, an unknown key format) is copied verbatim into the excerpt. `ScanOptions::with_omit_context(true)` leaves every `context` of that call empty (`location` and the other fields are unchanged); use it when matches are logged or persisted.

Every public struct with public fields and every public enum is `#[non_exhaustive]`: fields stay readable and assignable, but outside this crate a struct cannot be built by literal and an enum `match` needs a wildcard arm. Build `ScanOptions` and `StorePolicy` from `Default` with the `with_*` methods (or assign fields on a default value); `ScanResult` also has `Default`. `SecretMatch::location` reveals where a secret is and its exact byte length; treat a match as sensitive metadata where that matters.

### Scanning

- `scan(content: &str) -> ScanResult` and `scan_with(content, &ScanOptions) -> ScanResult` scan against the process-wide default registry (built-ins plus anything added by `register_pattern`), plus `options.additional_patterns`, minus `options.exclude_pattern_ids`. Exclusions apply after additions, so a pattern cannot be re-introduced by also listing it as additional. The result holds every non-overlapping match sorted by ascending `location.start`; `found` is `!matches.is_empty()`. There is no per-pattern match cap. `ScanResult::is_clean()` is `!found && !oversized` (so `matches` is empty too) and is the gate for "free of secrets": an oversized input has `found: false` but is never clean. `ScanResult::default()` (an empty, in-bound scan) is clean.
- Confidence overrides: `ScanOptions::with_confidence(pattern_id, confidence)` replaces the confidence of that pattern for the one call that receives the options (`scan_with`, `is_safe_to_store_with`, `redact_string_with`, `redact_object_with` and the `SecretScanner` equivalents). The engine applies it when it collects a pattern's candidates, so overlap resolution, `SecretMatch::confidence`, `StorePolicy` thresholds and the medium-count rule all see the overridden value. The catalog (`built_in_patterns()`) and registered patterns are never changed. A second override of the same id replaces the first; an id that names no active pattern (or an excluded one) has no effect. It also applies to patterns in `additional_patterns`. A stored `Low` match does not block under the default policy, and a `High` override on a `Low` pattern such as `email-address` makes the default policy block it. Overriding a pattern does not remove an overlapping pattern: with `generic-password` set to `Low`, the medium `generic-compound-secret-keyword` match over the same span wins and the default policy still allows it (fewer than 3 medium matches).
- `SecretScanner::check_options(&ScanOptions) -> Result<(), SecretsError>` validates the overrides against the scanner's registry and `options.additional_patterns` and fails with `UnknownConfidenceOverride { count }`. Scanning never calls it.
- `contains_secret(content) -> bool` is `found || oversized` (fail closed). It stops at the first validated match. `contains_secret_with(content, &ScanOptions)` (and `SecretScanner::contains_secret_with`) takes the same per-call options as `scan_with`: exclusions, additional patterns, the scan limit and the assignment-value minimum (confidence overrides and `omit_context` do not change whether a match exists).
- Generic assignment values: `generic-token`, `generic-api-key`, `generic-password`, `generic-secret` and `generic-secret-key-assignment` discard a match whose value is wholly a placeholder, always (no option). The value is the text after the separator, without the quotes of a quoted value. A placeholder is, ASCII case-insensitively: 3 or more `*`; 3 or more `x`; 3 or more `.`; one `<...>` or `[...]` span (1 to 100 inner bytes) whose content reads as placeholder words: ASCII letters with `_`, `-`, `.` or space, no digit and one letter case (`<your-password>`, `[REDACTED]`; not `[realSecret]` or `<hunter2>`, which stay detected); one `${NAME}` reference (`NAME` is `[A-Za-z_][A-Za-z0-9_]*`); one `{{...}}` template expression (at most 100 inner bytes): optional spaces, a path of `[A-Za-z_][A-Za-z0-9_]*` segments joined by `.` with an optional leading `.`, and zero or more `| <filter>` names of the same form (`{{ secret }}`, `{{ .Values.password }}`, `{{ vault.token | trim }}`; not `{{hunter2!x}}` or `{{ a b }}`, which stay detected); exactly `changeme`, `change-me`, `change_me` or `placeholder`; or `your-...-here` / `your_..._here`. A value that only starts with or contains such a form (`***abc12345`, `changeme1`, `xxxSecret1`) is not a placeholder, and no length is required, so `password=hunter2` is detected. `ScanOptions::with_min_assignment_value_length(n)` (default 0, no minimum) is an opt-in: the same five patterns and the Medium `generic-compound-secret-keyword` then discard a value shorter than `n` bytes (quotes not counted), for that call only; a value of `n - 1` bytes is not matched by the compound pattern and an `n`-byte value is; callers that want fewer false positives on short values (`password=short`) pass 8. The compound pattern still reports placeholder values (the placeholder rule is not applied to it). The `generic-password-unquoted` pattern (own minimum of 8), `generic-authorization`, the quoted and env-var patterns, every other pattern and custom patterns ignore both rules; a caller gating at High (`StorePolicy` default) is not blocked by Medium matches below 3 such matches. The minimum applies in `scan_with`, `is_safe_to_store_with`, `redact_string_with`, `redact_object_with` and the `SecretScanner` equivalents.
- Scan length limit: the default is `MAX_SCAN_INPUT_LENGTH = 1_048_576` bytes. `ScanOptions::with_max_input_length(limit)` sets a per-call limit; the effective limit (`ScanOptions::effective_max_input_length`) is `min(limit, MAX_SCAN_INPUT_LENGTH_HARD)` with `MAX_SCAN_INPUT_LENGTH_HARD = 16_777_216` (16 MiB), and `MAX_SCAN_INPUT_LENGTH` when none is set. A caller may lower the limit, 0 included (every non-empty input is then oversized). Input longer than the effective limit is not scanned: the result is `{ found: false, matches: [], oversized: true }`, so input over the hard cap is oversized whatever the request. The limit applies to `scan_with`, `is_safe_to_store_with`, `redact_string_with`, `redact_object_with` (every string leaf and key) and the `SecretScanner` equivalents; `contains_secret` and the `SecretScanner::contains_secret` method take no options and use the default; `contains_secret_with` honours the per-call limit. The engine is linear in the input length, which is why the cap can be large.

### Policy gate

- `is_safe_to_store(content, &StorePolicy) -> StoreSafetyResult` and `is_safe_to_store_with(content, &StorePolicy, &ScanOptions)` scan, then apply the policy. Oversized input fails closed: `safe: false`, a `reason` naming the effective length limit, empty `matches`, `scan.oversized == true`, regardless of policy.
- `apply_store_policy(&ScanResult, &StorePolicy) -> StoreSafetyResult` is pure threshold logic over a precomputed scan; `scan.found` is recomputed from `matches`. Omitted policy fields default individually.
  0. `scan.oversized` (the input was never scanned): `safe: false`, the `reason` `Input exceeds the maximum scannable length and was not scanned` (no number: a `ScanResult` does not carry the limit its scan used), empty `matches`, regardless of policy. `is_safe_to_store` and `apply_store_policy(&scan(..), ..)` therefore agree on oversized input in everything but the reason text, where the gate also names the effective limit.
  1. No matches: `safe: true`, `reason: None`.
  2. Any match with confidence at or above `block_confidence_at_or_above` (default `High`): `safe: false`; `matches` holds exactly those matches.
  3. Otherwise, if the number of `Medium` matches is at least `block_on_medium_confidence_count` (default 3): `safe: false`; `matches` holds those matches. A count of 0 is treated as 1 (fail closed; it never disables the check, and low-only content stays safe).
  4. Otherwise `safe: true`; an informational `reason` is set and `matches` stays empty.
- Default strength: the default policy blocks on any `High` match, so a single assignment of a clear secret name (`password`, `token`, `secret`, `api_key`, and through `generic-secret-key-assignment` `private_key`, `signing_key`, `secret_key`, `access_key`, `credential(s)`) is unsafe on its own. Low-signal compound names (a bare `key`, `session_key`, `public_key`, `*_token_id`) stay `Medium` through `generic-compound-secret-keyword` and block only from the third `Medium` match. The trade-off: raising more names to `High` would catch more secrets but block benign configuration and code (`public_key=...`, `credentials: 'include'`, `access_key = config.access_key`); the length, placeholder and code-shape rules of `generic-secret-key-assignment` bound those false positives while a value shorter than 8 bytes or written as code still counts as one `Medium` match where the compound pattern covers it. Callers wanting a stricter gate lower `block_confidence_at_or_above` to `Medium` or `block_on_medium_confidence_count` to 1.

`reason` strings contain only `SecretMatch::description` values, never `context` or raw content.

### Redaction

- `redact_string(content) -> String` / `redact_string_with(content, &ScanOptions)`: scan, then replace each match span in one pass. The default placeholder is `[REDACTED_<PATTERN_ID>]` with the id upper-cased and `-` turned into `_` (`openai-key` gives `[REDACTED_OPENAI_KEY]`). Oversized input becomes `OVERSIZED_INPUT_MARKER`. Where detections overlap, the whole union of the overlapping spans is replaced by the winner's marker, so no part of a lower-confidence overlapping detection stays visible (`token: 4111 1111 1111 1111` becomes `[REDACTED_GENERIC_TOKEN]`); touching but non-overlapping spans keep one marker each. A span that is out of range or not on character boundaries is skipped, never a panic.
- `redact_object(&serde_json::Value) -> Value` / `redact_object_with(&Value, &ScanOptions)`: returns a deep copy; the input is never mutated. The registry's scan is the string scanner and `MAX_REDACTION_DEPTH` the depth limit.
  - Object entries whose key satisfies `is_sensitive_key_name` have the whole value replaced by `REDACTED_MARKER`. Sensitivity is judged on the original key.
  - Object keys are redacted too, with the same scan and options as string leaves, at every depth (`{"token=sk-...": 1}` does not leak the secret through the key). Keys that need no redaction are copied verbatim and keep their order. If two keys redact to the same string, both entries are kept: the later one gets `#2` (the first free number, then `#3`, ...) appended, deterministically in key order. N colliding keys cost O(N) work. An oversized key becomes `OVERSIZED_INPUT_MARKER`.
  - String leaves are scanned and redacted; oversized strings become `OVERSIZED_INPUT_MARKER`.
  - Numbers are scanned as their JSON text. A number with a `Medium` or `High` match (a card number such as `4111111111111111`) becomes the redacted string (`"[REDACTED_CREDIT_CARD_NUMBER]"`); a number with only `Low` matches (a ten-digit timestamp reads as a phone number) or none stays the number. Booleans and null pass through.
  - An array or object found at depth `MAX_REDACTION_DEPTH` (root = 0) or deeper is replaced by `MAX_DEPTH_MARKER`.
- `is_sensitive_key_name(key) -> bool`: case-insensitive, over a normalised key. Combining marks, zero-width characters and variation selectors are dropped, and a small hand-picked set of look-alikes is folded to ASCII: fullwidth ASCII, `ſ` (U+017F), `ı` (U+0131), and Cyrillic and Greek letters shaped like Latin ones (`р`, `о`, `К`, `τ`, ...). This is a subset of NFKC and of the Unicode confusables table, not a full implementation: other look-alikes (mathematical alphanumerics, ligatures, rarer scripts) are not folded. The key is then split into lowercase tokens at separators (`_ - .`, whitespace and any other non-alphanumeric character), at camelCase and PascalCase boundaries (`privateKey`, `cardCVC`, `APIKey` -> `api`/`key`) and between letters and digits (`cvv2` -> `cvv`/`2`); Unicode letters are tokenized like ASCII ones. The key is sensitive when the tokens joined without separators contain `password`, `passwd`, `passcode`, `pwd`, `passphrase`, `secret`, `token`, `apikey` (so `api_key`, `api-key`, `apiKey`), `authorize`, `authorization`, `credential`, `socialsecurity`, `creditcard`, `cardnumber`, `cookie` (so `set-cookie`), `connectionstring`, `privatekey`, `privkey`, `accesskey`, `signingkey`, `masterkey`, `encryptionkey` or `sessionkey` (the `<prefix>key` forms catch a name written as one all-lowercase or all-uppercase word, such as `privatekey` or `ACCESSKEY`, which does not split into tokens), or when any single token is `key`, `cvv`, `cvc`, `pin`, `auth`, `jwt`, `ssn`, `session`, `sessionid`, `sid`, `bearer`, `signature`, `sig`, `dsn`, `private`, `pass` or `pw`. Whole-token matching keeps `monkey`, `turkey`, `keyboard`, `spinning`, `pinned`, `shipping`, `author`, `oauth`, `inside`, `signal`, `compass`, `bypass`, `passenger` and `className` out. Treating any whole-word `key`, `session` or `private` as sensitive is intentional fail-closed breadth: `primary_key`, `sort_key`, `sortKey`, `my_big_key`, `sessionTimeout` and `isPrivate` are redacted too.

| Constant | Value |
|---|---|
| `REDACTED_MARKER` | `"[REDACTED]"` |
| `MAX_DEPTH_MARKER` | `"[REDACTED: max depth exceeded]"` |
| `OVERSIZED_INPUT_MARKER` | `"[REDACTED: oversized input]"` |
| `MAX_REDACTION_DEPTH` | `10` |
| `MAX_SCAN_INPUT_LENGTH` | `1_048_576` (default scan limit) |
| `MAX_SCAN_INPUT_LENGTH_HARD` | `16_777_216` (cap on the per-call limit) |

### Extensibility

- `built_in_patterns() -> &'static [SecretPattern]`: the built-in catalog in category order (see below).
- `missing_built_in_patterns() -> Vec<&'static str>`: the ids of built-ins absent from the catalog because their regex failed to compile, in catalog order; empty for a healthy catalog. A caller that must fail closed checks it once at start-up.
- `warm_up()`: compiles the built-in catalog, the prefilter set and the default registry now instead of on the first call that needs them. Idempotent, cheap after the first call, and it changes no result; the regex engines still grow their per-thread search caches on use.
- `register_pattern(SecretPattern) -> Result<(), SecretsError>`: adds a pattern to the default registry. Fails with `SecretsError::DuplicatePatternId` when the id collides with any existing entry, built-in or custom; the check completes before mutation.
- `registry_generation() -> u64`: the generation of the default registry, `0` for the built-ins alone and raised by one on every successful `register_pattern` (a rejected call leaves it unchanged). It is raised under the registry's write lock after the new pattern list is in place (`Release`; the read is `Acquire`), so a scan started after a caller reads a new value sees the new pattern. A caller that memoises scan or redaction results of the default registry keys the memo on this value and drops it when the value changes. `SecretScanner` registries do not change it.
- `create_secret_scanner(impl IntoIterator<Item = SecretPattern>) -> Result<SecretScanner, SecretsError>`: an isolated registry of the built-ins plus the initial patterns, independent of the default registry and of other scanners. Fails with `DuplicatePatternId` when an initial id equals a built-in id or an earlier initial id; no scanner is returned. `SecretScanner::new()` / `Default` is the built-ins only.
- `SecretScanner` has `register_pattern(&self, ..)`, `check_options`, `scan`, `scan_with`, `contains_secret`, `contains_secret_with`, `is_safe_to_store`, `is_safe_to_store_with`, `redact_string`, `redact_string_with`, `redact_object`, `redact_object_with`, scoped to its own registry. It is `Send + Sync`.

### Errors

`SecretsError` (`thiserror`, `#[non_exhaustive]`) has two variants. `DuplicatePatternId { pattern_id }` (registration) has the message `Pattern id "<pattern_id>" is already registered.` `UnknownConfidenceOverride { count }` (`SecretScanner::check_options` only) has the message `<count> confidence override(s) name no known pattern.` and carries no id text. Scanning, policy evaluation and redaction never fail.

## Architecture and Behavior

### Composition root

`engine` imports the pattern catalogs, `policy` and `redact`, and owns the only code path that runs a pattern and resolves overlaps. `policy` and `redact` never import `engine`; `redact` receives scanning as an injected scan. A call prepares its patterns once (one registry snapshot plus the per-call additions, exclusions and overrides); `redact_object` reuses that preparation for every string, key and number of the value.

### Matching and overlap resolution

Before any pattern runs, one pass of a `RegexSet` built from the built-in patterns' prefilters (each a necessary condition, such as the literal `akia` for `aws-access-key`) decides which built-ins can match the content; only those run. Custom patterns, and built-ins whose `matcher` field was replaced, always run. The prefilter never changes a result, only skips work.

For each active pattern the matcher yields candidate byte ranges. The engine snaps each range outward to UTF-8 character boundaries, drops empty or out-of-range ranges, and discards a candidate whose validator returns false. Candidates are sorted by start (stable, so ties keep pattern order) and grouped into maximal transitively overlapping runs (a candidate starting at or after the group's furthest end opens a new group); per group the highest-confidence candidate wins, the earliest on a tie. The confidence compared here is the per-call override when `ScanOptions::confidence_overrides` names the pattern, else the pattern's own; the override is applied before grouping. Each winner's `context` is built after deduplication: 10 bytes (widened to character boundaries) on each side, with every detected span inside the window, including the winner's own, replaced by `[REDACTED]`, so an excerpt never carries a neighbouring secret.

The winner is the match reported by `scan` (its own span, metadata and context). Redaction works from the same groups but replaces the union of every span in a group with the winner's marker, so a lower-confidence span that extends past the winner is never left partly visible.

### Registries

Two independent scopes: the default registry (a process-wide `RwLock`, grown only by `register_pattern`) and each `SecretScanner`'s own. A scan snapshots the pattern list and releases the lock before running any matcher or validator, so a validator may call back into the registry. A poisoned lock is recovered, never propagated. The default registry also counts its successful registrations in an `AtomicU64` generation (`registry_generation`), so a memo of earlier results can tell that the pattern set grew.

### Built-in pattern catalog

| Module | Ids (class, confidence) |
|---|---|
| `generic_keyword` | `generic-token`, `generic-api-key`, `generic-secret` (generic-secret, high); `generic-password` (credential, high; all four skip placeholder values and honour `min_assignment_value_length`; keywords `password`, `passwd`, `passcode`, `passphrase`, `pwd` anywhere in a name, and the whole words `pass` and `pw`); `generic-authorization` (credential, medium); `generic-bearer-token`, `generic-basic-auth-header` (credential, high); `generic-secret-key-assignment` (generic-secret, high; an assignment to `private_key`, `signing_key`, `secret_key`, `encryption_key`, `master_key` (each also with `-` or no separator, any case, so `privateKey`), `access_key`/`access-key` or `credential(s)`, accepted only for a value of at least 8 bytes that is not a placeholder, not `same-origin`, and, when unquoted, is not a plain word of ASCII letters (`Permission`), contains no `(` or `[` (`settings["k"]`) and is not a dotted identifier path such as `config.access_key`; an unquoted value of `credential(s)` also needs an `=`, `:=`, `=>` or `==` operator, so `Failed to load credentials: Permission denied` and `credentials: abcd1234efgh` are not matches while `credentials: "abcd1234efgh"` is); `generic-compound-secret-keyword` (generic-secret, medium; honours `min_assignment_value_length`; an optional `<word>_` prefix, the keyword and up to three `_<word>` suffixes, so `aws_secret_access_key`). Assignments accept the separators `:`, `=`, `=>`, `:=` and `==`; a quoted value runs to its own closing quote (it may contain the other quote character, and `\"` does not close a double-quoted one); an unquoted value, and the `Bearer`/`Basic` header values, run to the next whitespace with no length bound |
| `url_credentials` | `url-embedded-credentials` (credential, high): `scheme://user:pass@host` for any scheme of at most 21 bytes, where the user may contain `@`, and `scheme://<token>@host` where a colon-free userinfo is at least 20 bytes (a shorter one such as `ssh://git@host` is an ordinary user name). The match runs to the next whitespace with no length bound on any part |
| `vendor_keys` | `openai-key` (`sk-` plus at least 20 bytes of `[A-Za-z0-9_-]` after a word boundary, which covers `sk-proj-` and Anthropic `sk-ant-` keys), `stripe-key` (`sk_`/`rk_` with `live`/`test`), `github-token` (`gh[pousr]_` and fine-grained `github_pat_`), `slack-token`, `aws-access-key` (`AKIA`), `aws-secret-access-key` (the `aws_secret_access_key` name, optionally quoted, `=` or `:`, an optional quote, then 40 base64 bytes: INI, env, JSON and YAML forms), `gcp-service-account-credentials`, `azure-connection-string` (the `AccountKey=<86+ base64 bytes>` field on its own, whatever the protocol and neighbouring fields; the match is that field, not the whole string), `aws-sts-temporary-key` (`ASIA`), `gcp-firebase-api-key`, `gitlab-token` (`glpat-` plus 20+ bytes), `npm-token` (`npm_` plus 36+ alphanumerics, validated to contain a digit), `huggingface-token` (`hf_` plus 34+ alphanumerics), `sendgrid-key` (`SG.<22>.<43>`), `twilio-key` (`SK`/`AC` plus 32 lowercase hex, validated to mix digits and letters), `slack-webhook-url` (`https://hooks.slack.com/services|workflows|triggers/...`) (all vendor-key, high). Token bodies are unbounded with no trailing `\b`, so a long body is covered whole |
| `jwt_and_bearer` | `jwt-token` (generic-secret, high; signed and unsigned JWTs and compact JWEs); `bearer-token` (credential, high; the token is an RFC 6750 `b64token`, `[A-Za-z0-9._~+/-]+=*`). `bearer-token` is covered by the earlier `generic-bearer-token` and so is never the reported id while both are active; it keeps `Bearer` values detected when `generic-bearer-token` is excluded |
| `private_key` | `pem-private-key` (generic-secret, high): PEM RSA/EC/OPENSSH/DSA/PKCS#8 and `ENCRYPTED PRIVATE KEY` blocks, OpenPGP `PGP PRIVATE KEY BLOCK` and SSH2 `---- BEGIN SSH2 ENCRYPTED PRIVATE KEY ----` blocks; public keys are not matched |
| `pii` | `us-ssn` (medium; dashed `NNN-NN-NNNN` only); `email-address` (low); `phone-number` (low); `credit-card-number` (medium): 13-19 contiguous digits, 4-4-4-4 groups or Amex/Diners 4-6-5 / 4-6-4 groups (one optional space or dash between groups), validated by issuer prefix and length (Visa 13/16/19, Mastercard 51-55 and 2221-2720, Amex, Diners, Discover 6011/644-649/65/622126-622925, JCB, Maestro, UnionPay) and the Luhn checksum; grouped 19-digit numbers are not matched. All class pii. Accepted false positives: a bare ten-digit run (a Unix timestamp or order id) is a low-confidence phone number; a bare nine-digit SSN is deliberately not matched |
| `generic_secret` | `generic-env-var-secret` (generic-secret, medium; `*_SECRET`, `*_KEY`, `*_TOKEN`, `*_PASSWORD`, `*_PASSWD`, `*_PWD`, `*_PASSPHRASE`, `*_PASSCODE`, `*_PASS`, `*_PW`, `*_CREDENTIAL` with a value of 8+ non-space bytes); `generic-api-key-quoted` (generic-secret, medium); `generic-password-quoted` (credential, medium; keys `password`, `passwd`, `pwd`, `passphrase`, `passcode`, `pass`, `pw`); `generic-password-unquoted` (credential, low, excludes values that are wholly a placeholder mask); `generic-oauth-token` (generic-secret, medium). The quoted entries usually lose the overlap to the high `generic_keyword` assignments; they keep the shapes detected when those ids are excluded |

Ids are unique kebab-case strings and must stay globally unique for `exclude_pattern_ids` to target one pattern. Pattern lists are internal; consumers reach them through `built_in_patterns()` or `scan`.

`generic-bearer-token` and `bearer-token` carry one plausibility validator, applied to the token (the run after `Bearer` and its separator whitespace) of each candidate, so prose such as `the bearer token is required` is not a match. A token is plausible when it has at least 20 bytes; or at least 8 bytes and an ASCII digit or an ASCII upper-case letter at any index but the first; or at least two dots and no empty dot-separated segment. `Bearer abc.def.ghi`, `Bearer a1b2c3d4e5f6`, `Bearer AbcdefGhijk` and a JWT match; `Bearer token` and `Bearer authentication` do not. The `Basic`/`Bearer` authorization-header pattern (`generic-basic-auth-header`) and `jwt-token` have no such rule, so `Authorization: Bearer token` is still detected.

### Byte offsets and ASCII classes

`location`, the context window, `MAX_SCAN_INPUT_LENGTH`, `MAX_SCAN_INPUT_LENGTH_HARD` and every `{n,m}` bound in a built-in pattern count UTF-8 bytes. A match end that would fall inside a multibyte character is extended to the character boundary (fail closed). Built-in regexes are `regex::bytes` with Unicode off: `\b`, `\s`, `\d` and `(?i)` are ASCII-only, and negated classes such as `[^\s]` match every non-ASCII byte. Separator whitespace around keywords, `=`/`:` and after `Bearer` additionally accepts U+00A0 (no-break space) and U+3000 (ideographic space); other non-ASCII spaces are not separators. A non-ASCII space inside a value is part of the value (it is redacted with it). A custom matcher that yields an empty range produces no match.

### Linear scanners

The `regex` crate has no lookaround, so three built-in patterns are hand-written linear scanners (`Matcher::custom`):

- `jwt-token`: segments `eyJ`, `eyJ`, signature, each one or more base64url bytes with no length bound, except that the signature may be empty (an unsigned `alg: none` token, `header.payload.`); the header segment may not contain `eyJ`. That exclusion keeps the header scans of successive starts disjoint, so the scan is linear and a long token is redacted whole. When the second segment does not start with `eyJ`, a compact JWE is tried: `eyJ` header, encrypted key (may be empty), IV, ciphertext and tag (each non-empty), five segments joined by `.`. A JWE attempt scans at most four segments after its header, so the scan stays linear.
- `pem-private-key`: a scanner over two small regexes. It collects every `BEGIN` marker, and only if there is one every `END` marker, once, then pairs each `BEGIN` with the first `END` that starts at least one byte after it, using a forward-moving pointer into the sorted `END` list. An `END` 1 to 16384 bytes after the marker closes the block whatever the body holds; a later `END` closes it when the body up to it is one armor run (lines of base64 characters, `=` and whitespace, and armor header lines `Name: value` such as `Version:`, `Comment:`, `Proc-Type:` or `DEK-Info:`, where a header ending in a backslash continues on the next line), so a PEM or PGP body of any length is redacted in full, `END` marker included. The span runs from the first `BEGIN` through that `END` and consumes any `BEGIN` marker (of any type) inside it, so a nested marker never exposes the outer body. A `BEGIN` with no closing `END` fails closed: the span runs through the end of the body's armor run and at least through the next 16384 bytes after the marker, or to the end of the input if that comes first. A later marker cut by the 16384-byte bound can leave a fragment of its marker text visible. The armor run is scanned only when no `END` lies within the bound, and the block covers the whole run, so cost stays linear in the input plus the marker count and a mebibyte of repeated `BEGIN` markers is cheap. The `BEGIN` and `END` types are independent.
- `generic-password-unquoted`: finds the prefix `(password|passwd|pwd|passphrase|passcode|\bpass\b|\bpw\b)`, optional whitespace, `=`, optional whitespace with a regex, then reads the value directly: the run of bytes that are neither whitespace nor `&`, at least 8 bytes and unbounded above. The value is rejected only when it is wholly a placeholder (3+ `*`, 3+ `x`/`X`, or a single `<...>` or `[...]` of at most 100 inner bytes), so a real password that merely starts with `***` or `xxx` is reported. A rejected candidate resumes the search at its value start, which stays linear because a rejected value is either a run that cannot contain another prefix or at most 102 bytes long.

### Typed configuration

Pattern class and confidence are enums and the matcher is the `Matcher` enum. `StorePolicy::block_on_medium_confidence_count` is `Option<usize>`; 0 is treated as 1. Object redaction operates on `serde_json::Value`, a tree. `ScanOptions` are passed by reference.

## Contracts and Invariants

- No public function panics for any `&str`/`Value` input (empty, oversized, deeply nested, non-ASCII), and no library code uses `unsafe`, `unwrap` or `expect`. The only errors are `DuplicatePatternId`, from `register_pattern`, `create_secret_scanner` and `SecretScanner::register_pattern`, and `UnknownConfidenceOverride`, from `SecretScanner::check_options`.
- Determinism: with a fixed registry, identical `content` and `options` give equal results. `register_pattern` is the only source of change between calls; scanner instances are unaffected by it.
- `redact_object` and `redact_object_with` never mutate their input.
- Secrets never surface verbatim in results: `SecretMatch` holds offsets and a redacted context only, and `reason` strings carry descriptions only.
- Redaction never truncates: all matches in in-bound input are redacted, value tails (`password=`, `token=`, `Bearer`, ...) have no length bound, and overlapping detections are replaced as a union; input over the effective scan limit (by default `MAX_SCAN_INPUT_LENGTH`) is replaced wholesale and never passed through.
- Built-in regexes and the prefilter set are compiled once on first use, or by `warm_up()`. A built-in regex that fails to compile never panics: the pattern is absent from the catalog, `missing_built_in_patterns()` names it, and a test asserts the exact built-in id list. A prefilter set that fails to compile disables prefiltering (every pattern runs). The `regex` crate is linear-time, and bounds (`{n,m}`) are kept on every built-in repetition that has a known maximum; custom `Matcher::Text`/`Bytes` patterns inherit the crate's linear-time guarantee, while a `Matcher::Custom` function is the caller's responsibility.
- `register_pattern` is fail-closed: a built-in cannot be disabled or overridden by re-registering its id.
- Pattern matching is best-effort text matching; a zero false-negative rate is not guaranteed.

## Design notes

- Regex `size_limit` (64 MiB) and `dfa_size_limit` (16 MiB) are upper bounds, not allocations. The worst case is about 16 MiB per built-in regex per concurrently scanning thread; growth has not been measured. A cache that is too small makes the lazy DFA fall back to slower engines.
- Variable-length token tails are unbounded because a bounded run followed by `\b` skips or only partly covers a longer body, and the linear engine makes the unbounded form cheap.
- The JWT and PEM shapes are not regexes because a counted repetition whose body can contain its own start token is slow when starts overlap.
- Every active pattern scans the whole text once. The scaling and budget tests guard only against super-linear regressions.
