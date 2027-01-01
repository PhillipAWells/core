//! Written forms of tags (R353 of `docs/spec-emit.md`).

use crate::yaml::compose::core_tag_prefix;
use crate::yaml::value::Tag;

use super::error::EmitError;

/// The names of the core-schema tags the composer interprets (R196): after the
/// core tag prefix, these cannot be written. The composer's own list is private
/// to it; a test checks this one against the parser.
const CORE_NAMES: [&str; 7] = ["str", "int", "float", "bool", "null", "map", "seq"];

/// The written form chosen for a resolved tag, not yet encoded: its length is
/// known before anything is allocated for it.
#[derive(Clone, Copy)]
pub(super) enum TagForm<'t> {
    /// A local tag; holds the text after its `!`.
    Local(&'t str),
    /// A `!!` tag; holds the text after the core tag prefix.
    Core(&'t str),
    /// A verbatim tag; holds the whole text.
    Verbatim(&'t str),
}

impl<'t> TagForm<'t> {
    /// Chooses the form of `tag` by the table of R353, without allocating.
    /// Only the tag is examined. The caller raises `NestedTag` and
    /// `TaggedScalar` from the inner value without calling this (R355).
    ///
    /// The composer resolves the form, as [`TagForm::write`] appends it, back
    /// to `tag`. The core tag prefix comes from
    /// `crate::yaml::compose::core_tag_prefix`.
    ///
    /// # Errors
    ///
    /// [`EmitError::UnsupportedTag`] when no form of R353 can write `tag`.
    pub(super) fn of(tag: &'t Tag) -> Result<Self, EmitError> {
        let text = tag.as_str();
        if text.is_empty() || text == "!" {
            return Err(EmitError::UnsupportedTag);
        }
        if let Some(suffix) = text.strip_prefix('!') {
            return Ok(Self::Local(suffix));
        }
        // The prefix alone has no `!!` form and falls to the verbatim form.
        if let Some(name) = text.strip_prefix(core_tag_prefix())
            && !name.is_empty()
        {
            if CORE_NAMES.contains(&name) {
                return Err(EmitError::UnsupportedTag);
            }
            return Ok(Self::Core(name));
        }
        if !is_legal_verbatim(text) {
            return Err(EmitError::UnsupportedTag);
        }
        Ok(Self::Verbatim(text))
    }

    /// The bytes [`TagForm::write`] appends, counted without encoding.
    pub(super) fn written_len(self) -> usize {
        match self {
            Self::Local(suffix) => encoded_len(suffix).saturating_add(1),
            Self::Core(name) => encoded_len(name).saturating_add(2),
            // `!<` and `>`.
            Self::Verbatim(text) => text.len().saturating_add(3),
        }
    }

    /// Appends the tag token only, from its first `!` to its end, percent
    /// encoding and the `<` and `>` of the verbatim form included: no space and
    /// no line break. No limit is checked: the caller applies
    /// `max_scalar_bytes` to [`TagForm::written_len`] first.
    pub(super) fn write(self, out: &mut String) {
        match self {
            Self::Local(suffix) => {
                out.push('!');
                push_encoded(out, suffix);
            }
            Self::Core(name) => {
                out.push_str("!!");
                push_encoded(out, name);
            }
            Self::Verbatim(text) => {
                out.push_str("!<");
                out.push_str(text);
                out.push('>');
            }
        }
    }
}

/// An ASCII URI character other than the `%` escape: the set the scanner
/// accepts in a verbatim tag. The scanner's own predicate is private to it; a
/// test checks this one against the parser.
const fn is_uri_byte(byte: u8) -> bool {
    is_tag_byte(byte) || matches!(byte, b'!' | b',' | b'[' | b']')
}

/// A byte the suffix of a local or `!!` tag holds as it is: a URI character
/// except `!` and the flow indicators.
const fn is_tag_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'#'
                | b';'
                | b'/'
                | b'?'
                | b':'
                | b'@'
                | b'&'
                | b'='
                | b'+'
                | b'$'
                | b'_'
                | b'.'
                | b'~'
                | b'*'
                | b'\''
                | b'('
                | b')'
        )
}

/// The bytes [`push_encoded`] appends for `suffix`.
fn encoded_len(suffix: &str) -> usize {
    suffix.bytes().fold(0_usize, |len, byte| {
        len.saturating_add(if is_tag_byte(byte) { 1 } else { 3 })
    })
}

/// Appends `suffix`, writing every byte that is not a tag byte (`%` included)
/// as `%HH`. The composer decodes these escapes (R195).
fn push_encoded(out: &mut String, suffix: &str) {
    for byte in suffix.bytes() {
        if is_tag_byte(byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(hex_digit(byte >> 4));
            out.push(hex_digit(byte & 0x0F));
        }
    }
}

/// The upper-case hexadecimal digit of `nibble`, which is below 16.
const fn hex_digit(nibble: u8) -> char {
    (if nibble < 10 {
        b'0'.saturating_add(nibble)
    } else {
        b'A'.saturating_add(nibble.saturating_sub(10))
    }) as char
}

/// Whether the non-empty `text` can stand between `!<` and `>`: URI characters
/// only, and every `%` followed by two hexadecimal digits. The composer does
/// not decode a verbatim tag.
fn is_legal_verbatim(text: &str) -> bool {
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        let legal = if byte == b'%' {
            let mut hex = || bytes.next().is_some_and(|digit| digit.is_ascii_hexdigit());
            hex() && hex()
        } else {
            is_uri_byte(byte)
        };
        if !legal {
            return false;
        }
    }
    !text.is_empty()
}

#[cfg(test)]
mod tests {
    use super::{CORE_NAMES, core_tag_prefix, is_legal_verbatim, is_tag_byte, is_uri_byte};
    use super::{EmitError, Tag, TagForm};
    use crate::yaml::value::{Mapping, Tagged, Value};
    use crate::yaml::{Options, parse};

    const KEPT: &str = "-#;/?:@&=+$_.~*'()";

    /// The written form of `text`. Every success also checks that the length
    /// counted beforehand is the length written.
    fn written(text: &str) -> Result<String, EmitError> {
        let tag = Tag::new(text);
        let form = TagForm::of(&tag)?;
        let mut out = String::from("before ");
        form.write(&mut out);
        let appended = out
            .strip_prefix("before ")
            .expect("out is only appended to");
        assert_eq!(form.written_len(), appended.len(), "length of {text:?}");
        Ok(appended.to_owned())
    }

    fn tagged(tag: &str, value: Value) -> Value {
        Value::from(Tagged::new(Tag::new(tag), value))
    }

    fn read(text: &str) -> Option<Value> {
        parse(text, &Options::new()).ok()
    }

    /// Parses `form` where the writer can put a tag (R345) and compares each
    /// result with the node tagged `tag`.
    fn assert_reads_back(tag: &str, form: &str) {
        let string = || tagged(tag, Value::from("x"));
        let sequence = || tagged(tag, Value::Sequence(vec![Value::from("x")]));
        let mapping = || {
            let entry = (Value::from("a"), Value::from("x"));
            tagged(tag, Value::Mapping(Mapping::from_iter([entry])))
        };
        let in_mapping =
            |key: Value, value: Value| Value::Mapping(Mapping::from_iter([(key, value)]));
        let k = || Value::from("k");
        let cases = [
            (format!("{form} x\n"), string()),
            (format!("{form} 'x'\n"), string()),
            (format!("{form} |-\n  x\n"), string()),
            (
                format!("{form} []\n"),
                tagged(tag, Value::Sequence(Vec::new())),
            ),
            (
                format!("{form} {{}}\n"),
                tagged(tag, Value::Mapping(Mapping::new())),
            ),
            (format!("{form}\n- x\n"), sequence()),
            (format!("{form}\na: x\n"), mapping()),
            (format!("k: {form} x\n"), in_mapping(k(), string())),
            (format!("k: {form}\n  - x\n"), in_mapping(k(), sequence())),
            (format!("k: {form}\n  a: x\n"), in_mapping(k(), mapping())),
            (format!("- {form} x\n"), Value::Sequence(vec![string()])),
            (
                format!("- {form}\n  a: x\n"),
                Value::Sequence(vec![mapping()]),
            ),
            (format!("{form} x: k\n"), in_mapping(string(), k())),
            (
                format!("? {form}\n  - x\n: k\n"),
                in_mapping(sequence(), k()),
            ),
            (
                format!("? k\n: {form}\n  - x\n"),
                in_mapping(k(), sequence()),
            ),
        ];
        for (text, expected) in cases {
            // `assert!`, so that a failure names the text: `Debug` is redacted.
            assert!(
                read(&text).as_ref() == Some(&expected),
                "{tag:?} in {text:?}"
            );
        }
    }

    #[test]
    fn every_row_has_its_written_form() {
        let table = [
            ("!reference", "!reference"),
            ("!a b", "!a%20b"),
            ("!x!y", "!x%21y"),
            ("!!", "!%21"),
            ("!<a>", "!%3Ca%3E"),
            ("!%", "!%25"),
            ("!%41", "!%2541"),
            ("!%zz", "!%25zz"),
            ("!a,[]{}", "!a%2C%5B%5D%7B%7D"),
            ("!é€", "!%C3%A9%E2%82%AC"),
            ("!\u{0}\t\n\r\u{7f}", "!%00%09%0A%0D%7F"),
            ("!\u{85}\u{FEFF}", "!%C2%85%EF%BB%BF"),
            ("!\u{10FFFF}", "!%F4%8F%BF%BF"),
            ("tag:yaml.org,2002:binary", "!!binary"),
            ("tag:yaml.org,2002:Str", "!!Str"),
            ("tag:yaml.org,2002:str ", "!!str%20"),
            ("tag:yaml.org,2002:!%,", "!!%21%25%2C"),
            ("tag:yaml.org,2002:é", "!!%C3%A9"),
            ("tag:yaml.org,2002:", "!<tag:yaml.org,2002:>"),
            ("tag:example.com,2000:a", "!<tag:example.com,2000:a>"),
            ("a", "!<a>"),
            ("a!b,[c]", "!<a!b,[c]>"),
            ("x:%20%aF", "!<x:%20%aF>"),
            ("tag:yaml.org,2002", "!<tag:yaml.org,2002>"),
        ];
        for (tag, form) in table {
            assert_eq!(written(tag).as_deref(), Ok(form), "{tag:?}");
            assert_reads_back(tag, form);
        }
    }

    #[test]
    fn local_suffix_keeps_exactly_the_listed_characters() {
        for c in '\0'..='\u{ff}' {
            let form = written(&format!("!a{c}")).expect("a local tag");
            let expected = if c.is_ascii_alphanumeric() || KEPT.contains(c) {
                format!("!a{c}")
            } else {
                let mut buffer = [0; 4];
                let escapes: String = c
                    .encode_utf8(&mut buffer)
                    .bytes()
                    .map(|byte| format!("%{byte:02X}"))
                    .collect();
                format!("!a{escapes}")
            };
            assert_eq!(form, expected, "U+{:04X}", u32::from(c));
            assert_reads_back(&format!("!a{c}"), &form);
        }
    }

    #[test]
    fn unwritable_tags_are_unsupported() {
        let mut tags: Vec<String> = ["", "!", "tag:example.com,2000:a b", "a>", "a<", "a b"]
            .map(String::from)
            .to_vec();
        tags.extend(
            [
                "%", "a%", "a%4", "a%g0", "a%0g", "%%41", "é", "a\n", "a{", "a}", "a\"", "a^",
            ]
            .map(String::from),
        );
        tags.extend(CORE_NAMES.map(|name| format!("{}{name}", core_tag_prefix())));
        for tag in &tags {
            assert_eq!(written(tag), Err(EmitError::UnsupportedTag), "{tag:?}");
        }
    }

    #[test]
    fn core_names_match_the_composer() {
        // The core, YAML 1.1 and near-miss names: the composer keeps a tagged
        // string for exactly those that are not in the copy.
        let others = [
            "binary",
            "merge",
            "omap",
            "pairs",
            "set",
            "timestamp",
            "value",
            "yaml",
            "Str",
            "STR",
            "string",
            "integer",
            "boolean",
            "number",
            "nil",
            "none",
            "sequence",
            "mapping",
            "object",
            "array",
            "list",
            "dict",
            "in",
            "st",
            "strr",
        ];
        for name in CORE_NAMES.into_iter().chain(others) {
            let tag = format!("{}{name}", core_tag_prefix());
            let kept = read(&format!("!<{tag}> x\n")) == Some(tagged(&tag, Value::from("x")));
            assert_eq!(kept, !CORE_NAMES.contains(&name), "{name}");
            assert_eq!(written(&tag).is_ok(), kept, "{name}");
        }
        // `!!` expands to the prefix the emitter strips.
        let probe = format!("{}probe", core_tag_prefix());
        assert!(read("!!probe x\n") == Some(tagged(&probe, Value::from("x"))));
    }

    #[test]
    fn byte_sets_match_the_scanner() {
        for c in ('\0'..='\u{2ff}').chain(['\u{2028}', '\u{FEFF}', '\u{FFFD}', '\u{10000}']) {
            let ascii = u8::try_from(c).ok().filter(u8::is_ascii);
            // A lone `%` is an escape, which both sets leave out.
            let verbatim = format!("a{c}b");
            let accepted =
                read(&format!("!<{verbatim}> x\n")) == Some(tagged(&verbatim, Value::from("x")));
            assert_eq!(accepted, ascii.is_some_and(is_uri_byte), "verbatim {c:?}");
            let local = format!("!a{c}b");
            let accepted = read(&format!("{local} x\n")) == Some(tagged(&local, Value::from("x")));
            assert_eq!(accepted, ascii.is_some_and(is_tag_byte), "suffix {c:?}");
        }
    }

    #[test]
    fn percent_rule_matches_the_scanner() {
        let alphabet = ["", "0", "9", "a", "f", "A", "F", "g", "G", "%", " "];
        for first in alphabet {
            for second in alphabet {
                let tag = format!("x%{first}{second}");
                let accepted =
                    read(&format!("!<{tag}> x\n")) == Some(tagged(&tag, Value::from("x")));
                assert_eq!(accepted, is_legal_verbatim(&tag), "{tag:?}");
            }
        }
    }

    /// Exhaustive over every string of up to three hostile characters, alone
    /// and after the prefixes that select the rows of R353.
    #[test]
    fn hostile_tags_are_unsupported_or_read_back() {
        let alphabet = [
            '!', '%', '<', '>', ' ', 'a', '4', ':', ',', '[', '{', '#', 'é', '\n', '\0', '\u{FEFF}',
        ];
        let mut tails = vec![String::new()];
        let mut from = 0;
        for _ in 0..3 {
            let to = tails.len();
            for at in from..to {
                for c in alphabet {
                    let mut next = tails.get(at).cloned().expect("in range");
                    next.push(c);
                    tails.push(next);
                }
            }
            from = to;
        }
        let prefix = core_tag_prefix();
        let core = format!("{prefix}str");
        for head in ["", "!", prefix, core.as_str(), "x:"] {
            for tail in &tails {
                let tag = format!("{head}{tail}");
                match written(&tag) {
                    Ok(form) => {
                        assert!(form.starts_with('!') && form.is_ascii(), "{tag:?}");
                        assert!(!form.contains([' ', '\t', '\n', '\r']), "{tag:?}");
                        assert_reads_back(&tag, &form);
                    }
                    Err(error) => {
                        assert_eq!(error, EmitError::UnsupportedTag, "{tag:?}");
                        // Only the fixed rows and the verbatim row refuse:
                        // local tags and the other `!!` tags are writable.
                        assert!(tag == "!" || !tag.starts_with('!'), "{tag:?}");
                        let name = tag.strip_prefix(prefix).unwrap_or_default();
                        assert!(name.is_empty() || CORE_NAMES.contains(&name), "{tag:?}");
                        if tag != "!" {
                            let verbatim = read(&format!("!<{tag}> x\n"));
                            assert!(verbatim != Some(tagged(&tag, Value::from("x"))), "{tag:?}");
                        }
                    }
                }
            }
        }
    }
}
