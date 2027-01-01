use super::{CanonicalJsonError, MAX_DEPTH, number};

/// A parsed value. Numbers and literals already have their canonical text.
pub(super) enum Value {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Value>),
    /// Members sorted by the UTF-16 code units of their keys, without duplicates.
    Object(Vec<(String, Value)>),
}

pub(super) fn parse(json: &str) -> Result<Value, CanonicalJsonError> {
    let mut parser = Parser { json, position: 0 };
    let value = parser.value(0)?;
    parser.skip_whitespace();
    match parser.peek() {
        None => Ok(value),
        Some(_) => Err(CanonicalJsonError::Syntax),
    }
}

struct Parser<'a> {
    json: &'a str,
    /// A byte offset. It stops only next to ASCII bytes and at whole characters.
    position: usize,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<u8> {
        self.json.as_bytes().get(self.position).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.position += 1;
        Some(byte)
    }

    /// Consumes `byte` if it comes next.
    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        if found {
            self.position += 1;
        }
        found
    }

    fn expect(&mut self, byte: u8) -> Result<(), CanonicalJsonError> {
        if self.eat(byte) {
            Ok(())
        } else {
            Err(CanonicalJsonError::Syntax)
        }
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.position += 1;
        }
    }

    fn since(&self, start: usize) -> Result<&'a str, CanonicalJsonError> {
        self.json
            .get(start..self.position)
            .ok_or(CanonicalJsonError::Syntax)
    }

    /// Parses a value and the whitespace before it, inside `depth` arrays and objects.
    fn value(&mut self, depth: usize) -> Result<Value, CanonicalJsonError> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => self.string().map(Value::String),
            Some(b'-' | b'0'..=b'9') => self.number().map(Value::Number),
            Some(b't') => self.literal("true", Value::Bool(true)),
            Some(b'f') => self.literal("false", Value::Bool(false)),
            Some(b'n') => self.literal("null", Value::Null),
            _ => Err(CanonicalJsonError::Syntax),
        }
    }

    fn literal(&mut self, text: &str, value: Value) -> Result<Value, CanonicalJsonError> {
        for byte in text.bytes() {
            self.expect(byte)?;
        }
        Ok(value)
    }

    fn array(&mut self, depth: usize) -> Result<Value, CanonicalJsonError> {
        self.open(depth)?;
        let mut items = Vec::new();
        if self.eat(b']') {
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.value(depth)?);
            if self.closes(b']')? {
                return Ok(Value::Array(items));
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, CanonicalJsonError> {
        self.open(depth)?;
        let mut members = Vec::new();
        if self.eat(b'}') {
            return Ok(Value::Object(members));
        }
        loop {
            self.skip_whitespace();
            let key = self.string()?;
            self.skip_whitespace();
            self.expect(b':')?;
            members.push((key, self.value(depth)?));
            if self.closes(b'}')? {
                break;
            }
        }
        members.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
        if members
            .windows(2)
            .any(|pair| matches!(pair, [(a, _), (b, _)] if a == b))
        {
            return Err(CanonicalJsonError::DuplicateKey);
        }
        Ok(Value::Object(members))
    }

    /// Consumes an opening bracket and the whitespace after it.
    fn open(&mut self, depth: usize) -> Result<(), CanonicalJsonError> {
        if depth > MAX_DEPTH {
            return Err(CanonicalJsonError::TooDeep);
        }
        self.position += 1;
        self.skip_whitespace();
        Ok(())
    }

    /// Consumes the `,` after an element (`false`) or the closing bracket (`true`).
    fn closes(&mut self, bracket: u8) -> Result<bool, CanonicalJsonError> {
        self.skip_whitespace();
        if self.eat(b',') {
            return Ok(false);
        }
        self.expect(bracket).map(|()| true)
    }

    fn number(&mut self) -> Result<String, CanonicalJsonError> {
        let start = self.position;
        self.eat(b'-');
        if !self.eat(b'0') {
            self.digits()?;
        }
        let mut integer = true;
        if self.eat(b'.') {
            integer = false;
            self.digits()?;
        }
        if self.eat(b'e') || self.eat(b'E') {
            integer = false;
            if !self.eat(b'+') {
                self.eat(b'-');
            }
            self.digits()?;
        }
        // A digit here follows a leading zero. Anything else is refused by the caller.
        if matches!(self.peek(), Some(b'0'..=b'9')) {
            return Err(CanonicalJsonError::Syntax);
        }
        number::canonical(self.since(start)?, integer)
    }

    /// Consumes at least one digit.
    fn digits(&mut self) -> Result<(), CanonicalJsonError> {
        if !matches!(self.next(), Some(b'0'..=b'9')) {
            return Err(CanonicalJsonError::Syntax);
        }
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.position += 1;
        }
        Ok(())
    }

    fn string(&mut self) -> Result<String, CanonicalJsonError> {
        self.expect(b'"')?;
        let mut text = String::new();
        loop {
            let start = self.position;
            while !matches!(self.peek(), None | Some(b'"' | b'\\' | 0..=0x1f)) {
                self.position += 1;
            }
            text.push_str(self.since(start)?);
            match self.next() {
                Some(b'"') => return Ok(text),
                Some(b'\\') => text.push(self.escape()?),
                _ => return Err(CanonicalJsonError::Syntax),
            }
        }
    }

    /// Parses an escape after its backslash.
    fn escape(&mut self) -> Result<char, CanonicalJsonError> {
        Ok(match self.next() {
            Some(byte @ (b'"' | b'\\' | b'/')) => char::from(byte),
            Some(b'b') => '\u{8}',
            Some(b'f') => '\u{c}',
            Some(b'n') => '\n',
            Some(b'r') => '\r',
            Some(b't') => '\t',
            Some(b'u') => return self.unicode_escape(),
            _ => return Err(CanonicalJsonError::Syntax),
        })
    }

    /// Parses a `\u` escape after the `u`, with the second half of a surrogate pair.
    fn unicode_escape(&mut self) -> Result<char, CanonicalJsonError> {
        let first = self.hex4()?;
        let low = if matches!(first, 0xd800..=0xdbff) {
            if !(self.eat(b'\\') && self.eat(b'u')) {
                return Err(CanonicalJsonError::LoneSurrogate);
            }
            Some(self.hex4()?)
        } else {
            None
        };
        char::decode_utf16([first].into_iter().chain(low))
            .next()
            .and_then(Result::ok)
            .ok_or(CanonicalJsonError::LoneSurrogate)
    }

    fn hex4(&mut self) -> Result<u16, CanonicalJsonError> {
        let mut unit = 0;
        for _ in 0..4 {
            let digit = self
                .next()
                .and_then(|byte| char::from(byte).to_digit(16))
                .and_then(|digit| u16::try_from(digit).ok())
                .ok_or(CanonicalJsonError::Syntax)?;
            unit = unit << 4 | digit;
        }
        Ok(unit)
    }
}
