//! JSON with object members kept in source order, for byte-stable hook files.

/// JSON value with object members kept in source order. Numbers keep their literal source text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    /// The first member named `key` of an object; `None` for other values.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(members) => members.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

/// Why a JSON document failed to decode, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonDecodeError {
    /// RFC 6901 pointer of the innermost container being read.
    pub pointer: String,
    pub message: String,
}

/// Append one RFC 6901 reference token to `pointer`.
#[must_use]
pub fn pointer_push(pointer: &str, token: &str) -> String {
    format!("{pointer}/{}", token.replace('~', "~0").replace('/', "~1"))
}

/// Decode one JSON document; duplicate object members at any depth are an error whose
/// `pointer` names the object holding the duplicate and whose message names the key.
pub fn decode_json(src: &str) -> Result<JsonValue, JsonDecodeError> {
    let mut decoder = Decoder { src, pos: 0 };
    let value = decoder.value("", 0)?;
    decoder.skip_ws();
    if decoder.pos < src.len() {
        return Err(decoder.error("", "trailing characters after the JSON value"));
    }
    Ok(value)
}

// serde_json's default recursion limit; deeper input fails instead of exhausting the stack.
const MAX_DEPTH: usize = 128;

struct Decoder<'a> {
    src: &'a str,
    pos: usize,
}

impl Decoder<'_> {
    fn error(&self, pointer: &str, message: &str) -> JsonDecodeError {
        let consumed = &self.src[..self.pos.min(self.src.len())];
        let line = consumed.matches('\n').count() + 1;
        let column = consumed
            .rsplit('\n')
            .next()
            .map_or(0, |l| l.chars().count())
            + 1;
        JsonDecodeError {
            pointer: pointer.to_owned(),
            message: format!("{message} at line {line} column {column}"),
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8, pointer: &str) -> Result<(), JsonDecodeError> {
        self.skip_ws();
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(self.error(pointer, &format!("expected `{}`", char::from(byte))))
        }
    }

    fn value(&mut self, pointer: &str, depth: usize) -> Result<JsonValue, JsonDecodeError> {
        if depth > MAX_DEPTH {
            return Err(self.error(pointer, "JSON nesting is too deep"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(pointer, depth),
            Some(b'[') => self.array(pointer, depth),
            Some(b'"') => self.string(pointer).map(JsonValue::String),
            Some(b'-' | b'0'..=b'9') => self.number(pointer),
            Some(b't') => self.literal("true", JsonValue::Bool(true), pointer),
            Some(b'f') => self.literal("false", JsonValue::Bool(false), pointer),
            Some(b'n') => self.literal("null", JsonValue::Null, pointer),
            Some(_) => Err(self.error(pointer, "expected a JSON value")),
            None => Err(self.error(pointer, "unexpected end of input")),
        }
    }

    fn literal(
        &mut self,
        word: &str,
        value: JsonValue,
        pointer: &str,
    ) -> Result<JsonValue, JsonDecodeError> {
        if self.src[self.pos..].starts_with(word) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(self.error(pointer, "expected a JSON value"))
        }
    }

    fn object(&mut self, pointer: &str, depth: usize) -> Result<JsonValue, JsonDecodeError> {
        self.pos += 1;
        let mut members: Vec<(String, JsonValue)> = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(members));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(self.error(pointer, "expected a member name"));
            }
            let key = self.string(pointer)?;
            if members.iter().any(|(k, _)| *k == key) {
                return Err(JsonDecodeError {
                    pointer: pointer.to_owned(),
                    message: format!("duplicate member `{key}`"),
                });
            }
            self.expect(b':', pointer)?;
            let value = self.value(&pointer_push(pointer, &key), depth + 1)?;
            members.push((key, value));
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonValue::Object(members));
                },
                _ => return Err(self.error(pointer, "expected `,` or `}`")),
            }
        }
    }

    fn array(&mut self, pointer: &str, depth: usize) -> Result<JsonValue, JsonDecodeError> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            let item_pointer = pointer_push(pointer, &items.len().to_string());
            items.push(self.value(&item_pointer, depth + 1)?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(items));
                },
                _ => return Err(self.error(pointer, "expected `,` or `]`")),
            }
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos - start
    }

    fn number(&mut self, pointer: &str) -> Result<JsonValue, JsonDecodeError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let leading_zero = self.peek() == Some(b'0');
        let int_digits = self.digits();
        if int_digits == 0 || (leading_zero && int_digits > 1) {
            return Err(self.error(pointer, "invalid number"));
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if self.digits() == 0 {
                return Err(self.error(pointer, "invalid number"));
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if self.digits() == 0 {
                return Err(self.error(pointer, "invalid number"));
            }
        }
        Ok(JsonValue::Number(self.src[start..self.pos].to_owned()))
    }

    fn hex4(&mut self, pointer: &str) -> Result<u32, JsonDecodeError> {
        let digits = self
            .src
            .get(self.pos..self.pos + 4)
            .filter(|d| d.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| self.error(pointer, "invalid `\\u` escape"))?;
        let code = u32::from_str_radix(digits, 16)
            .map_err(|_| self.error(pointer, "invalid `\\u` escape"))?;
        self.pos += 4;
        Ok(code)
    }

    fn unicode_escape(&mut self, pointer: &str) -> Result<char, JsonDecodeError> {
        let first = self.hex4(pointer)?;
        let code = if (0xD800..0xDC00).contains(&first) {
            if !self.src[self.pos..].starts_with("\\u") {
                return Err(self.error(pointer, "lone leading surrogate in `\\u` escape"));
            }
            self.pos += 2;
            let second = self.hex4(pointer)?;
            if !(0xDC00..0xE000).contains(&second) {
                return Err(self.error(pointer, "invalid trailing surrogate in `\\u` escape"));
            }
            0x10000 + ((first - 0xD800) << 10) + (second - 0xDC00)
        } else {
            first
        };
        char::from_u32(code).ok_or_else(|| self.error(pointer, "lone surrogate in `\\u` escape"))
    }

    fn string(&mut self, pointer: &str) -> Result<String, JsonDecodeError> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let rest = &self.src[self.pos..];
            let Some(c) = rest.chars().next() else {
                return Err(self.error(pointer, "unterminated string"));
            };
            self.pos += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    // Advance by the whole char so error positions stay on a char boundary.
                    let escaped = self.src[self.pos..].chars().next();
                    self.pos += escaped.map_or(0, char::len_utf8);
                    match escaped {
                        Some('"') => out.push('"'),
                        Some('\\') => out.push('\\'),
                        Some('/') => out.push('/'),
                        Some('b') => out.push('\u{8}'),
                        Some('f') => out.push('\u{c}'),
                        Some('n') => out.push('\n'),
                        Some('r') => out.push('\r'),
                        Some('t') => out.push('\t'),
                        Some('u') => out.push(self.unicode_escape(pointer)?),
                        _ => return Err(self.error(pointer, "invalid string escape")),
                    }
                },
                c if c < ' ' => {
                    return Err(self.error(pointer, "control character in string"));
                },
                c => out.push(c),
            }
        }
    }
}

/// Deterministic JSON text: 2-space indented, members in stored order, numbers as their
/// literal text, strings escaped like `serde_json`, trailing newline.
#[must_use]
pub fn encode_json(value: &JsonValue) -> String {
    let mut out = String::new();
    encode_value(value, 0, &mut out);
    out.push('\n');
    out
}

fn encode_value(value: &JsonValue, indent: usize, out: &mut String) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Number(text) => out.push_str(text),
        JsonValue::String(s) => encode_string(s, out),
        JsonValue::Array(items) if items.is_empty() => out.push_str("[]"),
        JsonValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                push_indent(indent + 1, out);
                encode_value(item, indent + 1, out);
            }
            out.push('\n');
            push_indent(indent, out);
            out.push(']');
        },
        JsonValue::Object(members) if members.is_empty() => out.push_str("{}"),
        JsonValue::Object(members) => {
            out.push('{');
            for (i, (key, item)) in members.iter().enumerate() {
                out.push_str(if i == 0 { "\n" } else { ",\n" });
                push_indent(indent + 1, out);
                encode_string(key, out);
                out.push_str(": ");
                encode_value(item, indent + 1, out);
            }
            out.push('\n');
            push_indent(indent, out);
            out.push('}');
        },
    }
}

fn push_indent(level: usize, out: &mut String) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn encode_string(s: &str, out: &mut String) {
    out.push_str(&serde_json::to_string(s).expect("a str always serializes"));
}

#[cfg(test)]
#[path = "ordered_json_tests.rs"]
mod tests;
