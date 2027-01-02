//! The yaml-test-suite `test.event` notation: parse and render.
//!
//! One event per line: `+STR`, `-STR`, `+DOC [---]`, `-DOC [...]`,
//! `+MAP [{}] [&anchor] [<tag>]`, `-MAP`, `+SEQ [[]] [&anchor] [<tag>]`,
//! `-SEQ`, `=ALI *name` and `=VAL [&anchor] [<tag>] <style><text>` where the
//! style is one of `:` `'` `"` `|` `>` and the text escapes `\\`, `\n`,
//! `\r`, `\t` and `\b`.

/// The scalar style character of a `=VAL` line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Plain,
    Single,
    Double,
    Literal,
    Folded,
}

impl Style {
    fn from_char(c: char) -> Option<Self> {
        match c {
            ':' => Some(Self::Plain),
            '\'' => Some(Self::Single),
            '"' => Some(Self::Double),
            '|' => Some(Self::Literal),
            '>' => Some(Self::Folded),
            _ => None,
        }
    }

    fn as_char(self) -> char {
        match self {
            Self::Plain => ':',
            Self::Single => '\'',
            Self::Double => '"',
            Self::Literal => '|',
            Self::Folded => '>',
        }
    }
}

/// One event of the test-suite vocabulary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    StreamStart,
    StreamEnd,
    DocStart {
        explicit: bool,
    },
    DocEnd {
        explicit: bool,
    },
    MapStart {
        flow: bool,
        anchor: Option<String>,
        tag: Option<String>,
    },
    MapEnd,
    SeqStart {
        flow: bool,
        anchor: Option<String>,
        tag: Option<String>,
    },
    SeqEnd,
    Scalar {
        anchor: Option<String>,
        tag: Option<String>,
        style: Style,
        text: String,
    },
    Alias {
        name: String,
    },
}

fn unescape(raw: &str) -> Result<String, String> {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('b') => out.push('\u{8}'),
            Some(other) => return Err(format!("unknown escape \\{other}")),
            None => return Err("dangling backslash".to_string()),
        }
    }
    Ok(out)
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            other => out.push(other),
        }
    }
}

type Props<'a> = (Option<String>, Option<String>, &'a str);

/// Splits leading `&anchor` and `<tag>` properties off `rest`.
fn properties(rest: &str) -> Props<'_> {
    let mut anchor = None;
    let mut tag = None;
    let mut rest = rest;
    loop {
        let end = rest.find(' ').unwrap_or(rest.len());
        if anchor.is_none() && rest.starts_with('&') {
            anchor = Some(rest.get(1..end).unwrap_or("").to_string());
        } else if tag.is_none() && rest.starts_with('<') {
            tag = Some(rest.get(..end).unwrap_or("").to_string());
        } else {
            return (anchor, tag, rest);
        }
        rest = rest.get(end..).unwrap_or("").trim_start_matches(' ');
    }
}

type Collection = (bool, Option<String>, Option<String>);

fn collection(rest: &str, flow_marker: &str) -> Result<Collection, String> {
    let (flow, rest) = match rest.strip_prefix(flow_marker) {
        Some(after) => (true, after.trim_start_matches(' ')),
        None => (false, rest),
    };
    let (anchor, tag, tail) = properties(rest);
    if tail.is_empty() {
        Ok((flow, anchor, tag))
    } else {
        Err("trailing text after collection start".to_string())
    }
}

/// Parses one event line (without its line break).
pub fn parse_line(line: &str) -> Result<Event, String> {
    match line {
        "+STR" => return Ok(Event::StreamStart),
        "-STR" => return Ok(Event::StreamEnd),
        "+DOC" => return Ok(Event::DocStart { explicit: false }),
        "+DOC ---" => return Ok(Event::DocStart { explicit: true }),
        "-DOC" => return Ok(Event::DocEnd { explicit: false }),
        "-DOC ..." => return Ok(Event::DocEnd { explicit: true }),
        "-MAP" => return Ok(Event::MapEnd),
        "-SEQ" => return Ok(Event::SeqEnd),
        _ => {}
    }
    if let Some(rest) = line.strip_prefix("+MAP") {
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        let (flow, anchor, tag) = collection(rest, "{}")?;
        return Ok(Event::MapStart { flow, anchor, tag });
    }
    if let Some(rest) = line.strip_prefix("+SEQ") {
        let rest = rest.strip_prefix(' ').unwrap_or(rest);
        let (flow, anchor, tag) = collection(rest, "[]")?;
        return Ok(Event::SeqStart { flow, anchor, tag });
    }
    if let Some(name) = line.strip_prefix("=ALI *") {
        return Ok(Event::Alias {
            name: name.to_string(),
        });
    }
    if let Some(rest) = line.strip_prefix("=VAL ") {
        let (anchor, tag, tail) = properties(rest);
        let mut chars = tail.chars();
        let style = chars
            .next()
            .and_then(Style::from_char)
            .ok_or_else(|| "missing scalar style".to_string())?;
        let text = unescape(chars.as_str())?;
        return Ok(Event::Scalar {
            anchor,
            tag,
            style,
            text,
        });
    }
    Err("unknown event line".to_string())
}

/// Parses a whole `test.event` text; every line must be an event.
pub fn parse_events(text: &str) -> Result<Vec<Event>, String> {
    let body = text.strip_suffix('\n').unwrap_or(text);
    if body.is_empty() {
        return Ok(Vec::new());
    }
    body.split('\n')
        .enumerate()
        .map(|(n, line)| parse_line(line).map_err(|e| format!("line {}: {e}", n + 1)))
        .collect()
}

fn props_suffix(anchor: Option<&String>, tag: Option<&String>, out: &mut String) {
    if let Some(a) = anchor {
        out.push_str(" &");
        out.push_str(a);
    }
    if let Some(t) = tag {
        out.push(' ');
        out.push_str(t);
    }
}

/// Renders one event as its line (no line break).
pub fn render_line(event: &Event) -> String {
    let mut out = String::new();
    match event {
        Event::StreamStart => out.push_str("+STR"),
        Event::StreamEnd => out.push_str("-STR"),
        Event::DocStart { explicit } => {
            out.push_str(if *explicit { "+DOC ---" } else { "+DOC" });
        }
        Event::DocEnd { explicit } => {
            out.push_str(if *explicit { "-DOC ..." } else { "-DOC" });
        }
        Event::MapStart { flow, anchor, tag } => {
            out.push_str("+MAP");
            if *flow {
                out.push_str(" {}");
            }
            props_suffix(anchor.as_ref(), tag.as_ref(), &mut out);
        }
        Event::MapEnd => out.push_str("-MAP"),
        Event::SeqStart { flow, anchor, tag } => {
            out.push_str("+SEQ");
            if *flow {
                out.push_str(" []");
            }
            props_suffix(anchor.as_ref(), tag.as_ref(), &mut out);
        }
        Event::SeqEnd => out.push_str("-SEQ"),
        Event::Scalar {
            anchor,
            tag,
            style,
            text,
        } => {
            out.push_str("=VAL");
            props_suffix(anchor.as_ref(), tag.as_ref(), &mut out);
            out.push(' ');
            out.push(style.as_char());
            escape(text, &mut out);
        }
        Event::Alias { name } => {
            out.push_str("=ALI *");
            out.push_str(name);
        }
    }
    out
}

/// Renders events as a `test.event` text: one line each, every line ended by LF.
pub fn render_events(events: &[Event]) -> String {
    let mut out = String::new();
    for event in events {
        out.push_str(&render_line(event));
        out.push('\n');
    }
    out
}
