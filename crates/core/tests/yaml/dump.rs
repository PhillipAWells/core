//! Test-only value renderer. Never part of the public API and never `Debug`:
//! `Value`'s `Debug` is redacted, so failure output goes through `dump`,
//! which shows scalar content. Do not use it where a secret could be printed.

use pawells_core::yaml::Value;

enum Item<'a> {
    Value(&'a Value),
    Text(&'static str),
}

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 || u32::from(c) == 0x7f => {
                out.push_str(&format!("\\u{:04x}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Renders `value` as deterministic, JSON-like text.
///
/// Integers print plain; finite floats always carry a `.` or an exponent;
/// `.inf`, `-.inf` and `.nan` are `{"$float": "inf"}`, `{"$float": "-inf"}`
/// and `{"$float": "nan"}`; a tagged value is `{"$tag": "<tag>", "$value": v}`;
/// mapping keys are dumped values, in mapping order. Iterative, so deep
/// values do not grow the stack.
pub fn dump(value: &Value) -> String {
    let mut out = String::new();
    let mut stack = vec![Item::Value(value)];
    while let Some(item) = stack.pop() {
        match item {
            Item::Text(text) => out.push_str(text),
            Item::Value(value) => match value {
                Value::Null => out.push_str("null"),
                Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
                Value::Number(n) => {
                    if let Some(i) = n.as_i64() {
                        out.push_str(&i.to_string());
                    } else if let Some(u) = n.as_u64() {
                        out.push_str(&u.to_string());
                    } else if let Some(f) = n.as_f64() {
                        if f.is_nan() {
                            out.push_str("{\"$float\": \"nan\"}");
                        } else if f.is_infinite() {
                            out.push_str(if f > 0.0 {
                                "{\"$float\": \"inf\"}"
                            } else {
                                "{\"$float\": \"-inf\"}"
                            });
                        } else {
                            out.push_str(&format!("{f:?}"));
                        }
                    }
                }
                Value::String(s) => quote(s, &mut out),
                Value::Sequence(items) => {
                    out.push('[');
                    stack.push(Item::Text("]"));
                    for (n, item) in items.iter().enumerate().rev() {
                        stack.push(Item::Value(item));
                        if n > 0 {
                            stack.push(Item::Text(", "));
                        }
                    }
                }
                Value::Mapping(map) => {
                    out.push('{');
                    stack.push(Item::Text("}"));
                    let entries: Vec<_> = map.iter().collect();
                    for (n, (key, val)) in entries.into_iter().enumerate().rev() {
                        stack.push(Item::Value(val));
                        stack.push(Item::Text(": "));
                        stack.push(Item::Value(key));
                        if n > 0 {
                            stack.push(Item::Text(", "));
                        }
                    }
                }
                Value::Tagged(tagged) => {
                    let mut tag = String::from("{\"$tag\": ");
                    quote(tagged.tag().as_str(), &mut tag);
                    tag.push_str(", \"$value\": ");
                    out.push_str(&tag);
                    stack.push(Item::Text("}"));
                    stack.push(Item::Value(tagged.value()));
                }
            },
        }
    }
    out
}
