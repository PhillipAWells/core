//! Composer: tag handles, tag classes and tag coercion.
//!
//! `Handles` expands a tag as written (`!!str`, `!e!x`, `!local`, `!<uri>`)
//! to its resolved text under the `%TAG` directives of one document. The
//! classification and coercion functions decide what a resolved tag means for
//! a scalar or a collection. The rules are in `docs/spec-compose.md`.

use crate::yaml::cst::{NodeKind, NodeRef, ScalarStyle};
use crate::yaml::value::{Number, Value};

use super::resolve::{self, CoreTag, Resolved, Style};

/// The prefix of the core-schema tags (`!!` expands to it by default).
pub(super) const CORE_PREFIX: &str = "tag:yaml.org,2002:";

/// Why a tag as written cannot be resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TagError {
    /// The handle has no `%TAG` directive.
    Undefined,
    /// The tag is malformed.
    Invalid,
}

/// The `%TAG` directives of one document.
///
/// `Debug` shows the count only, never the handles or prefixes.
#[derive(Default)]
pub(super) struct Handles {
    custom: Vec<(String, String)>,
}

impl std::fmt::Debug for Handles {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handles")
            .field("count", &self.custom.len())
            .finish()
    }
}

impl Handles {
    /// Reads the `%TAG` directives of a `Document` node. A later directive for
    /// the same handle replaces an earlier one; `%YAML` and reserved
    /// directives have no effect on resolution.
    pub(super) fn from_document(document: NodeRef<'_>) -> Self {
        let mut custom: Vec<(String, String)> = Vec::new();
        for directive in document
            .child_nodes()
            .filter(|node| node.kind() == NodeKind::Directive)
        {
            let mut words = directive.text().split_ascii_whitespace();
            if words.next() != Some("%TAG") {
                continue;
            }
            let (Some(handle), Some(prefix)) = (words.next(), words.next()) else {
                continue;
            };
            match custom.iter_mut().find(|(known, _)| known == handle) {
                Some(slot) => slot.1 = prefix.to_owned(),
                None => custom.push((handle.to_owned(), prefix.to_owned())),
            }
        }
        Self { custom }
    }

    fn prefix(&self, handle: &str) -> Option<&str> {
        if let Some((_, prefix)) = self.custom.iter().find(|(known, _)| known == handle) {
            return Some(prefix);
        }
        match handle {
            "!" => Some("!"),
            "!!" => Some(CORE_PREFIX),
            _ => None,
        }
    }

    /// Resolves a tag as written to its tag text.
    ///
    /// `!<uri>` is the URI as written; `!` alone stays `!` (the non-specific
    /// tag); `!suffix`, `!!suffix` and `!handle!suffix` are the prefix of the
    /// handle followed by the suffix with its `%XX` escapes decoded.
    ///
    /// # Errors
    ///
    /// [`TagError::Undefined`] for a handle without a directive,
    /// [`TagError::Invalid`] for a malformed verbatim tag.
    pub(super) fn resolve(&self, written: &str) -> Result<String, TagError> {
        if let Some(rest) = written.strip_prefix("!<") {
            let uri = rest.strip_suffix('>').ok_or(TagError::Invalid)?;
            if uri.is_empty() {
                return Err(TagError::Invalid);
            }
            return Ok(uri.to_owned());
        }
        if written == "!" {
            return Ok(String::from("!"));
        }
        let body = written.strip_prefix('!').ok_or(TagError::Invalid)?;
        let (handle, suffix) = match body.find('!') {
            Some(at) => (
                written.get(..at.saturating_add(2)),
                body.get(at.saturating_add(1)..),
            ),
            None => (Some("!"), Some(body)),
        };
        let (Some(handle), Some(suffix)) = (handle, suffix) else {
            return Err(TagError::Invalid);
        };
        let prefix = self.prefix(handle).ok_or(TagError::Undefined)?;
        let mut out = String::from(prefix);
        out.push_str(&percent_decode(suffix));
        Ok(out)
    }
}

/// Decodes `%XX` escapes; text whose decoded bytes are not UTF-8 is kept as
/// written.
fn percent_decode(text: &str) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%'
            && let Some(pair) = bytes.get(i.saturating_add(1)..i.saturating_add(3))
            && let Some(byte) = hex_pair(pair)
        {
            out.push(byte);
            i = i.saturating_add(3);
            continue;
        }
        out.push(b);
        i = i.saturating_add(1);
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

fn hex_pair(pair: &[u8]) -> Option<u8> {
    let (&hi, &lo) = (pair.first()?, pair.get(1)?);
    let hi = char::from(hi).to_digit(16)?;
    let lo = char::from(lo).to_digit(16)?;
    u8::try_from(hi.checked_mul(16)?.checked_add(lo)?).ok()
}

/// A core-schema tag that applies to a collection or coerces a scalar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CoreKind {
    /// `!!str`, `!!int`, `!!float`, `!!bool` or `!!null`.
    Scalar(CoreTag),
    /// `!!map`.
    Map,
    /// `!!seq`.
    Seq,
}

/// What a resolved tag means to the composer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TagClass {
    /// The non-specific tag `!`: scalars are strings, collections as written.
    NonSpecific,
    /// A core tag the composer interprets.
    Core(CoreKind),
    /// Any other tag: the node is kept as `Value::Tagged`.
    Other,
}

/// Classifies a resolved tag.
pub(super) fn classify(tag: &str) -> TagClass {
    if tag == "!" {
        return TagClass::NonSpecific;
    }
    match tag.strip_prefix(CORE_PREFIX) {
        Some("str") => TagClass::Core(CoreKind::Scalar(CoreTag::Str)),
        Some("int") => TagClass::Core(CoreKind::Scalar(CoreTag::Int)),
        Some("float") => TagClass::Core(CoreKind::Scalar(CoreTag::Float)),
        Some("bool") => TagClass::Core(CoreKind::Scalar(CoreTag::Bool)),
        Some("null") => TagClass::Core(CoreKind::Scalar(CoreTag::Null)),
        Some("map") => TagClass::Core(CoreKind::Map),
        Some("seq") => TagClass::Core(CoreKind::Seq),
        _ => TagClass::Other,
    }
}

/// The typed meaning of a scalar.
#[derive(Debug)]
pub(super) enum Typed {
    /// A string: the value is the decoded text.
    Str,
    /// Null, a boolean or a number.
    Value(Value),
}

/// Why a node cannot be typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TypeError {
    /// The tag does not fit the node.
    Mismatch,
    /// An integer literal outside `i64` and `u64`.
    Overflow,
}

const fn style_of(style: ScalarStyle) -> Style {
    match style {
        ScalarStyle::Plain => Style::Plain,
        ScalarStyle::SingleQuoted => Style::SingleQuoted,
        ScalarStyle::DoubleQuoted => Style::DoubleQuoted,
        ScalarStyle::Literal => Style::Literal,
        ScalarStyle::Folded => Style::Folded,
    }
}

fn typed(resolved: Resolved) -> Result<Typed, TypeError> {
    Ok(match resolved {
        Resolved::Null => Typed::Value(Value::Null),
        Resolved::Bool(b) => Typed::Value(Value::Bool(b)),
        Resolved::Int(i) => Typed::Value(Value::Number(Number::from_i64(i))),
        Resolved::UInt(u) => Typed::Value(Value::Number(Number::from_u64(u))),
        Resolved::Float(f) => Typed::Value(Value::Number(Number::from_f64(f))),
        Resolved::Str => Typed::Str,
        Resolved::IntOverflow => return Err(TypeError::Overflow),
    })
}

/// Types a scalar. Returns the typed value and whether the node is kept as
/// `Value::Tagged` (a tag the composer does not interpret).
///
/// # Errors
///
/// [`TypeError::Mismatch`] when an explicit core tag does not fit the text
/// (or is a collection tag), [`TypeError::Overflow`] for an integer literal
/// out of range.
pub(super) fn type_scalar(
    text: &str,
    style: ScalarStyle,
    tag: Option<&str>,
) -> Result<(Typed, bool), TypeError> {
    let style = style_of(style);
    let Some(tag) = tag else {
        return Ok((typed(resolve::resolve(text, style))?, false));
    };
    match classify(tag) {
        TagClass::NonSpecific => Ok((Typed::Str, false)),
        TagClass::Core(CoreKind::Scalar(core)) => {
            let resolved = resolve::coerce(core, text, style).map_err(|_| TypeError::Mismatch)?;
            Ok((typed(resolved)?, false))
        }
        TagClass::Core(CoreKind::Map | CoreKind::Seq) => Err(TypeError::Mismatch),
        TagClass::Other => Ok((Typed::Str, true)),
    }
}

/// Checks the tag of a collection. Returns whether the node is kept as
/// `Value::Tagged`.
///
/// # Errors
///
/// [`TypeError::Mismatch`] when a core tag does not fit the collection.
pub(super) fn check_collection(tag: Option<&str>, is_map: bool) -> Result<bool, TypeError> {
    let Some(tag) = tag else {
        return Ok(false);
    };
    match classify(tag) {
        TagClass::NonSpecific => Ok(false),
        TagClass::Core(CoreKind::Map) if is_map => Ok(false),
        TagClass::Core(CoreKind::Seq) if !is_map => Ok(false),
        TagClass::Core(_) => Err(TypeError::Mismatch),
        TagClass::Other => Ok(true),
    }
}

#[cfg(test)]
mod tests {
    use super::Handles;

    #[test]
    fn debug_omits_prefixes() {
        let handles = Handles {
            custom: vec![("!SENTINEL!".to_owned(), "tag:SENTINEL,".to_owned())],
        };
        let shown = format!("{handles:?}");
        assert!(!shown.contains("SENTINEL"), "{shown}");
    }
}
