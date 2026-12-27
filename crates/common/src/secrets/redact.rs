//! Redaction: string masking, sensitive-key detection and a deep walk over `serde_json::Value`.
//!
//! This module must not depend on `engine`: every function that needs scanning takes it as an
//! injected [`RedactionScan`], which keeps the dependency direction `engine -> redact`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use serde_json::{Map, Value};

use crate::secrets::types::{Confidence, ScanResult, SecretMatch};

/// Replacement for a value whose object key is sensitive.
pub const REDACTED_MARKER: &str = "[REDACTED]";

/// Replacement for a container nested deeper than the traversal limit.
pub const MAX_DEPTH_MARKER: &str = "[REDACTED: max depth exceeded]";

/// Replacement for an entire string longer than `MAX_SCAN_INPUT_LENGTH` (fail closed).
pub const OVERSIZED_INPUT_MARKER: &str = "[REDACTED: oversized input]";

/// Container nesting depth traversed before [`MAX_DEPTH_MARKER`] is substituted. The root container
/// is depth 0, so ten levels are copied and a container found at depth 10 is replaced. Strings and
/// other leaves are always processed regardless of depth.
pub const MAX_REDACTION_DEPTH: usize = 10;

/// Keywords matched as substrings of the key with every separator removed (`api_key`, `apiKey` and
/// `api key` all become `apikey`). They are long or distinctive enough to be safe inside ordinary
/// words; `authoriz(e|ation)` is spelled out because `author` must not match. The `<prefix>key`
/// entries catch a key name written as one all-lowercase or all-uppercase word (`privatekey`,
/// `ACCESSKEY`), which tokenizing cannot split, without matching `monkey` or `keyboard`.
const SUBSTRING_KEYWORDS: [&str; 23] = [
    "password",
    "passwd",
    "passcode",
    "pwd",
    "passphrase",
    "secret",
    "token",
    "apikey",
    "authorize",
    "authorization",
    "credential",
    "socialsecurity",
    "creditcard",
    "cardnumber",
    "cookie",
    "connectionstring",
    "privatekey",
    "privkey",
    "accesskey",
    "signingkey",
    "masterkey",
    "encryptionkey",
    "sessionkey",
];

/// Words that are sensitive only as a whole token of the key (`monkey`, `keyboard`, `spinning`,
/// `pinned`, `className`, `inside` and `signal` are not): short or common enough to occur inside
/// ordinary words (`pass` and `pw` would otherwise match `compass`, `bypass` and `passenger`).
const WHOLE_WORD_KEYWORDS: [&str; 17] = [
    "key",
    "cvv",
    "cvc",
    "pin",
    "auth",
    "jwt",
    "ssn",
    "session",
    "sessionid",
    "sid",
    "bearer",
    "signature",
    "sig",
    "dsn",
    "private",
    "pass",
    "pw",
];

/// Whether `c` is dropped before tokenizing: a combining mark (so `pi\u{301}n` and the `i` plus
/// U+0307 that `İ` lowercases to read as plain letters), a zero-width character or a variation
/// selector (invisible padding).
fn is_ignorable(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
            | 0x200B..=0x200D
            | 0x2060
            | 0xFEFF
            | 0xFE00..=0xFE0F
    )
}

/// Folds a character to the ASCII letter it is commonly confused with, keeping its case: fullwidth
/// ASCII (U+FF01-U+FF5E), long s (U+017F), dotless i (U+0131), and the Cyrillic and Greek letters
/// that look like Latin ones. Anything else is returned unchanged.
///
/// This is a small, hand-picked subset of Unicode NFKC and of the confusables table, not a full
/// implementation; other look-alikes (mathematical alphanumerics, ligatures, rarer scripts) are not
/// folded.
fn fold_confusable(c: char) -> char {
    let code = u32::from(c);
    if (0xFF01..=0xFF5E).contains(&code) {
        return char::from_u32(code - 0xFEE0).unwrap_or(c);
    }
    match c {
        '\u{17F}' => 's',
        '\u{131}' => 'i',
        // Cyrillic lowercase.
        '\u{430}' => 'a',
        '\u{435}' => 'e',
        '\u{43E}' => 'o',
        '\u{440}' => 'p',
        '\u{441}' => 'c',
        '\u{443}' => 'y',
        '\u{445}' => 'x',
        '\u{456}' => 'i',
        '\u{455}' => 's',
        '\u{458}' => 'j',
        '\u{43A}' => 'k',
        '\u{501}' => 'd',
        '\u{51B}' => 'q',
        '\u{51D}' => 'w',
        // Cyrillic uppercase.
        '\u{410}' => 'A',
        '\u{412}' => 'B',
        '\u{415}' => 'E',
        '\u{41A}' => 'K',
        '\u{41C}' => 'M',
        '\u{41D}' => 'H',
        '\u{41E}' => 'O',
        '\u{420}' => 'P',
        '\u{421}' => 'C',
        '\u{422}' => 'T',
        '\u{423}' => 'Y',
        '\u{425}' => 'X',
        '\u{406}' => 'I',
        '\u{405}' => 'S',
        '\u{408}' => 'J',
        // Greek.
        '\u{3BF}' => 'o',
        '\u{3B1}' => 'a',
        '\u{3B9}' => 'i',
        '\u{3BA}' => 'k',
        '\u{3BD}' => 'v',
        '\u{3C1}' => 'p',
        '\u{3C4}' => 't',
        '\u{3C5}' => 'u',
        '\u{3C7}' => 'x',
        '\u{391}' => 'A',
        '\u{392}' => 'B',
        '\u{395}' => 'E',
        '\u{396}' => 'Z',
        '\u{397}' => 'H',
        '\u{399}' => 'I',
        '\u{39A}' => 'K',
        '\u{39C}' => 'M',
        '\u{39D}' => 'N',
        '\u{39F}' => 'O',
        '\u{3A1}' => 'P',
        '\u{3A4}' => 'T',
        '\u{3A5}' => 'Y',
        '\u{3A7}' => 'X',
        _ => c,
    }
}

/// A key normalised for keyword matching: its lowercase tokens concatenated, and each token's byte
/// range in `joined`.
struct NormalizedKey {
    joined: String,
    tokens: Vec<Range<usize>>,
}

impl NormalizedKey {
    fn token_strs(&self) -> impl Iterator<Item = &str> {
        self.tokens
            .iter()
            .filter_map(|range| self.joined.get(range.clone()))
    }
}

/// Splits a key into lowercase tokens at separators (any non-alphanumeric character), at camelCase
/// and PascalCase boundaries (`privateKey`, `cardCVC`, `XMLHttp` give `private`/`key`,
/// `card`/`cvc`, `xml`/`http`) and between letters and digits (`cvv2` gives `cvv`/`2`), after
/// dropping [`is_ignorable`] characters and applying [`fold_confusable`]. Two allocations per key.
fn normalize_key(key: &str) -> NormalizedKey {
    let mut joined = String::with_capacity(key.len());
    let mut tokens = Vec::new();
    let mut token_start: Option<usize> = None;
    let mut previous: Option<char> = None;
    let mut chars = key
        .chars()
        .filter(|&c| !is_ignorable(c))
        .map(fold_confusable)
        .peekable();

    while let Some(c) = chars.next() {
        if !c.is_alphanumeric() {
            if let Some(start) = token_start.take() {
                tokens.push(start..joined.len());
            }
            previous = None;
            continue;
        }

        let next = chars.peek().copied();
        let boundary = previous.is_some_and(|before| {
            before.is_numeric() != c.is_numeric()
                || (before.is_lowercase() && c.is_uppercase())
                || (before.is_uppercase()
                    && c.is_uppercase()
                    && next.is_some_and(char::is_lowercase))
        });
        if boundary && let Some(start) = token_start.take() {
            tokens.push(start..joined.len());
        }
        token_start.get_or_insert(joined.len());
        joined.extend(c.to_lowercase().filter(|&lower| !is_ignorable(lower)));
        previous = Some(c);
    }
    if let Some(start) = token_start {
        tokens.push(start..joined.len());
    }
    NormalizedKey { joined, tokens }
}

/// The lowercase tokens of `key`, as [`normalize_key`] splits them.
#[cfg(test)]
fn key_tokens(key: &str) -> Vec<String> {
    normalize_key(key).token_strs().map(str::to_owned).collect()
}

/// Case-insensitive test for whether an object key names a sensitive value.
///
/// The key is first split into lowercase tokens at separators (`_ - .`, spaces and any other
/// non-alphanumeric character), at camelCase and PascalCase boundaries and between letters and
/// digits, so `privateKey`, `private_key`, `private-key` and `PRIVATE KEY` read the same.
///
/// A key is sensitive when the tokens, joined without separators, contain `password`, `passwd`,
/// `passcode`, `pwd`, `passphrase`, `secret`, `token`, `apikey` (so `api_key`, `api-key`,
/// `apiKey`), `authorize`, `authorization`, `credential`, `socialsecurity`, `creditcard`,
/// `cardnumber`, `cookie` (so `set-cookie`), `connectionstring`, `privatekey`, `privkey`,
/// `accesskey`, `signingkey`, `masterkey`, `encryptionkey` or `sessionkey` (so the one-word
/// `privatekey` and `ACCESSKEY`, which do not split into tokens), or when any single token is one
/// of `key`, `cvv`, `cvc`, `pin`, `auth`, `jwt`, `ssn`, `session`, `sessionid`, `sid`, `bearer`,
/// `signature`, `sig`, `dsn`, `private`, `pass` or `pw`. Whole-token matching keeps `monkey`,
/// `turkey`, `keyboard`, `spinning`, `pinned`, `shipping`, `author`, `inside`, `signal`,
/// `compass`, `bypass`, `passenger` and `className` out; `cvv2`, `cardCvv`, `userPIN`,
/// `accessKey`, `user_pin`, `sessionId` and `db_pass` are in.
///
/// Before tokenizing, combining marks, zero-width characters and variation selectors are dropped
/// and a small set of look-alike characters (fullwidth ASCII, `ſ`, `ı`, Cyrillic and Greek letters
/// shaped like Latin ones) is folded to ASCII, so `pa\u{301}ssword`, `\u{FF50}assword` and a
/// Cyrillic `р` in `рassword` still match. This is not full NFKC or confusable detection.
///
/// Treating any whole-word `key`, `session` or `private` as sensitive is intentional fail-closed
/// breadth: `primary_key`, `sort_key`, `sortKey`, `my_big_key`, `sessionTimeout` and `isPrivate`
/// are redacted too. Do not narrow it.
///
/// ```
/// use pawells_common::secrets::is_sensitive_key_name;
///
/// assert!(is_sensitive_key_name("client_secret"));
/// assert!(is_sensitive_key_name("apiKey"));
/// assert!(is_sensitive_key_name("privateKey"));
/// assert!(is_sensitive_key_name("privatekey"));
/// assert!(!is_sensitive_key_name("monkey"));
/// assert!(!is_sensitive_key_name("username"));
/// ```
#[must_use]
pub fn is_sensitive_key_name(key: &str) -> bool {
    let normalized = normalize_key(key);
    normalized
        .token_strs()
        .any(|token| WHOLE_WORD_KEYWORDS.contains(&token))
        || SUBSTRING_KEYWORDS
            .iter()
            .any(|keyword| normalized.joined.contains(keyword))
}

/// One span a redaction replaces: its byte range, the confidence of the detection and the text
/// that replaces it.
pub(crate) struct RedactionSpan<'p> {
    pub(crate) location: Range<usize>,
    pub(crate) confidence: Confidence,
    pub(crate) placeholder: Cow<'p, str>,
}

/// What a [`RedactionScan`] found in one text.
pub(crate) enum RedactionSpans<'p> {
    /// The text exceeds the scan limit and was not scanned; it is replaced wholesale.
    Oversized,
    /// The spans to replace, sorted by ascending start.
    Found(Vec<RedactionSpan<'p>>),
}

/// The scan a redaction runs on every text it visits (a string, a key, a number's JSON text).
///
/// The engine implements it with a scanner prepared once per call; any `Fn(&str) -> ScanResult`
/// also implements it, with the default `[REDACTED_<PATTERN_ID>]` placeholder per match.
pub(crate) trait RedactionScan {
    /// The spans of `text` to replace.
    fn spans(&self, text: &str) -> RedactionSpans<'_>;
}

impl<F: Fn(&str) -> ScanResult> RedactionScan for F {
    fn spans(&self, text: &str) -> RedactionSpans<'_> {
        let scan = self(text);
        if scan.oversized {
            return RedactionSpans::Oversized;
        }
        RedactionSpans::Found(
            scan.matches
                .iter()
                .map(|found| RedactionSpan {
                    location: found.location.clone(),
                    confidence: found.confidence,
                    placeholder: Cow::Owned(default_placeholder(found)),
                })
                .collect(),
        )
    }
}

/// Scans `content` with `scan` and redacts every span, or returns [`OVERSIZED_INPUT_MARKER`] when
/// the scan reports the input as oversized. Nothing is truncated.
pub(crate) fn redact_with(content: &str, scan: &dyn RedactionScan) -> String {
    match scan.spans(content) {
        RedactionSpans::Oversized => OVERSIZED_INPUT_MARKER.to_owned(),
        RedactionSpans::Found(spans) => splice(
            content,
            &spans,
            |span| span.location.clone(),
            |span| Cow::Borrowed(span.placeholder.as_ref()),
        ),
    }
}

/// Default placeholder: `[REDACTED_<PATTERN_ID>]` with the id upper-cased and `-` turned into `_`
/// (`openai-key` gives `[REDACTED_OPENAI_KEY]`).
pub(crate) fn placeholder_for(pattern_id: &str) -> String {
    format!("[REDACTED_{}]", pattern_id.to_uppercase().replace('-', "_"))
}

fn default_placeholder(found: &SecretMatch) -> String {
    placeholder_for(&found.pattern_id)
}

/// Replaces each match span of `content` with the default placeholder.
///
/// Pure: does not scan. Offsets refer to the original `content`. Spans that overlap are covered by
/// the placeholder of the earliest-starting one, so no part of any span stays visible; a span that is
/// out of range or does not fall on character boundaries is skipped rather than causing a panic.
/// Test-only: the engine redacts through [`redact_with`].
#[cfg(test)]
pub(crate) fn apply_redaction(content: &str, matches: &[SecretMatch]) -> String {
    apply_redaction_with(content, matches, &default_placeholder)
}

/// Like [`apply_redaction`] with a custom replacement per match. `placeholder` is called only for
/// the matches written to the output, in ascending order of `location.start`.
#[cfg(test)]
pub(crate) fn apply_redaction_with(
    content: &str,
    matches: &[SecretMatch],
    placeholder: &dyn Fn(&SecretMatch) -> String,
) -> String {
    splice(
        content,
        matches,
        |found| found.location.clone(),
        |found| Cow::Owned(placeholder(found)),
    )
}

/// Replaces the `location` of each item with its `replacement`, visiting the items in ascending
/// order of span start; `replacement` is called only for an item written to the output. Among items with the same start the later one in `items` is taken first, so its
/// replacement is the one written. A span overlapping an earlier written one extends that
/// replacement over the union; an out-of-range or reversed span, or one off a character boundary,
/// is skipped.
fn splice<'i, T>(
    content: &str,
    items: &'i [T],
    location: impl Fn(&T) -> Range<usize>,
    replacement: impl Fn(&'i T) -> Cow<'i, str>,
) -> String {
    if items.is_empty() {
        return content.to_owned();
    }

    // A stable ascending sort of the reversed list: equal starts keep reverse input order.
    let mut ordered: Vec<&'i T> = items.iter().rev().collect();
    ordered.sort_by_key(|item| location(item).start);

    let mut output = String::with_capacity(content.len());
    let mut cursor = 0;
    for item in ordered {
        let Range { start, end } = location(item);
        if end < start {
            continue;
        }
        if start < cursor {
            // Overlaps the previous replacement: extend that replacement over the union.
            if end > cursor && content.is_char_boundary(end) {
                cursor = end;
            }
            continue;
        }
        let (Some(before), Some(_)) = (content.get(cursor..start), content.get(start..end)) else {
            continue;
        };
        output.push_str(before);
        output.push_str(&replacement(item));
        cursor = end;
    }
    output.push_str(content.get(cursor..).unwrap_or_default());
    output
}

/// Recursive redaction walk returning a deep copy of `value`; the input is never mutated.
///
/// - Object entries whose key satisfies [`is_sensitive_key_name`] have their whole value replaced by
///   [`REDACTED_MARKER`].
/// - String leaves are scanned with `scan` and redacted; oversized strings become
///   [`OVERSIZED_INPUT_MARKER`].
/// - Object keys are redacted with the same scan (an oversized key becomes
///   [`OVERSIZED_INPUT_MARKER`]). Two keys that redact to the same string both survive: the later
///   one gets `#2`, `#3`, ... appended (the first free number). Sensitivity is judged on the
///   original key.
/// - Numbers are scanned as their JSON text; a number with a medium- or high-confidence match (a
///   card number such as `4111111111111111`) becomes the redacted string, any other number passes
///   through. Low-confidence matches (a ten-digit number looks like a phone number) do not count,
///   so timestamps and ids stay numbers. Booleans and null pass through.
/// - An array or object found at depth `max_depth` (root = 0) or deeper is replaced by
///   [`MAX_DEPTH_MARKER`].
///
/// Recursion depth is bounded by `max_depth`, so a very large `max_depth` on a very deep value can
/// exhaust the stack.
pub(crate) fn redact_value_deep(
    value: &Value,
    scan: &dyn RedactionScan,
    max_depth: usize,
) -> Value {
    redact_inner(value, scan, max_depth, 0)
}

#[cfg(test)]
thread_local! {
    /// Number of `key#n` candidates probed by [`unique_key`] on this thread, for the cost test.
    static UNIQUE_KEY_PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Returns `key` if `taken` has no such entry, else `key#2`, `key#3`, ... (the first free one), so
/// two keys that redact to the same string both survive and the later one is the numbered entry.
///
/// `next_suffix` remembers, per base key of one object, the first number not yet probed. Entries
/// are only ever added to `taken`, so a number found taken stays taken and probing can resume
/// there: the result is still the first free number, and N colliding keys cost O(N) probes in
/// total instead of O(N^2).
fn unique_key(
    taken: &Map<String, Value>,
    next_suffix: &mut HashMap<String, usize>,
    key: String,
) -> String {
    if !taken.contains_key(&key) {
        return key;
    }
    let number = next_suffix.entry(key.clone()).or_insert(2);
    loop {
        let candidate = format!("{key}#{number}");
        *number += 1;
        #[cfg(test)]
        UNIQUE_KEY_PROBES.with(|probes| probes.set(probes.get() + 1));
        if !taken.contains_key(&candidate) {
            return candidate;
        }
    }
}

/// Redacts a number leaf: scanned as its JSON text, replaced by the redacted text when a match of
/// medium or high confidence is found, otherwise kept as the number.
fn redact_number(value: &Value, scan: &dyn RedactionScan) -> Value {
    let text = value.to_string();
    let spans = match scan.spans(&text) {
        RedactionSpans::Oversized => return Value::String(OVERSIZED_INPUT_MARKER.to_owned()),
        RedactionSpans::Found(spans) => spans,
    };
    let significant: Vec<RedactionSpan<'_>> = spans
        .into_iter()
        .filter(|span| span.confidence >= Confidence::Medium)
        .collect();
    if significant.is_empty() {
        value.clone()
    } else {
        Value::String(splice(
            &text,
            &significant,
            |span| span.location.clone(),
            |span| Cow::Borrowed(span.placeholder.as_ref()),
        ))
    }
}

fn redact_inner(value: &Value, scan: &dyn RedactionScan, max_depth: usize, depth: usize) -> Value {
    match value {
        Value::String(text) => Value::String(redact_with(text, scan)),
        Value::Array(items) => {
            if depth >= max_depth {
                return Value::String(MAX_DEPTH_MARKER.to_owned());
            }
            Value::Array(
                items
                    .iter()
                    .map(|item| redact_inner(item, scan, max_depth, depth + 1))
                    .collect(),
            )
        }
        Value::Object(entries) => {
            if depth >= max_depth {
                return Value::String(MAX_DEPTH_MARKER.to_owned());
            }
            let mut redacted = Map::new();
            let mut next_suffix = HashMap::new();
            for (key, entry) in entries {
                // Sensitivity is judged on the original key; the key is then redacted like a string.
                let redacted_entry = if is_sensitive_key_name(key) {
                    Value::String(REDACTED_MARKER.to_owned())
                } else {
                    redact_inner(entry, scan, max_depth, depth + 1)
                };
                let unique_key = unique_key(&redacted, &mut next_suffix, redact_with(key, scan));
                redacted.insert(unique_key, redacted_entry);
            }
            Value::Object(redacted)
        }
        Value::Number(_) => redact_number(value, scan),
        Value::Null | Value::Bool(_) => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use regex::Regex as TextRegex;
    use serde_json::json;

    use super::*;
    use crate::secrets::types::{Confidence, SecretPatternClass};

    /// A scan-function double recognising `token=<value>` assignments and the literal
    /// `SECRET_VALUE`, enough to exercise the walk independent of the real pattern set.
    fn test_scan_fn(content: &str) -> ScanResult {
        let token = TextRegex::new(r"(?i)token=\S+").unwrap();
        let mut matches: Vec<SecretMatch> = Vec::new();

        for found in token.find_iter(content) {
            matches.push(SecretMatch {
                pattern_id: "test-token-assignment".to_owned(),
                class: SecretPatternClass::GenericSecret,
                description: "Test token assignment".to_owned(),
                confidence: Confidence::High,
                location: found.range(),
                context: "...".to_owned(),
            });
        }
        for (start, literal) in content.match_indices("SECRET_VALUE") {
            matches.push(SecretMatch {
                pattern_id: "test-secret-literal".to_owned(),
                class: SecretPatternClass::GenericSecret,
                description: "Test secret literal".to_owned(),
                confidence: Confidence::Medium,
                location: start..start + literal.len(),
                context: "...".to_owned(),
            });
        }

        ScanResult {
            found: !matches.is_empty(),
            matches,
            oversized: false,
        }
    }

    fn make_match(pattern_id: &str, location: Range<usize>) -> SecretMatch {
        SecretMatch {
            pattern_id: pattern_id.to_owned(),
            class: SecretPatternClass::VendorKey,
            description: pattern_id.to_owned(),
            confidence: Confidence::High,
            location,
            context: "...".to_owned(),
        }
    }

    fn deep(levels: usize) -> Value {
        let mut value = json!({ "value": "bottom" });
        for _ in 0..levels {
            value = json!({ "nested": value });
        }
        value
    }

    #[test]
    fn compound_key_names_are_sensitive() {
        assert!(is_sensitive_key_name("client_secret"));
        for key in ["auth_token", "secret_key", "api_secret"] {
            assert!(is_sensitive_key_name(key), "{key}");
        }
    }

    #[test]
    fn base_keyword_families_are_sensitive() {
        for key in [
            "password",
            "passwd",
            "pwd",
            "secret",
            "token",
            "api_key",
            "apiKey",
            "authorization",
            "credential",
            "ssn",
            "social_security",
            "credit_card",
            "card_number",
            "cvv",
            "cvc",
            "pin",
        ] {
            assert!(is_sensitive_key_name(key), "{key}");
        }
    }

    #[test]
    fn key_matching_is_case_insensitive() {
        assert!(is_sensitive_key_name("PASSWORD"));
        assert!(is_sensitive_key_name("Client_Secret"));
    }

    #[test]
    fn keywords_match_anywhere_in_a_key() {
        assert!(is_sensitive_key_name("userPassword"));
        assert!(is_sensitive_key_name("x-api-key"));
    }

    #[test]
    fn non_sensitive_keys_are_not_matched() {
        for key in ["username", "path", "timestamp", "message", "statusCode"] {
            assert!(!is_sensitive_key_name(key), "{key}");
        }
    }

    #[test]
    fn whole_word_key_is_intentionally_broad() {
        for key in [
            "key",
            "private_key",
            "key_id",
            "primary_key",
            "sort_key",
            "sortKey",
            "my_big_key",
        ] {
            assert!(is_sensitive_key_name(key), "{key}");
        }
    }

    #[test]
    fn pin_is_a_whole_token_in_every_naming_style() {
        for key in ["user-pin", "user_pin", "userPin", "userPIN", "PIN", "pin1"] {
            assert!(is_sensitive_key_name(key), "{key}");
        }
        for key in ["shipping", "spinning", "pinned", "pins", "pinterest"] {
            assert!(!is_sensitive_key_name(key), "{key}");
        }
    }

    #[test]
    fn camel_case_pascal_case_and_other_styles_are_sensitive() {
        for key in [
            "privateKey",
            "PrivateKey",
            "private_key",
            "private-key",
            "private.key",
            "PRIVATE_KEY",
            "PRIVATE KEY",
            "accessKey",
            "ACCESS_KEY_ID",
            "awsAccessKeyId",
            "cardCvv",
            "cardCVC",
            "cvv2",
            "CVV2",
            "cvc",
            "userPin",
            "userPIN",
            "auth",
            "Auth",
            "authToken",
            "x-auth",
            "jwt",
            "idJwt",
            "JWT_SECRET",
            "passphrase",
            "sshPassphrase",
            "clientSecret",
            "refreshToken",
            "APIKey",
            "apiKey",
            "api.key",
            "x-api-key",
            "dbPassword",
            "DB_PASSWD",
            "user.pwd",
            "creditCard",
            "card number",
            "social security number",
            "userSsn",
            "ssn",
            "  token  ",
            " key ",
            "items[0].secret",
            "cl\u{e9}_secret",
            "\u{fc}berToken",
        ] {
            assert!(is_sensitive_key_name(key), "{key:?}");
        }
    }

    #[test]
    fn ordinary_names_are_not_sensitive() {
        for key in [
            "monkey",
            "turkey",
            "donkey",
            "keyboard",
            "keyword",
            "keywords",
            "hotkeys",
            "spinning",
            "pinned",
            "shipping",
            "mapping",
            "author",
            "authorId",
            "authority",
            "oauth",
            "username",
            "userName",
            "className",
            "businessName",
            "lessonsLearned",
            "path",
            "timestamp",
            "message",
            "statusCode",
            "requestId",
            "passenger",
            "passport",
            "compass",
            "cvvv",
            "ssnn",
            "caf\u{e9}",
            "\u{43a}\u{43b}\u{44e}\u{447}",
            "\u{4e2d}\u{6587}",
            "",
            "   ",
            "---",
        ] {
            assert!(!is_sensitive_key_name(key), "{key:?}");
        }
    }

    #[test]
    fn one_word_key_names_and_pass_forms_are_sensitive_in_any_case() {
        for key in [
            "privatekey",
            "accesskey",
            "signingkey",
            "masterkey",
            "encryptionkey",
            "privkey",
            "sessionkey",
            "passcode",
            "pass",
            "pw",
            "db_pass",
            "user_pass",
            "user-pw",
            "aws_accesskey_id",
        ] {
            assert!(is_sensitive_key_name(key), "{key}");
            let upper = key.to_uppercase();
            assert!(is_sensitive_key_name(&upper), "{upper}");
        }
        // camelCase splits into tokens; its all-uppercase form `USERPASS` is one token and stays
        // out, like any other whole-token keyword glued to a word.
        assert!(is_sensitive_key_name("userPass"));
        assert!(is_sensitive_key_name("dbPw"));
    }

    #[test]
    fn words_around_the_one_word_key_and_pass_forms_are_not_sensitive() {
        for key in [
            "monkey",
            "keyboard",
            "compass",
            "bypass",
            "passenger",
            "passport",
            "passive",
            "pwm",
            "spawn",
            "keynote",
            "hockey",
        ] {
            assert!(!is_sensitive_key_name(key), "{key}");
            let upper = key.to_uppercase();
            assert!(!is_sensitive_key_name(&upper), "{upper}");
        }
    }

    #[test]
    fn key_tokens_split_on_separators_case_and_digits() {
        assert_eq!(key_tokens("privateKey"), ["private", "key"]);
        assert_eq!(key_tokens("cardCVC"), ["card", "cvc"]);
        assert_eq!(key_tokens("XMLHttpRequest"), ["xml", "http", "request"]);
        assert_eq!(key_tokens("cvv2"), ["cvv", "2"]);
        assert_eq!(key_tokens("a-b_c.d e"), ["a", "b", "c", "d", "e"]);
        assert_eq!(key_tokens("  "), Vec::<String>::new());
        assert_eq!(key_tokens("\u{dc}berToken"), ["\u{fc}ber", "token"]);
    }

    #[test]
    fn apply_redaction_replaces_a_single_span_with_the_default_placeholder() {
        let matches = [make_match("openai-api-key", 7..13)];
        assert_eq!(
            apply_redaction("key is sk-123", &matches),
            "key is [REDACTED_OPENAI_API_KEY]"
        );
    }

    #[test]
    fn apply_redaction_upper_cases_the_id_and_converts_dashes() {
        let matches = [make_match("aws-akia-access-key", 0..4)];
        assert_eq!(
            apply_redaction("AKIA rest", &matches),
            "[REDACTED_AWS_AKIA_ACCESS_KEY] rest"
        );
    }

    #[test]
    fn apply_redaction_handles_multiple_spans_without_corrupting_offsets() {
        let content = "token=abc and secret=def and token=ghi";
        let matches = [
            make_match("token", 0..9),
            make_match("secret", 14..24),
            make_match("token", 29..38),
        ];
        assert_eq!(
            apply_redaction(content, &matches),
            "[REDACTED_TOKEN] and [REDACTED_SECRET] and [REDACTED_TOKEN]"
        );
    }

    #[test]
    fn apply_redaction_leaves_content_unchanged_without_matches() {
        assert_eq!(
            apply_redaction("nothing sensitive here", &[]),
            "nothing sensitive here"
        );
    }

    #[test]
    fn apply_redaction_with_uses_the_custom_placeholder() {
        let matches = [make_match("openai-api-key", 0..3)];
        assert_eq!(
            apply_redaction_with("key is sk-123", &matches, &|_| "***".to_owned()),
            "*** is sk-123"
        );
    }

    #[test]
    fn apply_redaction_handles_many_unsorted_matches_across_a_long_string() {
        let match_count = 75;
        let mut content = String::new();
        let mut matches = Vec::new();
        for i in 0..match_count {
            let prefix = format!("filler-{i}-");
            let secret = format!("TOKEN_{i}");
            content.push_str(&prefix);
            let start = content.len();
            content.push_str(&secret);
            matches.push(make_match(&format!("match-{i}"), start..content.len()));
        }

        matches.reverse();
        for pair in matches.chunks_mut(2) {
            pair.reverse();
        }

        let expected: String = (0..match_count)
            .map(|i| format!("filler-{i}-[REDACTED_MATCH_{i}]"))
            .collect();
        let redacted = apply_redaction(&content, &matches);
        assert_eq!(redacted, expected);
        assert!(!redacted.contains("TOKEN_"));
    }

    #[test]
    fn apply_redaction_skips_invalid_spans_instead_of_panicking() {
        let matches = [
            make_match("out-of-range", 100..200),
            make_match("inverted", Range { start: 5, end: 2 }),
            make_match("inside-char", 1..2),
        ];
        assert_eq!(apply_redaction("a\u{e9}b", &matches), "a\u{e9}b");
    }

    #[test]
    fn apply_redaction_covers_overlapping_spans_with_the_earliest_placeholder() {
        let content = "0123456789";
        let matches = [make_match("wide", 2..8), make_match("later", 5..10)];
        assert_eq!(apply_redaction(content, &matches), "01[REDACTED_WIDE]");

        let nested = [make_match("outer", 1..9), make_match("inner", 3..5)];
        assert_eq!(apply_redaction(content, &nested), "0[REDACTED_OUTER]9");
    }

    #[test]
    fn apply_redaction_keeps_adjacent_spans_separate() {
        let matches = [make_match("left", 0..4), make_match("right", 4..8)];
        assert_eq!(
            apply_redaction("12345678 tail", &matches),
            "[REDACTED_LEFT][REDACTED_RIGHT] tail"
        );
    }

    #[test]
    fn apply_redaction_does_not_extend_over_an_off_boundary_end() {
        let matches = [make_match("first", 0..2), make_match("bad", 1..3)];
        // 0..2 is the first U+00E9; 1..3 overlaps it but ends inside the second one, so it is ignored.
        assert_eq!(
            apply_redaction("\u{e9}\u{e9}", &matches),
            "[REDACTED_FIRST]\u{e9}"
        );

        let ascii_then_wide = [make_match("first", 0..1), make_match("bad", 0..2)];
        assert_eq!(
            apply_redaction("a\u{e9}", &ascii_then_wide),
            "[REDACTED_FIRST]\u{e9}"
        );
    }

    /// A scan-function double recognising the literal `LEAKME` anywhere in the text.
    fn literal_scan_fn(content: &str) -> ScanResult {
        let matches: Vec<SecretMatch> = content
            .match_indices("LEAKME")
            .map(|(start, literal)| make_match("leak", start..start + literal.len()))
            .collect();
        ScanResult {
            found: !matches.is_empty(),
            matches,
            oversized: false,
        }
    }

    #[test]
    fn object_keys_are_redacted_with_the_same_scan() {
        let result = redact_value_deep(
            &json!({ "first": 1, "a-LEAKME-b": "kept", "last": ["LEAKME", { "x-LEAKME": 2 }] }),
            &literal_scan_fn,
            10,
        );

        let object = result.as_object().unwrap();
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(keys, ["first", "a-[REDACTED_LEAK]-b", "last"]);
        assert_eq!(
            result,
            json!({
                "first": 1,
                "a-[REDACTED_LEAK]-b": "kept",
                "last": ["[REDACTED_LEAK]", { "x-[REDACTED_LEAK]": 2 }]
            })
        );
    }

    #[test]
    fn sensitivity_is_judged_on_the_original_key() {
        // `secretLEAKME` is sensitive by name, so its value is replaced and its key is redacted.
        let result = redact_value_deep(
            &json!({ "secretLEAKME": "value", "plainLEAKME": "value" }),
            &literal_scan_fn,
            10,
        );
        assert_eq!(
            result,
            json!({
                "secret[REDACTED_LEAK]": REDACTED_MARKER,
                "plain[REDACTED_LEAK]": "value"
            })
        );
    }

    #[test]
    fn colliding_redacted_keys_get_numbered_suffixes_in_order() {
        let result = redact_value_deep(
            &json!({ "aLEAKME": 1, "bLEAKME": 2, "LEAKME": 3, "[REDACTED_LEAK]#2": 4 }),
            &literal_scan_fn,
            10,
        );

        let object = result.as_object().unwrap();
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "a[REDACTED_LEAK]",
                "b[REDACTED_LEAK]",
                "[REDACTED_LEAK]",
                "[REDACTED_LEAK]#2"
            ]
        );
        assert_eq!(object["[REDACTED_LEAK]#2"], 4);

        let colliding = redact_value_deep(
            &json!({ "xLEAKME": 1, "x[REDACTED_LEAK]": 2, "x[REDACTED_LEAK]#2": 3 }),
            &literal_scan_fn,
            10,
        );
        let object = colliding.as_object().unwrap();
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "x[REDACTED_LEAK]",
                "x[REDACTED_LEAK]#2",
                "x[REDACTED_LEAK]#2#2"
            ]
        );
        assert_eq!(object["x[REDACTED_LEAK]"], 1);
        assert_eq!(object["x[REDACTED_LEAK]#2"], 2);
        assert_eq!(object["x[REDACTED_LEAK]#2#2"], 3);
    }

    #[test]
    fn oversized_keys_become_the_oversized_marker() {
        let scan_fn = |_: &str| ScanResult {
            found: false,
            matches: vec![],
            oversized: true,
        };
        let result = redact_value_deep(&json!({ "a": 1, "b": 2 }), &scan_fn, 10);
        let object = result.as_object().unwrap();
        let keys: Vec<&str> = object.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [OVERSIZED_INPUT_MARKER, "[REDACTED: oversized input]#2"]
        );
    }

    #[test]
    fn primitives_pass_through() {
        for value in [json!(42), json!(true), json!(null), json!(1.5)] {
            assert_eq!(redact_value_deep(&value, &test_scan_fn, 10), value);
        }
    }

    #[test]
    fn sensitive_top_level_keys_are_redacted() {
        let result = redact_value_deep(
            &json!({ "username": "alice", "password": "hunter2" }),
            &test_scan_fn,
            10,
        );
        assert_eq!(
            result,
            json!({ "username": "alice", "password": REDACTED_MARKER })
        );
    }

    #[test]
    fn sensitive_key_values_are_redacted_regardless_of_shape() {
        let result = redact_value_deep(
            &json!({ "client_secret": "not-a-token-shaped-value", "token": { "a": [1, 2] } }),
            &test_scan_fn,
            10,
        );
        assert_eq!(
            result,
            json!({ "client_secret": REDACTED_MARKER, "token": REDACTED_MARKER })
        );
    }

    #[test]
    fn key_matching_in_objects_is_case_insensitive() {
        let result = redact_value_deep(
            &json!({ "PASSWORD": "hunter2", "Password": "hunter3" }),
            &test_scan_fn,
            10,
        );
        assert_eq!(
            result,
            json!({ "PASSWORD": REDACTED_MARKER, "Password": REDACTED_MARKER })
        );
    }

    #[test]
    fn nested_sensitive_fields_are_redacted_at_any_depth() {
        let input = json!({
            "statusCode": 400,
            "context": { "user": { "name": "alice", "password": "hunter2" } }
        });
        let result = redact_value_deep(&input, &test_scan_fn, 10);
        assert_eq!(result["context"]["user"]["name"], "alice");
        assert_eq!(result["context"]["user"]["password"], REDACTED_MARKER);
        assert_eq!(result["statusCode"], 400);
    }

    #[test]
    fn sensitive_fields_inside_arrays_of_objects_are_redacted() {
        let input = json!({
            "message": [
                { "property": "username" },
                { "property": "apiKey", "apiKey": "sk-leaked" }
            ]
        });
        let result = redact_value_deep(&input, &test_scan_fn, 10);
        assert_eq!(result["message"][0]["property"], "username");
        assert_eq!(result["message"][1]["apiKey"], REDACTED_MARKER);
    }

    #[test]
    fn similar_but_non_sensitive_keys_are_kept() {
        let input = json!({ "path": "/api/users", "timestamp": "2026-01-01" });
        assert_eq!(redact_value_deep(&input, &test_scan_fn, 10), input);
    }

    #[test]
    fn string_leaves_are_scanned_and_redacted() {
        let result =
            redact_value_deep(&json!("Request had token=abc123.def456"), &test_scan_fn, 10);
        let text = result.as_str().unwrap();
        assert!(text.contains("[REDACTED_TEST_TOKEN_ASSIGNMENT]"));
        assert!(!text.contains("abc123.def456"));
    }

    #[test]
    fn clean_strings_are_unchanged() {
        assert_eq!(
            redact_value_deep(&json!("Not Found"), &test_scan_fn, 10),
            json!("Not Found")
        );
    }

    #[test]
    fn several_matches_in_one_string_are_all_redacted() {
        let result = redact_value_deep(
            &json!("first SECRET_VALUE then SECRET_VALUE again"),
            &test_scan_fn,
            10,
        );
        let text = result.as_str().unwrap();
        assert!(!text.contains("SECRET_VALUE"));
        assert_eq!(text.matches("[REDACTED_TEST_SECRET_LITERAL]").count(), 2);
    }

    #[test]
    fn the_input_is_not_mutated() {
        let input = json!({ "password": "hunter2", "nested": { "token": "token=abc" } });
        let copy = input.clone();
        let _ = redact_value_deep(&input, &test_scan_fn, 10);
        assert_eq!(input, copy);
    }

    #[test]
    fn pathologically_deep_input_is_capped() {
        let result = redact_value_deep(&deep(50), &test_scan_fn, MAX_REDACTION_DEPTH);
        assert!(result.is_object());
    }

    #[test]
    fn containers_at_max_depth_are_replaced_with_the_marker() {
        let result = redact_value_deep(
            &deep(MAX_REDACTION_DEPTH + 5),
            &test_scan_fn,
            MAX_REDACTION_DEPTH,
        );

        let mut cursor = &result;
        for _ in 0..MAX_REDACTION_DEPTH {
            cursor = &cursor["nested"];
        }
        assert_eq!(cursor, &json!(MAX_DEPTH_MARKER));
    }

    #[test]
    fn a_custom_max_depth_is_respected() {
        let input = json!({ "a": { "b": { "c": { "value": "deep" } } } });
        let result = redact_value_deep(&input, &test_scan_fn, 1);
        assert_eq!(result["a"], MAX_DEPTH_MARKER);
    }

    #[test]
    fn arrays_of_primitives_are_redacted_without_error() {
        assert_eq!(
            redact_value_deep(&json!(["a", "b", "token=hunter2"]), &test_scan_fn, 10),
            json!(["a", "b", "[REDACTED_TEST_TOKEN_ASSIGNMENT]"])
        );
    }

    #[test]
    fn oversized_strings_become_the_oversized_marker() {
        let scan_fn = |_: &str| ScanResult {
            found: false,
            matches: vec![],
            oversized: true,
        };
        let result = redact_value_deep(&json!({ "text": "x", "list": ["y"] }), &scan_fn, 10);
        let values: Vec<&Value> = result.as_object().unwrap().values().collect();
        assert_eq!(
            values,
            [
                &json!(OVERSIZED_INPUT_MARKER),
                &json!([OVERSIZED_INPUT_MARKER])
            ]
        );
    }

    #[test]
    fn marker_values_are_stable() {
        assert_eq!(REDACTED_MARKER, "[REDACTED]");
        assert_eq!(MAX_DEPTH_MARKER, "[REDACTED: max depth exceeded]");
        assert_eq!(OVERSIZED_INPUT_MARKER, "[REDACTED: oversized input]");
        assert_eq!(MAX_REDACTION_DEPTH, 10);
    }

    #[test]
    fn session_cookie_and_connection_key_names_are_sensitive() {
        for key in [
            "cookie",
            "Cookie",
            "cookies",
            "set-cookie",
            "Set-Cookie",
            "setCookie",
            "session",
            "sessionId",
            "session_id",
            "sessionid",
            "SESSIONID",
            "sid",
            "user_sid",
            "bearer",
            "Bearer",
            "signature",
            "x-hub-signature",
            "sig",
            "url_sig",
            "dsn",
            "SENTRY_DSN",
            "connection_string",
            "connectionString",
            "dbConnectionString",
            "private",
            "isPrivate",
        ] {
            assert!(is_sensitive_key_name(key), "{key}");
        }
    }

    #[test]
    fn words_containing_the_new_whole_word_keywords_are_not_sensitive() {
        for key in [
            "inside",
            "considered",
            "signal",
            "sigma",
            "design",
            "bearing",
            "privacy",
            "obsession",
            "dsnap",
        ] {
            assert!(!is_sensitive_key_name(key), "{key}");
        }
    }

    #[test]
    fn combining_marks_and_confusables_do_not_hide_a_keyword() {
        for key in [
            "pa\u{301}ssword",
            "pi\u{301}n",
            "\u{130}NTERNAL_P\u{130}N",
            "pa\u{17f}\u{17f}word",
            "\u{ff50}\u{ff41}\u{ff53}\u{ff53}\u{ff57}\u{ff4f}\u{ff52}\u{ff44}",
            "\u{440}assword",
            "t\u{43e}ken",
            "\u{41a}EY",
            "s\u{435}cr\u{435}t",
            "api\u{200b}key",
            "\u{3c4}oken",
        ] {
            assert!(is_sensitive_key_name(key), "{key:?}");
        }
    }

    #[test]
    fn key_tokens_drop_combining_marks_and_fold_confusables() {
        assert_eq!(key_tokens("pi\u{301}n"), ["pin"]);
        assert_eq!(key_tokens("\u{130}d"), ["id"]);
        assert_eq!(key_tokens("user\u{41f}IN"), ["user", "\u{43f}in"]);
        assert_eq!(key_tokens("\u{ff2b}ey"), ["key"]);
    }

    /// A scan-function double that matches the whole input with the given confidence, when the
    /// input is all digits (or, with `any`, always).
    fn whole_input_scan_fn(confidence: Confidence, any: bool) -> impl Fn(&str) -> ScanResult {
        move |content: &str| {
            let hit = !content.is_empty() && (any || content.bytes().all(|b| b.is_ascii_digit()));
            let mut found = make_match("leak", 0..content.len());
            found.confidence = confidence;
            ScanResult {
                found: hit,
                matches: if hit { vec![found] } else { Vec::new() },
                oversized: false,
            }
        }
    }

    #[test]
    fn ten_thousand_colliding_keys_cost_linear_probes() {
        let count = 10_000;
        let mut entries = Map::new();
        for i in 0..count {
            entries.insert(format!("k{i}"), json!(i));
        }
        let scan_fn = whole_input_scan_fn(Confidence::High, true);

        UNIQUE_KEY_PROBES.with(|probes| probes.set(0));
        let result = redact_value_deep(&Value::Object(entries), &scan_fn, 10);
        let probes = UNIQUE_KEY_PROBES.with(std::cell::Cell::get);

        let object = result.as_object().unwrap();
        assert_eq!(object.len(), count);
        assert_eq!(object["[REDACTED_LEAK]"], "[REDACTED_LEAK]");
        assert!(object.contains_key(&format!("[REDACTED_LEAK]#{count}")));
        assert!(probes < 2 * count, "{probes} probes");
    }

    #[test]
    fn numbers_with_a_medium_or_high_match_are_redacted() {
        let high = whole_input_scan_fn(Confidence::High, false);
        let medium = whole_input_scan_fn(Confidence::Medium, false);
        let low = whole_input_scan_fn(Confidence::Low, false);

        let value = json!({ "card": 4_111_111_111_111_111_u64, "flag": true, "none": null });
        assert_eq!(
            redact_value_deep(&value, &high, 10)["card"],
            "[REDACTED_LEAK]"
        );
        assert_eq!(
            redact_value_deep(&value, &medium, 10)["card"],
            "[REDACTED_LEAK]"
        );
        assert_eq!(redact_value_deep(&value, &low, 10), value);
        assert_eq!(redact_value_deep(&value, &high, 10)["flag"], true);
        assert_eq!(redact_value_deep(&value, &high, 10)["none"], Value::Null);
    }

    #[test]
    fn spans_sharing_a_start_take_the_later_placeholder_and_placeholders_are_lazy() {
        let matches = [make_match("first", 0..3), make_match("second", 0..5)];
        assert_eq!(apply_redaction("abcdefg", &matches), "[REDACTED_SECOND]fg");
        let calls = std::cell::Cell::new(0);
        let redacted = apply_redaction_with("abcdefg", &matches, &|found| {
            calls.set(calls.get() + 1);
            found.pattern_id.clone()
        });
        assert_eq!(redacted, "secondfg");
        assert_eq!(calls.get(), 1);
    }
}
