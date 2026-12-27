//! Vendor-specific API key and token patterns (`SecretPatternClass::VendorKey`, high confidence).
//!
//! Ids, in order: `openai-key`, `stripe-key`, `github-token`, `slack-token`, `aws-access-key`,
//! `aws-secret-access-key`, `gcp-service-account-credentials`, `azure-connection-string`,
//! `aws-sts-temporary-key`, `gcp-firebase-api-key`, `gitlab-token`, `npm-token`,
//! `huggingface-token`, `sendgrid-key`, `twilio-key`, `slack-webhook-url`. Long-term (`AKIA`) and
//! temporary (`ASIA`) AWS keys have separate ids so they can be excluded independently.
//!
//! The variable-length token bodies (OpenAI, Stripe, GitHub, Slack, Azure, GitLab, npm, Hugging
//! Face, the Slack webhook path) are unbounded and have
//! no trailing `\b`: a bounded run followed by `\b` would skip, or only partly cover, a body longer
//! than the bound. The `regex` crate is linear-time, so unbounded runs over a simple class are
//! cheap.

use super::regex_pattern;
use crate::secrets::types::{Confidence, SecretPattern, SecretPatternClass};

/// OpenAI and Anthropic API keys (`sk-...`, including `sk-proj-...` and `sk-ant-api03-...`): `sk-`
/// plus at least 20 bytes of `[a-zA-Z0-9_-]`, after a word boundary so ordinary words ending in
/// `sk` (`task-force-...`, `desk-lamp-...`) do not match.
const OPENAI_KEY: &str = r"\bsk-[a-zA-Z0-9_-]{20,}";

/// Stripe secret key (`sk_live_...` / `sk_test_...`, at least 24 alphanumerics after the prefix) and
/// restricted key (`rk_live_...` / `rk_test_...`, at least 16).
const STRIPE_KEY: &str =
    r"\b(?:sk_(?:live|test)_[a-zA-Z0-9]{24,}|rk_(?:live|test)_[a-zA-Z0-9]{16,})";

/// GitHub token: `ghp_`/`gho_`/`ghu_`/`ghs_`/`ghr_` plus at least 36 alphanumerics, or a
/// fine-grained personal access token, `github_pat_` plus at least 22 bytes of `[a-zA-Z0-9_]`.
const GITHUB_TOKEN: &str = r"\b(?:gh[pousr]_[a-zA-Z0-9]{36,}|github_pat_[a-zA-Z0-9_]{22,})";

/// Slack token (`xoxb-`/`xoxa-`/`xoxp-`/`xoxr-`/`xoxs-`), at least 10 bytes of `[a-zA-Z0-9-]`.
const SLACK_TOKEN: &str = r"\bxox[baprs]-[a-zA-Z0-9-]{10,}";

/// AWS long-term access key id: `AKIA` plus 16 uppercase alphanumerics.
const AWS_ACCESS_KEY: &str = r"\bAKIA[0-9A-Z]{16}\b";

/// AWS secret access key in its conventional `aws_secret_access_key` assignment: the name (in any
/// case, optionally quoted), `=` or `:` with optional whitespace, an optional opening quote, then 40
/// base64-alphabet bytes. That covers the INI/env form (`aws_secret_access_key = ...`), JSON
/// (`"aws_secret_access_key": "..."`) and YAML (`aws_secret_access_key: ...`). There is
/// deliberately no trailing `\b`: the value may end in `=` padding, which is a non-word character.
const AWS_SECRET_ACCESS_KEY: &str =
    r#"\baws_secret_access_key["']?\s{0,20}[:=]\s{0,20}["']?[a-zA-Z0-9/+=]{40}"#;

/// GCP service account credentials JSON: a `"private_key"` field whose value is a PEM
/// `-----BEGIN PRIVATE KEY-----` block. The body is a run of non-`"` bytes, so it cannot leave the
/// JSON string, and it is unbounded: one `[^"]` class compiles to a single state, where a counted
/// `{1,50000}` repetition compiled to tens of thousands.
const GCP_SERVICE_ACCOUNT: &str =
    r#""private_key":\s*"-----BEGIN PRIVATE KEY-----[^"]+-----END PRIVATE KEY-----""#;

/// Azure storage account key: `AccountKey=` plus at least 86 base64 bytes (an 88-character key,
/// padding included), matched on its own so it is found whatever the protocol, endpoint fields or
/// field order of the surrounding connection string. Case-insensitive, like connection-string keys.
const AZURE_CONNECTION_STRING: &str = r"\bAccountKey=[a-zA-Z0-9+/=]{86,}";

/// AWS STS temporary access key id: `ASIA` plus 16 uppercase alphanumerics.
const AWS_STS_TEMPORARY_KEY: &str = r"\bASIA[0-9A-Z]{16}\b";

/// GCP/Firebase API key: `AIzaSy` plus 33 bytes of `[0-9A-Za-z_-]`, matched on its own.
const GCP_FIREBASE_API_KEY: &str = r"\bAIzaSy[0-9A-Za-z_-]{33}\b";

/// GitLab personal, project or group access token: `glpat-` plus at least 20 bytes of
/// `[a-zA-Z0-9_.-]` (the newer routable tokens are longer and contain `.`).
const GITLAB_TOKEN: &str = r"\bglpat-[a-zA-Z0-9_.-]{20,}";

/// npm access token: `npm_` plus at least 36 alphanumerics. The validator requires a digit in the
/// body, which keeps `npm_` environment-variable names (`npm_config_...`) out.
const NPM_TOKEN: &str = r"\bnpm_[a-zA-Z0-9]{36,}";

/// Hugging Face user access token: `hf_` plus at least 34 alphanumerics.
const HUGGINGFACE_TOKEN: &str = r"\bhf_[a-zA-Z0-9]{34,}";

/// SendGrid API key: `SG.`, a 22-byte key id, `.`, then a 43-byte secret (both base64url).
const SENDGRID_KEY: &str = r"\bSG\.[a-zA-Z0-9_-]{22}\.[a-zA-Z0-9_-]{43}\b";

/// Twilio API key SID (`SK`) or account SID (`AC`) plus 32 lowercase hex digits. The validator
/// requires both a digit and a letter in the hex body.
const TWILIO_KEY: &str = r"\b(?:SK|AC)[0-9a-f]{32}\b";

/// Slack incoming-webhook or workflow URL: `https://hooks.slack.com/services/...` (also
/// `/workflows/` and `/triggers/`). The path is the secret, so the whole URL is matched.
const SLACK_WEBHOOK_URL: &str =
    r"https://hooks\.slack\.com/(?:services|workflows|triggers)/[a-zA-Z0-9/_-]+";

/// Whether `text` contains an ASCII digit.
fn has_digit(text: &str) -> bool {
    text.bytes().any(|byte| byte.is_ascii_digit())
}

/// Whether the body after the two-letter Twilio prefix has both a digit and a hex letter.
fn is_mixed_hex_body(text: &str) -> bool {
    let body = text.get(2..).unwrap_or_default();
    has_digit(body) && body.bytes().any(|byte| byte.is_ascii_lowercase())
}

/// Vendor-key catalog entries, in catalog order.
pub(crate) fn patterns() -> Vec<SecretPattern> {
    // (id, description, source, case_insensitive, prefilter)
    let entries: [(&str, &str, &str, bool, &'static str); 16] = [
        ("openai-key", "OpenAI API key", OPENAI_KEY, false, "sk-"),
        (
            "stripe-key",
            "Stripe secret or restricted key",
            STRIPE_KEY,
            false,
            "[sr]k_",
        ),
        (
            "github-token",
            "GitHub token",
            GITHUB_TOKEN,
            false,
            "gh[pousr]_|github_pat_",
        ),
        ("slack-token", "Slack token", SLACK_TOKEN, false, "xox"),
        (
            "aws-access-key",
            "AWS access key",
            AWS_ACCESS_KEY,
            false,
            "akia",
        ),
        (
            "aws-secret-access-key",
            "AWS secret access key",
            AWS_SECRET_ACCESS_KEY,
            true,
            "aws_secret_access_key",
        ),
        (
            "gcp-service-account-credentials",
            "GCP service account key",
            GCP_SERVICE_ACCOUNT,
            false,
            "\"private_key\"",
        ),
        (
            "azure-connection-string",
            "Azure storage account key",
            AZURE_CONNECTION_STRING,
            true,
            "accountkey=",
        ),
        (
            "aws-sts-temporary-key",
            "AWS STS temporary access key",
            AWS_STS_TEMPORARY_KEY,
            false,
            "asia",
        ),
        (
            "gcp-firebase-api-key",
            "GCP/Firebase API key",
            GCP_FIREBASE_API_KEY,
            false,
            "aizasy",
        ),
        (
            "gitlab-token",
            "GitLab access token",
            GITLAB_TOKEN,
            false,
            "glpat-",
        ),
        ("npm-token", "npm access token", NPM_TOKEN, false, "npm_"),
        (
            "huggingface-token",
            "Hugging Face access token",
            HUGGINGFACE_TOKEN,
            false,
            "hf_",
        ),
        (
            "sendgrid-key",
            "SendGrid API key",
            SENDGRID_KEY,
            false,
            r"sg\.",
        ),
        (
            "twilio-key",
            "Twilio API key or account SID",
            TWILIO_KEY,
            false,
            r"(?:sk|ac)[0-9a-f]{32}",
        ),
        (
            "slack-webhook-url",
            "Slack webhook URL",
            SLACK_WEBHOOK_URL,
            false,
            r"hooks\.slack\.com",
        ),
    ];

    entries
        .into_iter()
        .filter_map(|(id, description, source, case_insensitive, prefilter)| {
            let pattern = regex_pattern(
                id,
                SecretPatternClass::VendorKey,
                description,
                Confidence::High,
                source,
                case_insensitive,
            )?
            .with_prefilter(prefilter);
            Some(match id {
                "npm-token" => pattern.with_validator(has_digit),
                "twilio-key" => pattern.with_validator(is_mixed_hex_body),
                _ => pattern,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::super::test_support::{
        assert_within_budget, find, is_match, matched_texts, validates,
    };
    use super::*;

    const ALNUM_ALPHABET: &str = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
    const UPPER_ALNUM_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    const BASE64_ALPHABET: &str = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789+/";
    const ADVERSARIAL_JUNK_LENGTH: usize = 100_000;

    static PATTERNS: LazyLock<Vec<SecretPattern>> = LazyLock::new(patterns);

    /// A value of exactly `length` characters drawn by cycling `alphabet`.
    fn build_fixed_length_value(alphabet: &str, length: usize) -> String {
        alphabet.chars().cycle().take(length).collect()
    }

    fn pattern(id: &str) -> &'static SecretPattern {
        find(&PATTERNS, id)
    }

    #[test]
    fn has_exactly_the_documented_ids_in_order() {
        let ids: Vec<&str> = PATTERNS.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "openai-key",
                "stripe-key",
                "github-token",
                "slack-token",
                "aws-access-key",
                "aws-secret-access-key",
                "gcp-service-account-credentials",
                "azure-connection-string",
                "aws-sts-temporary-key",
                "gcp-firebase-api-key",
                "gitlab-token",
                "npm-token",
                "huggingface-token",
                "sendgrid-key",
                "twilio-key",
                "slack-webhook-url",
            ]
        );
    }

    #[test]
    fn every_pattern_is_a_high_confidence_vendor_key() {
        for pattern in PATTERNS.iter() {
            assert_eq!(pattern.class, SecretPatternClass::VendorKey);
            assert_eq!(pattern.confidence, Confidence::High);
            let validated = matches!(pattern.id.as_str(), "npm-token" | "twilio-key");
            assert_eq!(pattern.validate.is_some(), validated, "{}", pattern.id);
        }
    }

    #[test]
    fn aws_long_term_and_temporary_keys_have_distinct_ids() {
        assert_ne!(
            pattern("aws-access-key").id,
            pattern("aws-sts-temporary-key").id
        );
    }

    #[test]
    fn openai_key_matches_a_realistic_key() {
        let key = format!("sk-{}", build_fixed_length_value(ALNUM_ALPHABET, 24));
        let content = format!("OPENAI_API_KEY={key}");
        assert_eq!(
            matched_texts(pattern("openai-key"), &content),
            [key.as_str()]
        );
    }

    #[test]
    fn stripe_key_matches_a_realistic_test_mode_key() {
        let key = format!("sk_test_{}", build_fixed_length_value(ALNUM_ALPHABET, 24));
        let content = format!("Stripe key: {key}");
        assert_eq!(
            matched_texts(pattern("stripe-key"), &content),
            [key.as_str()]
        );
    }

    #[test]
    fn github_token_matches_a_realistic_personal_access_token() {
        let token = format!("ghp_{}", build_fixed_length_value(ALNUM_ALPHABET, 36));
        let content = format!("GITHUB_TOKEN={token}");
        assert_eq!(
            matched_texts(pattern("github-token"), &content),
            [token.as_str()]
        );
    }

    #[test]
    fn slack_token_matches_a_realistic_bot_token() {
        let token = format!("xoxb-{}", build_fixed_length_value(ALNUM_ALPHABET, 10));
        let content = format!("SLACK_BOT_TOKEN={token}");
        assert_eq!(
            matched_texts(pattern("slack-token"), &content),
            [token.as_str()]
        );
    }

    #[test]
    fn aws_access_key_matches_the_published_example_key() {
        let key = concat!("AKIA", "IOSFODNN7EXAMPLE");
        let content = format!("aws_access_key_id = {key}");
        assert_eq!(matched_texts(pattern("aws-access-key"), &content), [key]);
    }

    #[test]
    fn aws_secret_access_key_matches_an_assignment() {
        let secret = build_fixed_length_value(BASE64_ALPHABET, 40);
        let content = format!("aws_secret_access_key = {secret}");
        assert_eq!(
            matched_texts(pattern("aws-secret-access-key"), &content),
            [content.as_str()]
        );
    }

    #[test]
    fn aws_secret_access_key_matches_with_base64_padding() {
        let secret = format!("{}=", build_fixed_length_value(BASE64_ALPHABET, 39));
        let content = format!("aws_secret_access_key={secret}");
        assert_eq!(
            matched_texts(pattern("aws-secret-access-key"), &content),
            [content.as_str()]
        );
    }

    #[test]
    fn gcp_service_account_matches_a_private_key_field() {
        let body = "MIIFakeExampleKeyData1234567890abcdefghijklmnopqrstuvwxyz";
        let value = format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----");
        let content = format!(r#"{{"type": "service_account", "private_key": "{value}"}}"#);
        let expected = format!(r#""private_key": "{value}""#);
        assert_eq!(
            matched_texts(pattern("gcp-service-account-credentials"), &content),
            [expected.as_str()]
        );
    }

    #[test]
    fn azure_connection_string_matches_the_account_key_field() {
        let key = build_fixed_length_value(BASE64_ALPHABET, 88);
        let content = format!(
            "DefaultEndpointsProtocol=https;AccountName=fakestorageacct;AccountKey={key};EndpointSuffix=core.windows.net"
        );
        let expected = format!("AccountKey={key}");
        assert_eq!(
            matched_texts(pattern("azure-connection-string"), &content),
            [expected.as_str()]
        );
    }

    #[test]
    fn azure_account_key_is_found_whatever_the_neighbouring_fields() {
        let key = format!("{}==", build_fixed_length_value(BASE64_ALPHABET, 86));
        let expected = format!("AccountKey={key}");
        for content in [
            format!("DefaultEndpointsProtocol=http;AccountName=acct;AccountKey={key}"),
            format!(
                "DefaultEndpointsProtocol=https;AccountName=acct;BlobEndpoint=https://acct.blob.core.windows.net/;AccountKey={key};"
            ),
            format!("AccountName=acct;AccountKey={key};EndpointSuffix=core.windows.net"),
            format!("accountkey={key}"),
            format!("AccountKey={key}"),
        ] {
            let found = matched_texts(pattern("azure-connection-string"), &content);
            assert_eq!(found.len(), 1, "{content}");
            assert!(
                found[0].eq_ignore_ascii_case(&expected),
                "{content}: {found:?}"
            );
        }
    }

    #[test]
    fn azure_account_key_rejects_short_values_and_other_fields() {
        let short = build_fixed_length_value(BASE64_ALPHABET, 85);
        assert!(!is_match(
            pattern("azure-connection-string"),
            &format!("AccountKey={short};")
        ));
        for content in [
            "AccountKey=short",
            "AccountKey: not-an-assignment",
            "MyAccountKey=abc",
            "the AccountKey field is documented here",
        ] {
            assert!(
                !is_match(pattern("azure-connection-string"), content),
                "{content}"
            );
        }
    }

    #[test]
    fn aws_sts_key_matches_an_asia_prefixed_key() {
        let key = format!("ASIA{}", build_fixed_length_value(UPPER_ALNUM_ALPHABET, 16));
        let content = format!("aws_access_key_id = {key}");
        assert_eq!(
            matched_texts(pattern("aws-sts-temporary-key"), &content),
            [key.as_str()]
        );
    }

    #[test]
    fn aws_sts_key_does_not_match_an_akia_key() {
        assert!(!is_match(
            pattern("aws-sts-temporary-key"),
            concat!("AKIA", "IOSFODNN7EXAMPLE")
        ));
    }

    #[test]
    fn firebase_key_matches_a_bare_key() {
        let key = format!("AIzaSy{}", build_fixed_length_value(ALNUM_ALPHABET, 33));
        let content = format!("FIREBASE_API_KEY={key}");
        assert_eq!(
            matched_texts(pattern("gcp-firebase-api-key"), &content),
            [key.as_str()]
        );
    }

    #[test]
    fn firebase_key_alone_is_not_a_service_account_credential() {
        let key = format!("AIzaSy{}", build_fixed_length_value(ALNUM_ALPHABET, 33));
        assert!(!is_match(pattern("gcp-service-account-credentials"), &key));
    }

    /// `length` letters and digits, with `-` at byte 40 and `_` at byte 80 when `separators` is set.
    fn build_key_body(length: usize, separators: bool) -> String {
        (0..length)
            .zip(ALNUM_ALPHABET.chars().cycle())
            .map(|(index, letter)| match index {
                40 if separators => '-',
                80 if separators => '_',
                _ => letter,
            })
            .collect()
    }

    #[test]
    fn openai_key_matches_a_long_project_key_without_a_trailing_boundary() {
        let key = format!("sk-proj-{}", build_key_body(156, false));
        assert_eq!(matched_texts(pattern("openai-key"), &key), [key.as_str()]);
        assert_eq!(key.len(), 3 + 5 + 156);
    }

    #[test]
    fn openai_key_covers_a_key_with_separators_in_full() {
        let key = format!("sk-proj-{}", build_key_body(156, true));
        let content = format!("OPENAI_API_KEY={key}");
        assert_eq!(
            matched_texts(pattern("openai-key"), &content),
            [key.as_str()]
        );
    }

    #[test]
    fn openai_key_matches_an_anthropic_key() {
        let key = format!("sk-ant-api03-{}AA", build_key_body(103, false));
        assert_eq!(matched_texts(pattern("openai-key"), &key), [key.as_str()]);
        assert!(key.ends_with("AA"));
    }

    #[test]
    fn openai_key_stops_at_punctuation_quotes_and_newlines() {
        let key = format!("sk-proj-{}", build_key_body(100, false));
        for (content, tail) in [
            (format!("\"{key}\""), "\""),
            (format!("'{key}'"), "'"),
            (format!("{key}."), "."),
            (format!("{key},next"), ",next"),
            (format!("{key})"), ")"),
            (format!("{key}\nnext line"), "\nnext line"),
            (format!("{key} trailing"), " trailing"),
        ] {
            let found = matched_texts(pattern("openai-key"), &content);
            assert_eq!(found, [key.as_str()], "{content}");
            assert!(content.ends_with(tail));
        }
    }

    #[test]
    fn openai_key_does_not_match_ordinary_words() {
        for content in [
            "the task-force-members-assemble-at-dawn-today",
            "a desk-lamp-with-a-very-long-hyphenated-name",
            "risk-assessment-and-mitigation-plan-2024",
            "mask-all-the-things-that-need-masking",
            "sk-short",
            "sk-nineteen-chars-xx",
            "ask-me-anything-about-the-release-notes",
        ] {
            assert!(!is_match(pattern("openai-key"), content), "{content}");
        }
    }

    #[test]
    fn stripe_key_matches_restricted_keys() {
        for prefix in ["rk_live_", "rk_test_"] {
            let key = format!("{prefix}{}", build_fixed_length_value(ALNUM_ALPHABET, 24));
            let content = format!("restricted: {key}.");
            assert_eq!(
                matched_texts(pattern("stripe-key"), &content),
                [key.as_str()]
            );
        }
        let short = format!("rk_live_{}", build_fixed_length_value(ALNUM_ALPHABET, 15));
        assert!(!is_match(pattern("stripe-key"), &short));
    }

    #[test]
    fn stripe_key_covers_a_body_longer_than_one_hundred_bytes() {
        let key = format!("sk_live_{}", build_fixed_length_value(ALNUM_ALPHABET, 140));
        assert_eq!(matched_texts(pattern("stripe-key"), &key), [key.as_str()]);
    }

    #[test]
    fn github_token_matches_fine_grained_personal_access_tokens() {
        let token = format!(
            "github_pat_11ABCDEFG0{}_{}",
            build_fixed_length_value(ALNUM_ALPHABET, 20),
            build_fixed_length_value(ALNUM_ALPHABET, 40)
        );
        let content = format!("export GH_TOKEN={token} # ci");
        assert_eq!(
            matched_texts(pattern("github-token"), &content),
            [token.as_str()]
        );
    }

    #[test]
    fn github_token_rejects_short_and_unrelated_values() {
        for content in [
            "github_pat_short",
            "ghp_tooshort",
            "my_github_pat_in_prose",
            "github_pat is a kind of token",
        ] {
            assert!(!is_match(pattern("github-token"), content), "{content}");
        }
    }

    #[test]
    fn github_token_covers_a_body_longer_than_the_documented_maximum() {
        let token = format!("ghp_{}", build_fixed_length_value(ALNUM_ALPHABET, 300));
        assert_eq!(
            matched_texts(pattern("github-token"), &token),
            [token.as_str()]
        );
    }

    #[test]
    fn near_matching_prefixes_stay_within_budget() {
        let junk = ADVERSARIAL_JUNK_LENGTH;
        // The AWS secret pattern has no trailing `\b`, so junk from the value's own alphabet would
        // satisfy the fixed `{40}`; spaces keep the case genuinely non-matching.
        // The variable-length token bodies are unbounded with no trailing `\b`, so a long run of the
        // body alphabet matches; these inputs repeat a prefix whose body is too short instead.
        let cases = [
            ("openai-key", "sk-a!".repeat(junk / 5)),
            ("stripe-key", "sk_test_a!".repeat(junk / 10)),
            ("github-token", "ghp_a!".repeat(junk / 6)),
            ("slack-token", "xoxb-a!".repeat(junk / 7)),
            ("aws-access-key", format!("AKIA{}!", "A".repeat(junk))),
            (
                "aws-secret-access-key",
                format!("aws_secret_access_key = {}!", " ".repeat(junk)),
            ),
            (
                "gcp-service-account-credentials",
                format!(
                    "\"private_key\": \"-----BEGIN PRIVATE KEY-----{}!",
                    "a".repeat(junk)
                ),
            ),
            (
                "azure-connection-string",
                format!(
                    "DefaultEndpointsProtocol=https;AccountName={}!",
                    "a".repeat(junk)
                ),
            ),
            (
                "aws-sts-temporary-key",
                format!("ASIA{}!", "A".repeat(junk)),
            ),
            (
                "gcp-firebase-api-key",
                format!("AIzaSy{}!", "a".repeat(junk)),
            ),
        ];

        for (id, input) in cases {
            assert_within_budget(id, || {
                assert!(!is_match(pattern(id), &input), "{id}");
            });
        }
    }

    #[test]
    fn aws_secret_access_key_matches_quoted_colon_and_yaml_forms() {
        let secret = build_fixed_length_value(BASE64_ALPHABET, 40);
        for content in [
            format!("aws_secret_access_key = {secret}"),
            format!("\"aws_secret_access_key\": \"{secret}\""),
            format!("'aws_secret_access_key': '{secret}'"),
            format!("aws_secret_access_key: {secret}"),
            format!("AWS_SECRET_ACCESS_KEY={secret}"),
        ] {
            let found = matched_texts(pattern("aws-secret-access-key"), &content);
            assert_eq!(found.len(), 1, "{content}");
            assert!(found[0].ends_with(&secret), "{content}");
        }
    }

    #[test]
    fn gitlab_token_matches_a_personal_access_token() {
        let token = format!("glpat-{}", build_fixed_length_value(ALNUM_ALPHABET, 20));
        let content = format!("GITLAB_TOKEN={token} next");
        assert_eq!(
            matched_texts(pattern("gitlab-token"), &content),
            [token.as_str()]
        );
        assert!(!is_match(pattern("gitlab-token"), "glpat-short"));
    }

    #[test]
    fn npm_token_matches_a_token_and_rejects_variable_names() {
        let token = format!("npm_{}", build_fixed_length_value(ALNUM_ALPHABET, 36));
        let text = format!("//registry.npmjs.org/:_authToken={token}");
        assert_eq!(matched_texts(pattern("npm-token"), &text), [token.as_str()]);
        assert!(validates(pattern("npm-token"), &token));

        let no_digit = format!("npm_{}", "a".repeat(36));
        assert!(!validates(pattern("npm-token"), &no_digit));
        assert!(!is_match(pattern("npm-token"), "npm_config_registry_url"));
    }

    #[test]
    fn huggingface_token_matches_a_token() {
        let token = format!("hf_{}", build_fixed_length_value(ALNUM_ALPHABET, 34));
        assert_eq!(
            matched_texts(pattern("huggingface-token"), &format!("HF_TOKEN={token}")),
            [token.as_str()]
        );
        assert!(!is_match(pattern("huggingface-token"), "hf_short_value"));
    }

    #[test]
    fn sendgrid_key_matches_the_two_part_format() {
        let key = format!(
            "SG.{}.{}",
            build_fixed_length_value(ALNUM_ALPHABET, 22),
            build_fixed_length_value(ALNUM_ALPHABET, 43)
        );
        assert_eq!(
            matched_texts(pattern("sendgrid-key"), &format!("key: {key}")),
            [key.as_str()]
        );
        assert!(!is_match(pattern("sendgrid-key"), "SG.short.value"));
    }

    #[test]
    fn twilio_key_matches_api_key_and_account_sids() {
        let body = build_fixed_length_value("0123456789abcdef", 32);
        for sid in [format!("SK{body}"), format!("AC{body}")] {
            assert_eq!(
                matched_texts(pattern("twilio-key"), &format!("sid={sid} ")),
                [sid.as_str()]
            );
            assert!(validates(pattern("twilio-key"), &sid));
        }
        assert!(!validates(
            pattern("twilio-key"),
            &format!("AC{}", "0".repeat(32))
        ));
        assert!(!is_match(
            pattern("twilio-key"),
            &format!("AC{}", "0".repeat(31))
        ));
    }

    #[test]
    fn slack_webhook_url_matches_the_whole_url() {
        let url = concat!(
            "https://hook",
            "s.slack.com/services/T00000000/B00000000/XXXXXXXXXXXXXXXXXXXXXXXX"
        );
        assert_eq!(
            matched_texts(pattern("slack-webhook-url"), &format!("post to {url} now")),
            [url]
        );
        assert!(!is_match(
            pattern("slack-webhook-url"),
            "https://hooks.slack.com/"
        ));
    }
}
