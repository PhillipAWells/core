//! Composer: YAML 1.2.2 core-schema scalar resolution.
//!
//! Pure functions over scalar text. This module depends on nothing else in
//! the crate (it is also compiled directly by `tests/yaml_resolve.rs`), so the
//! scanner, the CST and the value model can change without touching it. The
//! rules are in `docs/spec-resolve.md`.

/// Scalar presentation style, as far as resolution is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    /// Plain (unquoted) scalar.
    Plain,
    /// Single-quoted scalar.
    SingleQuoted,
    /// Double-quoted scalar.
    DoubleQuoted,
    /// Literal block scalar (`|`).
    Literal,
    /// Folded block scalar (`>`).
    Folded,
}

/// The core-schema tags that coerce a scalar (`tag:yaml.org,2002:*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CoreTag {
    /// `!!str`.
    Str,
    /// `!!int`.
    Int,
    /// `!!float`.
    Float,
    /// `!!bool`.
    Bool,
    /// `!!null`.
    Null,
}

/// The typed meaning of a scalar.
///
/// `Debug` is hand-written and redacts every number.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Resolved {
    /// Null.
    Null,
    /// Boolean.
    Bool(bool),
    /// Integer that fits `i64`.
    Int(i64),
    /// Integer above `i64::MAX` that fits `u64`.
    UInt(u64),
    /// Floating point number (including `.inf` and `.nan`).
    Float(f64),
    /// String: the caller keeps the scalar text.
    Str,
    /// Integer literal outside `i64` and `u64`.
    IntOverflow,
}

impl core::fmt::Debug for Resolved {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Null => f.write_str("Null"),
            Self::Bool(_) => f.write_str("Bool(<redacted>)"),
            Self::Int(_) => f.write_str("Int(<redacted>)"),
            Self::UInt(_) => f.write_str("UInt(<redacted>)"),
            Self::Float(_) => f.write_str("Float(<redacted>)"),
            Self::Str => f.write_str("Str"),
            Self::IntOverflow => f.write_str("IntOverflow"),
        }
    }
}

/// An explicit tag whose scalar text does not match the tag's form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TagMismatch;

/// Resolves an untagged scalar by its style: only plain scalars are typed;
/// every other style is a string.
pub(crate) fn resolve(text: &str, style: Style) -> Resolved {
    match style {
        Style::Plain => resolve_plain(text),
        Style::SingleQuoted | Style::DoubleQuoted | Style::Literal | Style::Folded => Resolved::Str,
    }
}

/// Resolves an untagged plain scalar under the core schema.
///
/// Order: null, bool, int, float, otherwise string. An integer literal that
/// fits neither `i64` nor `u64` is [`Resolved::IntOverflow`], never a float.
pub(crate) fn resolve_plain(text: &str) -> Resolved {
    if is_null(text) {
        return Resolved::Null;
    }
    if let Some(b) = parse_bool(text) {
        return Resolved::Bool(b);
    }
    if let Some(r) = parse_int(text) {
        return r;
    }
    if let Some(f) = parse_float(text) {
        return Resolved::Float(f);
    }
    Resolved::Str
}

/// Applies an explicit core-schema tag to scalar text.
///
/// The tag decides, whatever the style (`!!int "12"` is the integer 12), so
/// `_style` is not consulted. `!!str` accepts any text. `!!float` also
/// accepts integer-form decimal text, as the core float pattern covers it.
///
/// # Errors
///
/// [`TagMismatch`] when the text is not of the tag's form. An integer
/// literal out of range is `Ok(Resolved::IntOverflow)`, not a mismatch.
pub(crate) fn coerce(tag: CoreTag, text: &str, _style: Style) -> Result<Resolved, TagMismatch> {
    match tag {
        CoreTag::Str => Ok(Resolved::Str),
        CoreTag::Null => {
            if is_null(text) {
                Ok(Resolved::Null)
            } else {
                Err(TagMismatch)
            }
        }
        CoreTag::Bool => parse_bool(text).map(Resolved::Bool).ok_or(TagMismatch),
        CoreTag::Int => parse_int(text).ok_or(TagMismatch),
        CoreTag::Float => parse_float(text).map(Resolved::Float).ok_or(TagMismatch),
    }
}

fn is_null(text: &str) -> bool {
    matches!(text, "" | "~" | "null" | "Null" | "NULL")
}

fn parse_bool(text: &str) -> Option<bool> {
    match text {
        "true" | "True" | "TRUE" => Some(true),
        "false" | "False" | "FALSE" => Some(false),
        _ => None,
    }
}

/// Matches `[-+]?[0-9]+`, `0o[0-7]+` and `0x[0-9a-fA-F]+`; `None` when the
/// text is not integer-shaped.
fn parse_int(text: &str) -> Option<Resolved> {
    if let Some(digits) = text.strip_prefix("0o") {
        return radix_int(digits, 8);
    }
    if let Some(digits) = text.strip_prefix("0x") {
        return radix_int(digits, 16);
    }
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, text.get(1..)?),
        Some(b'+') => (false, text.get(1..)?),
        _ => (false, text),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let Some(magnitude) = accumulate(digits, 10) else {
        return Some(Resolved::IntOverflow);
    };
    if negative {
        let value = -i128::from(magnitude);
        Some(match i64::try_from(value) {
            Ok(v) => Resolved::Int(v),
            Err(_) => Resolved::IntOverflow,
        })
    } else {
        Some(unsigned(magnitude))
    }
}

fn radix_int(digits: &str, radix: u32) -> Option<Resolved> {
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    Some(match accumulate(digits, radix) {
        Some(v) => unsigned(v),
        None => Resolved::IntOverflow,
    })
}

fn unsigned(value: u64) -> Resolved {
    match i64::try_from(value) {
        Ok(v) => Resolved::Int(v),
        Err(_) => Resolved::UInt(value),
    }
}

/// Accumulates validated digits into a `u64`; `None` on overflow.
fn accumulate(digits: &str, radix: u32) -> Option<u64> {
    let mut acc: u64 = 0;
    for c in digits.chars() {
        let d = u64::from(c.to_digit(radix)?);
        acc = acc.checked_mul(u64::from(radix))?.checked_add(d)?;
    }
    Some(acc)
}

/// Matches the core float pattern, `.inf` and `.nan`; `None` otherwise.
fn parse_float(text: &str) -> Option<f64> {
    match text {
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return Some(f64::INFINITY),
        "-.inf" | "-.Inf" | "-.INF" => return Some(f64::NEG_INFINITY),
        ".nan" | ".NaN" | ".NAN" => return Some(f64::NAN),
        _ => {}
    }
    if !is_float_form(text) {
        return None;
    }
    text.parse::<f64>().ok()
}

/// `[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?`
fn is_float_form(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut i = 0;
    if matches!(bytes.get(i), Some(b'-' | b'+')) {
        i += 1;
    }
    let int_start = i;
    while matches!(bytes.get(i), Some(b) if b.is_ascii_digit()) {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    let mut has_dot = false;
    if bytes.get(i) == Some(&b'.') {
        has_dot = true;
        i += 1;
        let frac_start = i;
        while matches!(bytes.get(i), Some(b) if b.is_ascii_digit()) {
            i += 1;
        }
        frac_digits = i - frac_start;
    }
    // `.5` needs a fraction digit; `5` and `5.` need an integer digit.
    if int_digits == 0 && !(has_dot && frac_digits > 0) {
        return false;
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'-' | b'+')) {
            i += 1;
        }
        let exp_start = i;
        while matches!(bytes.get(i), Some(b) if b.is_ascii_digit()) {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == bytes.len()
}
