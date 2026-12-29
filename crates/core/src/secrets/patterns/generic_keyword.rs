//! Generic, vendor-agnostic keyword-assignment patterns: `token=...`, `api_key=...`,
//! `password=...`, `secret=...`, an `authorization`/`auth` field or header, a bare `Bearer <token>`
//! value, a `Basic`/`Bearer` authorization header value, a high-signal key or credential field
//! assignment such as `private_key: "..."`, and a compound/snake_case field assignment such as
//! `session_key: "..."`.
//!
//! The compound entry embeds [`COMPOUND_SECRET_KEYWORD_FRAGMENT`], the single source of that
//! alternation. Separator whitespace ([`SEP`]: ASCII whitespace, U+00A0 or U+3000) is bounded
//! (`{0,20}`); the value tails are unbounded so a long value is redacted whole, never truncated. The
//! `regex` crate is linear-time and no quantifier is nested inside another, so matching time does
//! not depend on adversarial input.

use super::generic_secret::is_placeholder;
use super::{SEP, bearer_match_is_plausible, regex_pattern};
use crate::secrets::constants::COMPOUND_SECRET_KEYWORD_FRAGMENT;
use crate::secrets::types::{Confidence, SecretPattern, SecretPatternClass};

/// The "quoted-or-bare value" tail shared by every assignment-style pattern: an optional quote (the
/// closing quote of a quoted key name, as in `"token": "..."`), a separator (`:`, `=`, `=>`, `:=` or
/// `==`, each with optional surrounding [`SEP`] whitespace), then either a double-quoted value, a
/// single-quoted value or a bare run of non-whitespace bytes.
///
/// A quoted value runs to its own closing quote, so it may contain the other quote character
/// (`"it's"`, `'say "hi"'`); a backslash-escaped quote does not close a double-quoted value. A
/// quoted value with no closing quote falls back to the bare alternative. None of the value forms is
/// length-bounded. The keyword is not anchored on the left, so it also matches inside longer names
/// (`mytoken=...`) and the match starts at the keyword.
fn assignment_value_tail() -> String {
    format!(
        r#"(?:{SEP}){{0,20}}["']?(?:{SEP}){{0,20}}(?::=|==|=>|[:=])(?:{SEP}){{0,20}}(?:"(?:[^"\\]|\\(?s:.))*"|'(?:[^'\\]|\\(?s:.))*'|\S+)"#
    )
}

/// The value of a keyword assignment matched by [`assignment_value_tail`]: the text after the
/// separator (`:=`, `==`, `=>`, `:` or `=`, none of which occurs in a keyword or in the optional
/// quote and whitespace before it) and its whitespace, without the quotes of a quoted value. A
/// double- or single-quoted value is unquoted; an unterminated quote leaves the bare run as is.
fn assignment_value(matched: &str) -> &str {
    let value = assignment_raw_value(matched);
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|tail| tail.strip_suffix(quote))
        {
            return inner;
        }
    }
    value
}

/// The value of a keyword assignment as written: the text after the separator and its whitespace,
/// quotes included. [`assignment_value`] unquotes it.
fn assignment_raw_value(matched: &str) -> &str {
    let Some(at) = matched.find([':', '=']) else {
        return "";
    };
    let rest = matched.get(at..).unwrap_or_default();
    let operator = if rest.starts_with(":=") || rest.starts_with("==") || rest.starts_with("=>") {
        2
    } else {
        1
    };
    rest.get(operator..)
        .unwrap_or_default()
        .trim_start_matches(|c: char| {
            c.is_ascii_whitespace() || matches!(c, '\x0B' | '\u{A0}' | '\u{3000}')
        })
}

/// Longest `{{...}}` template span treated as a placeholder, in bytes.
const TEMPLATE_MAX: usize = 100;

/// Whether `value` is wholly a placeholder rather than a secret, for the four generic assignment
/// patterns: everything [`is_placeholder`] accepts (three or more `*`, three or more `x`/`X`, one
/// `<...>` or `[...]` span of single-case placeholder words), plus three or more `.`, a `${NAME}` reference (`NAME` is
/// `[A-Za-z_][A-Za-z0-9_]*`), a `{{...}}` template expression of at most 100 inner bytes (see
/// [`is_template_expression`]), and, ASCII
/// case-insensitively, one of the words `changeme`, `change-me`, `change_me`, `placeholder`, or
/// `your-...-here` / `your_..._here`. A value that merely starts with, or contains, one of these
/// forms is not a placeholder, so `password=hunter2` and `changeme1` are still detected.
fn is_generic_placeholder(value: &str) -> bool {
    let bytes = value.as_bytes();
    if is_placeholder(bytes) {
        return true;
    }
    if bytes.len() >= 3 && bytes.iter().all(|&byte| byte == b'.') {
        return true;
    }
    if let Some(name) = value
        .strip_prefix("${")
        .and_then(|rest| rest.strip_suffix('}'))
    {
        let mut chars = name.bytes();
        let starts = chars
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_');
        return starts && chars.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    }
    if let Some(inner) = value
        .strip_prefix("{{")
        .and_then(|rest| rest.strip_suffix("}}"))
        && inner.len() <= TEMPLATE_MAX
        && is_template_expression(inner)
    {
        return true;
    }
    let lower = value.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "changeme" | "change-me" | "change_me" | "placeholder"
    ) || ((lower.starts_with("your-") || lower.starts_with("your_"))
        && (lower.ends_with("-here") || lower.ends_with("_here"))
        && lower.len() >= "your-x-here".len())
}

/// Whether `inner` (the text between `{{` and `}}`) is a template expression: optional spaces, a
/// variable path of identifier segments joined by `.` (with an optional leading `.`, as in
/// `.Values.password`), then zero or more `| filter` names, each an identifier. Anything else
/// (`hunter2!x`, `a b`) is not, so such a value stays detected.
fn is_template_expression(inner: &str) -> bool {
    let mut parts = inner.split('|');
    let Some(path) = parts.next() else {
        return false;
    };
    let path = path.trim_matches(' ');
    let path = path.strip_prefix('.').unwrap_or(path);
    !path.is_empty()
        && path.split('.').all(is_identifier)
        && parts.all(|filter| is_identifier(filter.trim_matches(' ')))
}

/// Whether `segment` is an identifier: `[A-Za-z_][A-Za-z0-9_]*`.
fn is_identifier(segment: &str) -> bool {
    let mut bytes = segment.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Validator of the four generic assignment patterns: the match is discarded when its value is a
/// placeholder.
fn assignment_is_not_placeholder(matched: &str) -> bool {
    !is_generic_placeholder(assignment_value(matched))
}

/// Fewest value bytes (quotes not counted) of a `generic-secret-key-assignment` match. A shorter
/// value is left to the medium `generic-compound-secret-keyword`, so `accesskey="s"` or
/// `credentials: 'include'` never blocks storage on its own.
const SECRET_KEY_ASSIGNMENT_MIN_VALUE: usize = 8;

/// Values of a `credentials` field that are configuration, not a secret (the Fetch API's
/// `credentials: 'same-origin'`; `include` and `omit` are below the length minimum anyway).
const BENIGN_CREDENTIAL_VALUES: [&str; 1] = ["same-origin"];

/// Validator of `generic-secret-key-assignment`: the value is at least
/// [`SECRET_KEY_ASSIGNMENT_MIN_VALUE`] bytes, not a placeholder and not a benign `credentials`
/// mode. An unquoted value must also not read as prose or code: it is not a plain word (ASCII
/// letters only, as in `credentials: Permission denied`), contains no `(` (a call such as
/// `os.getenv("KEY")`) and no `[` (an index such as `settings["k"]`), and is not a dotted
/// identifier path (`config.access_key`). A `credential`/`credentials` keyword with an unquoted
/// value additionally needs an `=`, `:=`, `=>` or `==` operator, never a bare `:`, because
/// `credentials: ...` is common in error messages. A rejected match is still reported by the medium
/// `generic-compound-secret-keyword` where that pattern matches.
fn secret_key_assignment_is_plausible(matched: &str) -> bool {
    let raw = assignment_raw_value(matched);
    let value = assignment_value(matched);
    let quoted = raw.starts_with(['"', '\'']) && raw.len() > value.len();
    value.len() >= SECRET_KEY_ASSIGNMENT_MIN_VALUE
        && !is_generic_placeholder(value)
        && !BENIGN_CREDENTIAL_VALUES
            .iter()
            .any(|benign| value.eq_ignore_ascii_case(benign))
        && (quoted
            || !(value.bytes().all(|byte| byte.is_ascii_alphabetic())
                || value.contains(['(', '['])
                || is_dotted_identifier_path(value)
                || is_colon_credential_assignment(matched)))
}

/// Whether `matched` assigns to a `credential`/`credentials` keyword with a bare `:` operator
/// (not `:=`).
fn is_colon_credential_assignment(matched: &str) -> bool {
    let Some(at) = matched.find([':', '=']) else {
        return false;
    };
    let keyword = matched.get(..at).unwrap_or_default();
    let rest = matched.get(at..).unwrap_or_default();
    keyword.to_ascii_lowercase().contains("credential")
        && rest.starts_with(':')
        && !rest.starts_with(":=")
}

/// Whether `value` is two or more identifier segments (`[A-Za-z_][A-Za-z0-9_]*`) joined by `.`,
/// such as `config.access_key` or `self.secret_key`.
fn is_dotted_identifier_path(value: &str) -> bool {
    value.contains('.') && value.split('.').all(is_identifier)
}

/// Marks an assignment pattern: placeholder values are skipped and the value is measurable.
fn assignment_pattern(pattern: SecretPattern) -> SecretPattern {
    pattern
        .with_validator(assignment_is_not_placeholder)
        .with_assignment_value(assignment_value)
}

/// `Bearer <token>`: the keyword, [`SEP`] whitespace, then one or more non-whitespace bytes.
fn bearer_source() -> String {
    format!(r"Bearer(?:{SEP})+\S+")
}

/// `Authorization: Basic|Bearer <value>` header shape with bounded separator whitespace.
fn basic_auth_header_source() -> String {
    format!(
        r#"(?:authorization|auth)(?:{SEP}){{0,20}}["']?(?:{SEP}){{0,20}}:(?:{SEP}){{0,20}}["']?(?:Basic|Bearer)(?:{SEP}){{1,20}}\S+"#
    )
}

/// Generic keyword-assignment and authorization-header patterns, in catalog order.
///
/// `generic-bearer-token` covers every `bearer-token` match (`Bearer` plus a run of token bytes) and
/// comes first in the catalog, so on a tie it is the reported id; `bearer-token` is kept so that
/// excluding one id by `ScanOptions::exclude_pattern_ids` still leaves `Bearer` values detected.
pub(crate) fn patterns() -> Vec<SecretPattern> {
    let tail = assignment_value_tail();
    let assignment = |keyword: &str| format!("{keyword}{tail}");
    let compound = format!("(?:{COMPOUND_SECRET_KEYWORD_FRAGMENT}){tail}");
    let secret_key = assignment(
        r"(?:(?:private|signing|secret|encryption|master)[_-]?key|access[_-]key|credentials?)",
    );

    [
        regex_pattern(
            "generic-token",
            SecretPatternClass::GenericSecret,
            "Generic token assignment (e.g. `token=<value>`, `token: \"<value>\"`)",
            Confidence::High,
            &assignment("token"),
            true,
        )
        .map(|p| assignment_pattern(p.with_prefilter("token"))),
        regex_pattern(
            "generic-api-key",
            SecretPatternClass::GenericSecret,
            "Generic API key assignment (e.g. `api_key=<value>`, `api-key: \"<value>\"`)",
            Confidence::High,
            &assignment("api[_-]?key"),
            true,
        )
        .map(|p| assignment_pattern(p.with_prefilter("api"))),
        regex_pattern(
            "generic-password",
            SecretPatternClass::Credential,
            "Generic password assignment (e.g. `password=<value>`, `pwd=<value>`, `passphrase: \"<value>\"`)",
            Confidence::High,
            &assignment(r"(?:password|passwd|passcode|passphrase|pwd|\bpass\b|\bpw\b)"),
            true,
        )
        .map(|p| assignment_pattern(p.with_prefilter("pass|pw"))),
        regex_pattern(
            "generic-secret",
            SecretPatternClass::GenericSecret,
            "Generic secret assignment (e.g. `secret=<value>`, `secret: \"<value>\"`)",
            Confidence::High,
            &assignment("secret"),
            true,
        )
        .map(|p| assignment_pattern(p.with_prefilter("secret"))),
        regex_pattern(
            "generic-authorization",
            SecretPatternClass::Credential,
            "Generic authorization/auth field or header assignment (e.g. `authorization=<value>`, `auth: \"<value>\"`)",
            Confidence::Medium,
            &assignment("(?:authorization|auth)"),
            true,
        )
        .map(|p| p.with_prefilter("auth")),
        regex_pattern(
            "generic-bearer-token",
            SecretPatternClass::Credential,
            "Bare Bearer token value (e.g. `Bearer eyJhbGciOi...`)",
            Confidence::High,
            &bearer_source(),
            true,
        )
        .map(|p| {
            p.with_prefilter("bearer")
                .with_validator(bearer_match_is_plausible)
        }),
        regex_pattern(
            "generic-basic-auth-header",
            SecretPatternClass::Credential,
            "Basic or Bearer authorization header value (e.g. `Authorization: Basic <base64>`)",
            Confidence::High,
            &basic_auth_header_source(),
            true,
        )
        .map(|p| p.with_prefilter("auth")),
        regex_pattern(
            "generic-secret-key-assignment",
            SecretPatternClass::GenericSecret,
            "High-signal key or credential field assignment (e.g. `private_key: \"<value>\"`, `signing_key=<value>`, `access_key=<value>`, `credential=<value>`)",
            Confidence::High,
            &secret_key,
            true,
        )
        .map(|p| {
            p.with_prefilter("key|credential")
                .with_validator(secret_key_assignment_is_plausible)
                .with_assignment_value(assignment_value)
        }),
        regex_pattern(
            "generic-compound-secret-keyword",
            SecretPatternClass::GenericSecret,
            "Compound/snake_case secret-shaped field assignment (e.g. `secret_key: \"<value>\"`, `client_secret=<value>`)",
            Confidence::Medium,
            &compound,
            true,
        )
        .map(|p| {
            p.with_prefilter("secret|token|key|password|credential")
                .with_assignment_value(assignment_value)
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use regex::Regex;

    use super::super::test_support::{
        assert_within_budget, find, is_match, matched_texts, validates,
    };
    use super::*;

    static PATTERNS: LazyLock<Vec<SecretPattern>> = LazyLock::new(patterns);

    fn test_pattern(id: &str, content: &str) -> bool {
        is_match(find(&PATTERNS, id), content)
    }

    fn matches_any_generic_keyword_pattern(content: &str) -> bool {
        PATTERNS.iter().any(|p| is_match(p, content))
    }

    #[test]
    fn exports_exactly_the_eight_documented_ids_in_order() {
        let ids: Vec<&str> = PATTERNS.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "generic-token",
                "generic-api-key",
                "generic-password",
                "generic-secret",
                "generic-authorization",
                "generic-bearer-token",
                "generic-basic-auth-header",
                "generic-secret-key-assignment",
                "generic-compound-secret-keyword",
            ]
        );
    }

    #[test]
    fn every_pattern_has_a_description_and_the_validated_ids_are_known() {
        for pattern in PATTERNS.iter() {
            assert!(!pattern.description.is_empty());
            assert_eq!(
                pattern.validate.is_some(),
                matches!(
                    pattern.id.as_str(),
                    "generic-token"
                        | "generic-api-key"
                        | "generic-password"
                        | "generic-secret"
                        | "generic-bearer-token"
                        | "generic-secret-key-assignment"
                ),
                "{}",
                pattern.id
            );
        }
    }

    #[test]
    fn metadata_matches_the_catalog() {
        let expect = [
            (
                "generic-token",
                SecretPatternClass::GenericSecret,
                Confidence::High,
            ),
            (
                "generic-api-key",
                SecretPatternClass::GenericSecret,
                Confidence::High,
            ),
            (
                "generic-password",
                SecretPatternClass::Credential,
                Confidence::High,
            ),
            (
                "generic-secret",
                SecretPatternClass::GenericSecret,
                Confidence::High,
            ),
            (
                "generic-authorization",
                SecretPatternClass::Credential,
                Confidence::Medium,
            ),
            (
                "generic-bearer-token",
                SecretPatternClass::Credential,
                Confidence::High,
            ),
            (
                "generic-basic-auth-header",
                SecretPatternClass::Credential,
                Confidence::High,
            ),
            (
                "generic-secret-key-assignment",
                SecretPatternClass::GenericSecret,
                Confidence::High,
            ),
            (
                "generic-compound-secret-keyword",
                SecretPatternClass::GenericSecret,
                Confidence::Medium,
            ),
        ];
        for (id, class, confidence) in expect {
            let pattern = find(&PATTERNS, id);
            assert_eq!(pattern.class, class, "{id}");
            assert_eq!(pattern.confidence, confidence, "{id}");
        }
    }

    #[test]
    fn generic_token_matches_a_bare_token_assignment() {
        assert!(test_pattern("generic-token", "token=sk-12345"));
    }

    #[test]
    fn generic_api_key_matches_api_key_assignments() {
        assert!(test_pattern("generic-api-key", "api_key=prod-key-12345"));
        assert!(test_pattern("generic-api-key", "api-key: secret-key"));
    }

    #[test]
    fn generic_password_matches_a_password_assignment() {
        assert!(test_pattern("generic-password", "password=myPassword123"));
    }

    #[test]
    fn generic_secret_matches_a_secret_assignment() {
        assert!(test_pattern("generic-secret", "secret=my-secret-value"));
    }

    #[test]
    fn generic_authorization_matches_authorization_and_auth_fields() {
        assert!(test_pattern(
            "generic-authorization",
            "authorization=Bearer-xyz-token"
        ));
        assert!(test_pattern("generic-authorization", "auth: some-value"));
    }

    #[test]
    fn generic_bearer_token_matches_a_bare_bearer_token() {
        assert!(test_pattern(
            "generic-bearer-token",
            "Authorization failed: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9"
        ));
    }

    #[test]
    fn generic_basic_auth_header_matches_a_basic_header() {
        assert!(test_pattern(
            "generic-basic-auth-header",
            "Authorization: Basic dXNlcjpwYXNz"
        ));
    }

    #[test]
    fn generic_compound_matches_compound_field_names() {
        assert!(test_pattern(
            "generic-compound-secret-keyword",
            r#"client_secret: "abc123xyz""#
        ));
        assert!(test_pattern(
            "generic-compound-secret-keyword",
            r#"secret_key: "abc123xyz""#
        ));
    }

    fn secret_key_assignments(content: &str) -> Vec<&str> {
        let pattern = find(&PATTERNS, "generic-secret-key-assignment");
        matched_texts(pattern, content)
            .into_iter()
            .filter(|matched| validates(pattern, matched))
            .collect()
    }

    #[test]
    fn high_signal_key_and_credential_assignments_are_detected() {
        for (content, expected) in [
            (
                r#"private_key: "abcd1234efgh5678""#,
                r#"private_key: "abcd1234efgh5678""#,
            ),
            ("signing_key=abcd1234efgh", "signing_key=abcd1234efgh"),
            ("access_key=abcd1234efgh", "access_key=abcd1234efgh"),
            ("credential=abcd1234efgh", "credential=abcd1234efgh"),
            ("credentials := abcd1234efgh", "credentials := abcd1234efgh"),
            ("credential: 'abcd1234efgh'", "credential: 'abcd1234efgh'"),
            (
                r#"{"credentials": "abcd1234efgh"}"#,
                r#"credentials": "abcd1234efgh""#,
            ),
            ("SECRET_KEY=abcd1234efgh", "SECRET_KEY=abcd1234efgh"),
            ("secret-key: abcd1234efgh", "secret-key: abcd1234efgh"),
            ("privateKey: 'abcd1234efgh'", "privateKey: 'abcd1234efgh'"),
            ("encryption_key=abcd1234efgh", "encryption_key=abcd1234efgh"),
            ("master_key=abcd1234efgh", "master_key=abcd1234efgh"),
            (
                "AWS_SECRET_ACCESS_KEY=abcd1234efgh",
                "ACCESS_KEY=abcd1234efgh",
            ),
            (
                r#"access_key = "config.value""#,
                r#"access_key = "config.value""#,
            ),
        ] {
            assert_eq!(secret_key_assignments(content), [expected], "{content}");
        }
    }

    #[test]
    fn benign_key_and_credential_assignments_are_not_high_signal() {
        for content in [
            // Too short: left to the medium compound pattern.
            r#"<button accesskey="s">"#,
            "credentials: 'include'",
            "private_key=abc123",
            // A Fetch API mode, placeholders and code.
            "credentials: 'same-origin'",
            "private_key=<your-private-key>",
            "signing_key=${SIGNING_KEY}",
            "secret_key: changeme",
            "access_key=xxxxxxxxxxxx",
            r#"private_key = os.environ.get("PRIVATE_KEY")"#,
            "access_key = config.access_key",
            "secret_key=self.secret_key",
            r#"access_key = settings["k"]"#,
            // Prose: a plain word, or `credentials:` with an unquoted value.
            "Failed to load credentials: Permission denied",
            "Invalid credentials: username or password incorrect",
            "credential: abcd1234efgh",
            "signing_key = Unavailable",
            // Not an assignment of one of the high-signal names.
            "access_key_id=abcd1234efgh",
            "public_key=abcd1234efgh",
            "credentials_file=/etc/app/credentials.json",
            "the private key is stored elsewhere",
        ] {
            assert!(secret_key_assignments(content).is_empty(), "{content}");
        }
    }

    #[test]
    fn dotted_identifier_paths_are_recognised() {
        for yes in ["config.access_key", "self.secret_key", "a.b.c", "_x.y1"] {
            assert!(is_dotted_identifier_path(yes), "{yes}");
        }
        for no in ["abcd1234", "a.", ".a", "a..b", "1a.b", "a.b-c", "a.b/c"] {
            assert!(!is_dotted_identifier_path(no), "{no}");
        }
    }

    #[test]
    fn assignment_value_unquotes_and_skips_the_separator() {
        for (matched, value) in [
            ("password=hunter2", "hunter2"),
            ("password = hunter2", "hunter2"),
            (r#"password: "two words""#, "two words"),
            (r#"password': 'x'"#, "x"),
            ("password => abc", "abc"),
            ("password:=abc", "abc"),
            ("password==abc", "abc"),
            (r#"password="""#, ""),
            (r#"password: "unterminated"#, r#""unterminated"#),
            ("password=:x", ":x"),
        ] {
            assert_eq!(assignment_value(matched), value, "{matched}");
        }
    }

    #[test]
    fn placeholder_rule_is_whole_value_only() {
        for yes in [
            "***",
            "********",
            "xxx",
            "XXXXXXXX",
            "<token>",
            "[PASSWORD]",
            "...",
            ".....",
            "${API_KEY}",
            "${_x1}",
            "{{ secret }}",
            "{{ .Values.password }}",
            "{{ vault.token | trim }}",
            "changeme",
            "ChangeMe",
            "change-me",
            "change_me",
            "placeholder",
            "your-api-key-here",
            "YOUR_PASSWORD_HERE",
        ] {
            assert!(is_generic_placeholder(yes), "{yes}");
        }
        for no in [
            "",
            "hunter2",
            "**",
            "xx",
            "..",
            "***abc12345",
            "xxxSecret1",
            "<a>bcdefgh",
            "changeme1",
            "${}",
            "${1A}",
            "${A B}",
            "$HOME",
            "{{}}",
            "{{hunter2!x}}",
            "{{ a b }}",
            "{{a|}}",
            "your-here",
            "your-keyhere",
            "mychangeme",
            "abc...",
            "<a><b>",
        ] {
            assert!(!is_generic_placeholder(no), "{no}");
        }
    }

    fn password_matches(content: &str) -> Vec<&str> {
        matched_texts(find(&PATTERNS, "generic-password"), content)
    }

    #[test]
    fn password_synonyms_are_detected() {
        for (content, expected) in [
            (
                "Driver={SQL Server};Server=db;UID=svc;PWD=hunter2hunter2;",
                "PWD=hunter2hunter2;",
            ),
            ("passwd=hunter2hunter2", "passwd=hunter2hunter2"),
            ("pwd=hunter2hunter2", "pwd=hunter2hunter2"),
            ("DB_PASSWD=hunter2hunter2", "PASSWD=hunter2hunter2"),
            (
                "passphrase: correct-horse-battery",
                "passphrase: correct-horse-battery",
            ),
            (
                r#"{"Passphrase": "correct horse"}"#,
                r#"Passphrase": "correct horse""#,
            ),
        ] {
            assert_eq!(password_matches(content), [expected], "{content}");
        }
    }

    #[test]
    fn short_password_keywords_are_detected() {
        for (content, expected) in [
            ("pass=hunter2hunter2", "pass=hunter2hunter2"),
            ("PASS: hunter2", "PASS: hunter2"),
            ("pw=hunter2", "pw=hunter2"),
            ("user=a pw: 'hunter2'", "pw: 'hunter2'"),
            ("passcode=482913", "passcode=482913"),
            ("door_passcode: 1234", "passcode: 1234"),
        ] {
            assert_eq!(password_matches(content), [expected], "{content}");
        }
        for content in [
            "bypass=true",
            "compass: north",
            "passing = yes",
            "pwm=42",
            "rpw=1",
            "pass_through=on",
        ] {
            assert!(password_matches(content).is_empty(), "{content}");
        }
    }

    #[test]
    fn bracketed_values_are_placeholders_only_when_they_read_as_words() {
        let pattern = find(&PATTERNS, "generic-password");
        let reported = |content: &str| {
            matched_texts(pattern, content)
                .into_iter()
                .any(|matched| validates(pattern, matched))
        };
        for secret in [
            "password=[realSecret]",
            "password=<hunter2>",
            "password=[s3cr3t-pass]",
            "token=<AbCdEf>",
        ] {
            let pattern_id = if secret.starts_with("token") {
                "generic-token"
            } else {
                "generic-password"
            };
            let p = find(&PATTERNS, pattern_id);
            assert!(
                matched_texts(p, secret)
                    .into_iter()
                    .any(|m| validates(p, m)),
                "{secret}"
            );
        }
        for placeholder in [
            "password=[REDACTED]",
            "password=<your-password>",
            "password=[redacted-value]",
        ] {
            assert!(!reported(placeholder), "{placeholder}");
        }
    }

    #[test]
    fn password_synonyms_do_not_match_prose_or_other_words() {
        for content in [
            "password_policy: strict",
            "pwdump is a tool for auditing hashes",
            "run pwd to print the working directory",
            "the passphrase must be at least eight words",
            "password >= 8 characters",
            "password -> hash -> store",
            "passport: A1234567 is not a password field",
            "passenger = 3",
            "the password reset email was sent",
        ] {
            assert!(password_matches(content).is_empty(), "{content}");
        }
    }

    #[test]
    fn assignment_separators_beyond_colon_and_equals_are_detected() {
        for (content, expected) in [
            (
                r#"{:password => "hunter22x"}"#,
                r#"password => "hunter22x""#,
            ),
            ("'password' => 'hunter22x'", "password' => 'hunter22x'"),
            (r#"password := "hunter22x""#, r#"password := "hunter22x""#),
            (r#"password == "hunter22x""#, r#"password == "hunter22x""#),
            ("password=>hunter22x", "password=>hunter22x"),
            ("password:=hunter22x", "password:=hunter22x"),
            ("password==hunter22x", "password==hunter22x"),
        ] {
            assert_eq!(password_matches(content), [expected], "{content}");
        }
    }

    #[test]
    fn a_quoted_value_runs_to_its_own_closing_quote() {
        for (content, expected) in [
            (
                r#"password: "it's secret123""#,
                r#"password: "it's secret123""#,
            ),
            (
                r#"{"password": "Don't use this 1"}"#,
                r#"password": "Don't use this 1""#,
            ),
            (r#"password: 'say "hi" now'"#, r#"password: 'say "hi" now'"#),
            (
                r#"password: "say \"hi\" now" tail"#,
                r#"password: "say \"hi\" now""#,
            ),
            (
                r#"password="two words" and more"#,
                r#"password="two words""#,
            ),
            (r#"password="""#, r#"password="""#),
        ] {
            assert_eq!(password_matches(content), [expected], "{content}");
        }
    }

    #[test]
    fn an_unterminated_quote_falls_back_to_the_bare_value() {
        assert_eq!(
            password_matches(r#"password: "unterminated value"#),
            [r#"password: "unterminated"#]
        );
    }

    #[test]
    fn value_tails_are_not_truncated() {
        let long = "a".repeat(3000);
        for (id, content) in [
            ("generic-token", format!("token={long}")),
            ("generic-api-key", format!("api_key={long}")),
            ("generic-password", format!("password={long}")),
            ("generic-secret", format!("secret: {long}")),
            ("generic-authorization", format!("authorization={long}")),
            ("generic-bearer-token", format!("Bearer {long}")),
            (
                "generic-basic-auth-header",
                format!("Authorization: Basic {long}"),
            ),
            (
                "generic-secret-key-assignment",
                format!("private_key={long}"),
            ),
            (
                "generic-compound-secret-keyword",
                format!("client_secret={long}"),
            ),
        ] {
            let found = matched_texts(find(&PATTERNS, id), &content);
            assert_eq!(found, [content.as_str()], "{id}");
        }
    }

    #[test]
    fn a_one_mebibyte_value_stays_within_budget() {
        let long = "a".repeat(1_000_000);
        for (id, content) in [
            ("generic-password", format!("password={long}")),
            ("generic-token", format!("token={long}")),
            ("generic-bearer-token", format!("Bearer {long}")),
        ] {
            assert_within_budget(id, || {
                let found = matched_texts(find(&PATTERNS, id), &content);
                assert_eq!(found.len(), 1, "{id}");
                assert_eq!(found[0].len(), content.len(), "{id}");
            });
        }
    }

    #[test]
    fn an_unterminated_quote_over_a_long_run_stays_within_budget() {
        let input = format!("token=\"{}", "a".repeat(200_000));
        assert_within_budget("unterminated quote", || {
            assert!(test_pattern("generic-token", &input));
        });
        let input = "token='a ".repeat(20_000);
        assert_within_budget("repeated opening quotes", || {
            assert!(test_pattern("generic-token", &input));
        });
    }

    /// Fastest of three runs of `body`, so scheduling noise does not inflate a timing.
    fn min_time(mut body: impl FnMut()) -> std::time::Duration {
        (0..3)
            .map(|_| {
                let started = std::time::Instant::now();
                body();
                started.elapsed()
            })
            .min()
            .unwrap_or_default()
    }

    /// Unterminated (or escape-defeated) quotes cost about what plain bare values of the same
    /// length cost. Each adversarial input is timed against a linear baseline of the same size in
    /// the same process, so only the ratio is asserted, never an absolute time: if an open quote
    /// made each search scan to the end of the input, the adversarial run would cost a multiple of
    /// the input length more and fail the bound.
    #[test]
    fn unterminated_quotes_cost_about_as_much_as_bare_values() {
        const BYTES: usize = 256 * 1024;
        /// Allowed adversarial/baseline cost ratio; linear behaviour stays near 1.
        const RATIO: u32 = 8;
        /// Floor for the baseline, so a very fast baseline cannot make the bound meaningless.
        const FLOOR: std::time::Duration = std::time::Duration::from_millis(5);
        let fill = |unit: &str| unit.repeat(BYTES / unit.len());
        let baseline = fill("token=abc ");
        let pattern = find(&PATTERNS, "generic-token");
        let adversarial = [
            // One open double quote, then many single-quoted assignments.
            format!("token=\"x {}", fill("token='y ")),
            // Escaped quotes never close the value.
            format!("token=\"{}", fill("a\\\" ")),
            // Many open quotes of both kinds.
            fill("token=\"a token='b "),
            // An open quote ending every line; the next line's quote closes it.
            fill("token=\"\n"),
        ];
        let base = min_time(|| {
            std::hint::black_box(pattern.matcher.find_all(&baseline));
        })
        .max(FLOOR);
        for (index, input) in adversarial.iter().enumerate() {
            let cost = min_time(|| {
                std::hint::black_box(pattern.matcher.find_all(input));
            });
            assert!(
                cost <= base * RATIO,
                "input {index}: {cost:?} against a baseline of {base:?}"
            );
        }
    }

    const ADVERSARIAL_LENGTH: usize = 20_000;
    const ADVERSARIAL_WHITESPACE: usize = 200_000;

    #[test]
    fn generic_token_stays_within_budget_on_a_repeated_keyword() {
        let input = "token".repeat(ADVERSARIAL_LENGTH);
        assert_within_budget("generic-token", || {
            test_pattern("generic-token", &input);
        });
    }

    #[test]
    fn generic_api_key_stays_within_budget_on_a_repeated_keyword() {
        let input = "api_key".repeat(ADVERSARIAL_LENGTH);
        assert_within_budget("generic-api-key", || {
            test_pattern("generic-api-key", &input);
        });
    }

    #[test]
    fn keywords_followed_by_unterminated_whitespace_stay_within_budget() {
        for (id, keyword) in [
            ("generic-password", "password"),
            ("generic-secret", "secret"),
            ("generic-authorization", "authorization"),
            ("generic-bearer-token", "Bearer"),
            ("generic-basic-auth-header", "authorization"),
            ("generic-secret-key-assignment", "private_key"),
            ("generic-compound-secret-keyword", "secret_key"),
        ] {
            let input = format!("{keyword}{}", " ".repeat(ADVERSARIAL_WHITESPACE));
            assert_within_budget(id, || {
                assert!(!test_pattern(id, &input), "{id}");
            });
        }
    }

    /// Byte-for-byte bare-keyword redaction regexes, used only to show which forms
    /// they miss and this catalog catches.
    fn bare_keyword_patterns() -> Vec<Regex> {
        [
            r#"(?i)token\s*["']?\s*[:=]\s*(?:['"]([^'"]*)['"]|(\S+))"#,
            r#"(?i)api[_-]?key\s*["']?\s*[:=]\s*(?:['"]([^'"]*)['"]|(\S+))"#,
            r#"(?i)password\s*["']?\s*[:=]\s*(?:['"]([^'"]*)['"]|(\S+))"#,
            r#"(?i)secret\s*["']?\s*[:=]\s*(?:['"]([^'"]*)['"]|(\S+))"#,
            r#"(?i)(?:authorization|auth)\s*["']?\s*[:=]\s*(?:['"]([^'"]*)['"]|(\S+))"#,
        ]
        .iter()
        .map(|source| Regex::new(source).unwrap())
        .collect()
    }

    fn matches_any_bare_keyword_pattern(content: &str) -> bool {
        bare_keyword_patterns()
            .iter()
            .any(|re| re.is_match(content))
    }

    #[test]
    fn bare_keyword_patterns_miss_a_keyword_prefixed_compound_field() {
        assert!(!matches_any_bare_keyword_pattern(
            r#"secret_key: "abc123xyz""#
        ));
        assert!(!matches_any_bare_keyword_pattern("secret_key=abc123xyz"));
    }

    #[test]
    fn this_catalog_closes_the_compound_field_gap() {
        assert!(matches_any_generic_keyword_pattern(
            r#"secret_key: "abc123xyz""#
        ));
        assert!(matches_any_generic_keyword_pattern("secret_key=abc123xyz"));
        assert!(test_pattern(
            "generic-compound-secret-keyword",
            r#"secret_key: "abc123xyz""#
        ));
    }

    #[test]
    fn keyword_suffixed_compound_names_were_never_a_gap() {
        assert!(matches_any_bare_keyword_pattern(
            r#"client_secret: "abc123xyz""#
        ));
        assert!(matches_any_generic_keyword_pattern(
            r#"client_secret: "abc123xyz""#
        ));
    }

    #[test]
    fn every_bare_keyword_positive_example_still_matches() {
        for example in [
            "Error connecting with token=sk-12345",
            "Error with token: my-secret-token",
            r#"Failed with token="quoted-secret""#,
            "API error: api_key=prod-key-12345",
            "Request failed with api-key: secret-key",
            "Database connection failed with password=myPassword123",
            "Authorization failed: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
            "Config error: secret=my-secret-value",
            "Auth failed: authorization=Bearer-xyz-token",
            "Auth failed: Authorization: Basic dXNlcjpwYXNz",
            "Failed: token=secret1 api_key=secret2 password=secret3",
            "Error with TOKEN=secret-value",
            r#"Upstream 400: {"error":"invalid_request","password":"hunter2"}"#,
            r#"Error: password="my secret password" and api_key="secret with spaces""#,
        ] {
            assert!(matches_any_generic_keyword_pattern(example), "{example}");
        }
    }
}
