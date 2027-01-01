//! Fixed-seed generator of [`Value`]s for the emitter tests, with the parts of
//! `docs/spec-emit.md` a test needs to judge a generated value on its own: the
//! `NaN` normalisation of R343, the written form of a tag of R353 and the
//! counts of the budgets of R355. None of them calls the emitter.

use pawells_core::yaml::{Mapping, Number, Tag, Tagged, Value};

use super::splitmix::Rng;

/// The prefix of the core-schema tags.
pub const CORE_PREFIX: &str = "tag:yaml.org,2002:";

/// The tag names under [`CORE_PREFIX`] that cannot be written (R353).
pub const CORE_NAMES: [&str; 7] = ["str", "int", "float", "bool", "null", "map", "seq"];

/// Pieces that make a string hard to write: typed forms, indicators, comment
/// and key syntax, document markers, quotes and every class of character the
/// quoted styles treat differently.
const FRAGMENTS: &[&str] = &[
    "a",
    "b",
    "key",
    "x y",
    " ",
    "  ",
    "\n",
    "\n\n",
    "\r",
    "\r\n",
    "\t",
    "true",
    "False",
    "NULL",
    "null",
    "~",
    "0",
    "12",
    "-7",
    "+3",
    "0x1F",
    "0o17",
    "1.5",
    "1e3",
    "1:30",
    "2000-01-01",
    ".inf",
    "-.Inf",
    ".NaN",
    "99999999999999999999",
    "yes",
    "No",
    "on",
    "OFF",
    "y",
    "n",
    "=",
    "<<",
    ".",
    "..",
    "...",
    "---",
    "-",
    "?",
    ":",
    ",",
    "[",
    "]",
    "{",
    "}",
    "#",
    "&",
    "*",
    "!",
    "|",
    ">",
    "'",
    "''",
    "\"",
    "%",
    "@",
    "`",
    "\\",
    "\\n",
    "- ",
    ": ",
    " #",
    "? ",
    "|-",
    "|+2",
    ">-",
    "&anchor",
    "*alias",
    "!tag",
    "!!str",
    "%TAG",
    "%YAML 1.2",
    "%41",
    "e+1",
    "[]",
    "{}",
    "$pawells-yaml::tagged",
    "\0",
    "\u{1}",
    "\u{7}",
    "\u{8}",
    "\u{B}",
    "\u{C}",
    "\u{1B}",
    "\u{1F}",
    "\u{7F}",
    "\u{80}",
    "\u{85}",
    "\u{9F}",
    "\u{A0}",
    "\u{2028}",
    "\u{2029}",
    "\u{3000}",
    "\u{FEFF}",
    "\u{FFFD}",
    "\u{FFFE}",
    "\u{FFFF}",
    "\u{E9}",
    "\u{1F600}",
    "\u{10FFFF}",
];

/// Lines of strings that are likely to be written as literal blocks, with a
/// few that rule it out.
const LINES: &[&str] = &[
    "",
    "",
    "a",
    "echo one",
    "  indented",
    "\tafter a tab",
    "in\tside",
    "---",
    "...",
    "--- a",
    "# no comment",
    "k: v",
    "- item",
    "? key",
    ": value",
    "%TAG ! x",
    "'quoted'",
    "\"double\"",
    "\\n",
    "|",
    ">",
    "&a *b !c",
    "[flow], {flow}",
    "<<: *x",
    "true",
    "\u{A0}",
    "\u{3000}x",
    "\u{1F600}",
    "trailing ",
    "trailing\t",
    "   ",
    "cr\r",
];

/// One of `items`.
pub fn pick<'a, T>(rng: &mut Rng, items: &'a [T]) -> &'a T {
    &items[rng.below(items.len())]
}

/// Any `char`, biased towards the ranges that matter to the writer.
pub fn any_char(rng: &mut Rng) -> char {
    loop {
        let (low, len) = *pick(
            rng,
            &[
                (0x0000_u32, 0x80_usize),
                (0x0000, 0x20),
                (0x0020, 0x60),
                (0x0020, 0x60),
                (0x0080, 0x80),
                (0x2000, 0x100),
                (0xD7F0, 0x10),
                (0xE000, 0x10),
                (0xFEF0, 0x110),
                (0x1_0000, 0x10_0000),
            ],
        );
        let offset = u32::try_from(rng.below(len)).unwrap_or(0);
        if let Some(c) = char::from_u32(low + offset) {
            return c;
        }
    }
}

/// A string of lines with up to three leading and four final breaks.
pub fn multiline_string(rng: &mut Rng) -> String {
    let mut text = "\n".repeat(if rng.chance(5) { rng.below(4) } else { 0 });
    let lines: Vec<&str> = (0..=rng.below(5)).map(|_| *pick(rng, LINES)).collect();
    text.push_str(&lines.join("\n"));
    text.push_str(&"\n".repeat(rng.below(5)));
    text
}

/// A string whose one-line form is near the 1024 characters of R352: between
/// 1000 and 1030 characters, of one or of several bytes each, some of which
/// grow when quoted or escaped.
pub fn long_string(rng: &mut Rng) -> String {
    let len = if rng.chance(2) {
        1016 + rng.below(12)
    } else {
        1000 + rng.below(31)
    };
    let filler = *pick(rng, &["a", "\u{E9}", "\u{4E2D}", "\u{1F600}"]);
    let special = *pick(rng, &["", "'", "\"", "\\", "\n", "\u{1}", "\u{FEFF}", " "]);
    let specials = if special.is_empty() { 0 } else { rng.below(4) };
    let mut chars: Vec<&str> = vec![filler; len - specials];
    for _ in 0..specials {
        let at = 1 + rng.below(chars.len() - 1);
        chars.insert(at, special);
    }
    chars.concat()
}

/// A hostile string.
pub fn string(rng: &mut Rng) -> String {
    match rng.below(16) {
        0..=7 => (0..rng.below(5)).map(|_| *pick(rng, FRAGMENTS)).collect(),
        8 | 9 => (0..rng.below(12)).map(|_| any_char(rng)).collect(),
        10..=12 => multiline_string(rng),
        13 => {
            let mut text = multiline_string(rng);
            let mut at = rng.below(text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            text.insert(at, any_char(rng));
            text
        }
        _ => (*pick(rng, FRAGMENTS)).to_owned(),
    }
}

/// A `NaN` that differs from `f64::NAN` in its bits.
pub fn stray_nan(rng: &mut Rng) -> f64 {
    let canonical = f64::NAN.to_bits();
    let bits = match rng.below(3) {
        0 => canonical ^ (1 << 63),
        1 => canonical ^ 1,
        _ => canonical | (1 + (rng.next_u64() >> 14)),
    };
    let x = f64::from_bits(bits);
    if x.is_nan() && bits != canonical {
        x
    } else {
        f64::from_bits(canonical ^ 1)
    }
}

/// A float: a special one, a power of ten around the notation thresholds of
/// R351 or arbitrary bits.
pub fn float(rng: &mut Rng) -> f64 {
    match rng.below(8) {
        0..=2 => *pick(
            rng,
            &[
                0.0,
                -0.0,
                1.0,
                -1.5,
                0.1,
                100.0,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NAN,
                f64::MIN,
                f64::MAX,
                f64::MIN_POSITIVE,
                -f64::MIN_POSITIVE,
                5.0e-324,
                -5.0e-324,
                f64::EPSILON,
                1.0e15,
                1.0e16,
                999_999_999_999_999.9,
                9_007_199_254_740_993.0,
                1.0e-5,
                9.999e-6,
                1.0e-6,
                1.0e21,
                1.0e100,
                -1.0e-100,
            ],
        ),
        3 => stray_nan(rng),
        4 => {
            let exponent = i32::try_from(rng.below(61)).unwrap_or(0) - 30;
            let digits = u32::try_from(rng.below(100_000)).unwrap_or(0);
            f64::from(digits) * 10.0_f64.powi(exponent)
        }
        _ => f64::from_bits(rng.next_u64()),
    }
}

/// An integer or a float.
pub fn number(rng: &mut Rng) -> Number {
    match rng.below(6) {
        0 => Number::from_i64(*pick(rng, &[0, 1, -1, i64::MIN, i64::MAX])),
        1 => Number::from_u64(*pick(
            rng,
            &[u64::MAX, i64::MAX as u64, i64::MAX as u64 + 1],
        )),
        2 => Number::from_i64(rng.next_u64() as i64),
        _ => Number::from_f64(float(rng)),
    }
}

/// A non-empty text of at most `max` hostile pieces.
fn non_empty_text(rng: &mut Rng, max: usize) -> String {
    let mut text: String = (0..1 + rng.below(max))
        .map(|_| {
            if rng.chance(3) {
                any_char(rng).to_string()
            } else {
                (*pick(rng, FRAGMENTS)).to_owned()
            }
        })
        .collect();
    if text.is_empty() {
        text.push('t');
    }
    text
}

/// URI characters and percent escapes, as a verbatim tag holds them.
fn uri_text(rng: &mut Rng) -> String {
    const URI: &[u8] = b"abcxyzABCXYZ0189-#;/?:@&=+$,_.!~*'()[]";
    let mut text = String::new();
    for _ in 0..1 + rng.below(16) {
        if rng.chance(8) {
            text.push_str(pick(rng, &["%00", "%20", "%21", "%41", "%c3%A9", "%FF"]));
        } else {
            text.push(char::from(*pick(rng, URI)));
        }
    }
    text
}

/// A tag that R353 can write: local, `!!` or verbatim.
pub fn writable_tag(rng: &mut Rng) -> String {
    let tag = match rng.below(12) {
        0 => (*pick(
            rng,
            &[
                "!reference",
                "!set",
                "!a b",
                "!x!y",
                "!!str",
                "!<x>",
                "!tag:yaml.org,2002:str",
                "!a:",
                "!#",
                "!?",
                "!%41",
                "!\u{E9}",
                "!{}",
                "!,",
                CORE_PREFIX,
                "tag:yaml.org,2002:binary",
                "tag:yaml.org,2002:merge",
                "tag:yaml.org,2002:str2",
                "tag:yaml.org,2002:Str",
                "tag:yaml.org,2002:str ",
                "tag:yaml.org,2002:%73tr",
                "tag:yaml.org,2002:!str",
                "tag:example.com,2000:a",
                "x:%41",
                "x",
                "%41",
                "[]",
                ",",
            ],
        ))
        .to_owned(),
        1..=4 => format!("!{}", non_empty_text(rng, 4)),
        5 | 6 => format!("{CORE_PREFIX}{}", non_empty_text(rng, 3)),
        7 | 8 => uri_text(rng),
        9 if rng.chance(8) => format!("!{}", long_string(rng)),
        _ => "!t".to_owned(),
    };
    // A generated text can land on one of the unwritable forms.
    if written_tag(&tag).is_some() {
        tag
    } else {
        "!fallback".to_owned()
    }
}

/// A tag that no row of R353 can write.
pub fn unwritable_tag(rng: &mut Rng) -> String {
    if rng.chance(2) {
        return (*pick(
            rng,
            &[
                "",
                "!",
                "tag:yaml.org,2002:str",
                "tag:yaml.org,2002:int",
                "tag:yaml.org,2002:float",
                "tag:yaml.org,2002:bool",
                "tag:yaml.org,2002:null",
                "tag:yaml.org,2002:map",
                "tag:yaml.org,2002:seq",
                "tag:example.com,2000:a b",
                "x%",
                "x%4",
                "x%zz",
                "x%4g",
                "<x>",
                "a\"b",
                " ",
            ],
        ))
        .to_owned();
    }
    let illegal = *pick(
        rng,
        &[
            " ", "{", "}", "<", ">", "\"", "\\", "^", "`", "|", "%", "\n", "\t", "\0", "\u{E9}",
            "\u{FEFF}",
        ],
    );
    let mut tag = format!("x:{}", uri_text(rng));
    tag.push_str(illegal);
    tag
}

/// The written form of `tag` by the table of R353; `None` when it is
/// unsupported.
pub fn written_tag(tag: &str) -> Option<String> {
    fn encoded(suffix: &str) -> String {
        suffix
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-#;/?:@&=+$_.~*'()".contains(&b) {
                    char::from(b).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }
    if tag.is_empty() || tag == "!" {
        return None;
    }
    if let Some(suffix) = tag.strip_prefix('!') {
        return Some(format!("!{}", encoded(suffix)));
    }
    if let Some(name) = tag.strip_prefix(CORE_PREFIX)
        && !name.is_empty()
    {
        return (!CORE_NAMES.contains(&name)).then(|| format!("!!{}", encoded(name)));
    }
    let bytes = tag.as_bytes();
    let legal = bytes.iter().enumerate().all(|(at, &b)| {
        if b == b'%' {
            bytes
                .get(at + 1..at + 3)
                .is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit))
        } else {
            b.is_ascii_alphanumeric() || b"-#;/?:@&=+$,_.!~*'()[]".contains(&b)
        }
    });
    legal.then(|| format!("!<{tag}>"))
}

/// `value` under `tag`.
pub fn tagged(tag: impl Into<String>, value: Value) -> Value {
    Value::from(Tagged::new(Tag::new(tag), value))
}

/// `value` with every `NaN`, at any depth, replaced by `f64::NAN`: the one
/// normalisation of R343. It recurses, so it is for generated values only.
pub fn normalised(value: &Value) -> Value {
    match value {
        Value::Number(n) if n.as_f64().is_some_and(f64::is_nan) => Value::from(f64::NAN),
        Value::Sequence(items) => Value::Sequence(items.iter().map(normalised).collect()),
        Value::Mapping(map) => Value::Mapping(
            map.iter()
                .map(|(key, entry)| (normalised(key), normalised(entry)))
                .collect(),
        ),
        Value::Tagged(t) => tagged(t.tag().as_str(), normalised(t.value())),
        other => other.clone(),
    }
}

/// A mapping of `entries`, in order, without those whose key equals an
/// earlier one after normalisation, so the result is in the domain.
pub fn distinct_mapping(entries: impl IntoIterator<Item = (Value, Value)>) -> Mapping {
    let mut seen = Mapping::new();
    let mut map = Mapping::new();
    for (key, value) in entries {
        if seen.insert(normalised(&key), Value::Null).is_none() {
            map.insert(key, value);
        }
    }
    map
}

/// A scalar that is not tagged.
fn scalar(rng: &mut Rng) -> Value {
    match rng.below(12) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(2)),
        2..=4 => Value::Number(number(rng)),
        _ => Value::String(string(rng)),
    }
}

/// A mapping key: mostly like any node, sometimes a long string.
fn key(rng: &mut Rng, depth: usize) -> Value {
    if rng.chance(40) {
        let text = Value::String(long_string(rng));
        if rng.chance(3) {
            tagged(writable_tag(rng), text)
        } else {
            text
        }
    } else {
        value(rng, depth)
    }
}

/// A value of the emit domain with at most `depth` collection levels.
pub fn value(rng: &mut Rng, depth: usize) -> Value {
    let kind = if depth == 0 { 0 } else { rng.below(10) };
    let node = match kind {
        0..=3 => {
            let node = scalar(rng);
            // Only a string may stand under a tag.
            return match node {
                Value::String(_) if rng.chance(5) => tagged(writable_tag(rng), node),
                other => other,
            };
        }
        4..=6 => Value::Sequence((0..rng.below(5)).map(|_| value(rng, depth - 1)).collect()),
        _ => {
            let entries: Vec<(Value, Value)> = (0..rng.below(5))
                .map(|_| (key(rng, depth - 1), value(rng, depth - 1)))
                .collect();
            Value::Mapping(distinct_mapping(entries))
        }
    };
    if rng.chance(5) {
        tagged(writable_tag(rng), node)
    } else {
        node
    }
}

/// A collection or scalar root with up to five levels.
pub fn document(rng: &mut Rng) -> Value {
    let depth = rng.below(6);
    value(rng, depth)
}

/// `node` at one random position inside `host`, which stays otherwise as it
/// is: `host` itself, an item, a mapping key or value, or any of these below
/// them, inside keys and tagged collections too. The inner value of a tag is
/// never replaced, only what is below it, so `node` brings the only change of
/// kind. Keys that become equal leave one entry, which still holds `node`.
pub fn plant(rng: &mut Rng, host: &Value, node: &Value) -> Value {
    if rng.chance(3) {
        return node.clone();
    }
    match host {
        Value::Tagged(t) if has_children(t.value()) => {
            tagged(t.tag().as_str(), plant_below(rng, t.value(), node))
        }
        other if has_children(other) => plant_below(rng, other, node),
        _ => node.clone(),
    }
}

fn has_children(value: &Value) -> bool {
    match value {
        Value::Sequence(items) => !items.is_empty(),
        Value::Mapping(map) => !map.is_empty(),
        _ => false,
    }
}

/// [`plant`] into one child of the non-empty, untagged collection `host`.
fn plant_below(rng: &mut Rng, host: &Value, node: &Value) -> Value {
    match host {
        Value::Sequence(items) => {
            let mut items = items.clone();
            let at = rng.below(items.len());
            items[at] = plant(rng, &items[at], node);
            Value::Sequence(items)
        }
        Value::Mapping(map) => {
            let at = rng.below(map.len());
            let in_key = rng.chance(2);
            let mut result = Mapping::new();
            // A replaced key that now equals another one holds `node` in both,
            // so `node` stays whichever of the two keys is kept.
            let mut entries: Vec<(Value, Value)> =
                map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            let (old_key, old_value) = entries[at].clone();
            if in_key {
                entries[at] = (plant(rng, &old_key, node), old_value);
            } else {
                entries[at] = (old_key, plant(rng, &old_value, node));
            }
            for (k, v) in entries {
                result.insert(k, v);
            }
            Value::Mapping(result)
        }
        _ => node.clone(),
    }
}

/// What the budgets of R355 count in one document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Scalars and collections, keys included.
    pub nodes: usize,
    /// Collection levels.
    pub depth: usize,
    /// The longest decoded string or written tag, in bytes. The written text
    /// of a null, bool or number is not counted here: see `typed`.
    pub text_bytes: usize,
}

/// Counts `value`, which is in the domain; every null, bool and number found
/// is pushed onto `typed`.
pub fn count(value: &Value, level: usize, counts: &mut Counts, typed: &mut Vec<Value>) {
    let inner = match value {
        Value::Tagged(t) => {
            let form = written_tag(t.tag().as_str()).expect("a writable tag");
            counts.text_bytes = counts.text_bytes.max(form.len());
            t.value()
        }
        other => other,
    };
    counts.nodes += 1;
    match inner {
        Value::String(text) => counts.text_bytes = counts.text_bytes.max(text.len()),
        Value::Sequence(items) => {
            counts.depth = counts.depth.max(level + 1);
            for item in items {
                count(item, level + 1, counts, typed);
            }
        }
        Value::Mapping(map) => {
            counts.depth = counts.depth.max(level + 1);
            for (key, entry) in map.iter() {
                count(key, level + 1, counts, typed);
                count(entry, level + 1, counts, typed);
            }
        }
        other => typed.push(other.clone()),
    }
}
