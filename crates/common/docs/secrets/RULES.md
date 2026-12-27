# secrets: maintenance rules

Contract: `SPEC.md`. Files: `src/secrets/engine.rs` (composition root), `policy.rs`, `redact.rs`, `types.rs`, `constants.rs`, `errors.rs`, `patterns/*.rs`. Tests: unit tests beside the code and `tests/secrets_*.rs`.

## Test fixtures

- Write every provider-shaped literal (API key, token, webhook URL, PEM, JWT) as `concat!` of split parts, in unit tests, integration tests, doc comments and `README.md`. Push protection rejects the whole literal.

## Structure

- `policy` and `redact` never import `engine`; pass them a scan function.
- Run patterns and resolve overlaps only in `engine.rs`.
- The public surface is what `mod.rs` re-exports. Depend only on `regex`, `serde_json` and `thiserror`. Add no logging.
- Mark every public struct with public fields and every public enum `#[non_exhaustive]`.

## Patterns

- Offsets, context window, length limits and `{n,m}` bounds count UTF-8 bytes.
- Build regexes with `patterns::regex_pattern` or `bytes_regex`. Write separator whitespace as `(?:{SEP})`, never `\s`.
- A new pattern needs: a unique kebab-case id; an entry in `BUILT_IN_IDS`; the catalog length updated in `engine.rs`; `.with_prefilter(source)`; and a time-budget test (`test_support::assert_within_budget`, or a ratio against a linear baseline).
- A prefilter is a case-insensitive superset of what the pattern requires. A wrong one silently drops detections.
- A source that fails to compile must not panic; it is reported by `missing_built_in_patterns()`.
- Leave variable-length token tails unbounded, with no trailing `\b`.
- Do not express `jwt-token` or `pem-private-key` as regexes; keep every scanner linear. In `jwt-token`, keep `eyJ` excluded from the header segment. In `pem-private-key`, never rescan the body per `BEGIN`, and fail closed on a `BEGIN` with no `END`.
- A rejected `generic-password-unquoted` candidate resumes at the value start.
- Keep the `password` keyword family identical across the unquoted, quoted, env-var and `generic-password` patterns and `is_sensitive_key_name`.
- Do not give custom patterns `SecretPattern::assignment_value`.
- Keep the Bearer and quoted patterns that always lose overlap resolution: they detect the shape when another id is excluded. Keep both Bearer entries on `bearer_match_is_plausible`.
- Raise a key name to High confidence only with a benign-value test beside it in `generic_keyword.rs`.
- Never add a bare `key` substring keyword. Keep the breadth of whole-token `key`, `session` and `private`.
- Add no Unicode normalisation crate.

## Engine and redaction

- Scan order: select patterns, match and validate, stamp confidence (override or default), resolve overlaps, build matches. Never read `pattern.confidence` after `collect_raw`.
- Validate override ids only in `SecretScanner::check_options`.
- Redaction replaces the union of each overlap group and never truncates; no per-pattern match cap.
- Build `SecretMatch::context` after overlap dedup from every raw span, so it never carries a neighbouring secret.
- Oversized input fails closed everywhere. Callers gate on `is_clean()`, never on `found` alone.
- A `block_on_medium_confidence_count` of 0 means 1.
- Do per-pattern work once, at registration or once per call, not per string.
- In `redact_object`: scan every number; redact it only on a Medium or High match; decide key sensitivity on the original key; keep the per-base-key collision counter.
- Change the regex `size_limit` or `dfa_size_limit`, or add prefilter-proximity optimisations, only with a measurement.

## Time budgets

- Budgets scale with `PAWELLS_COMMON_TIME_BUDGET_SCALE`. Keep `tests/common/mod.rs` in step with `test_support`.
