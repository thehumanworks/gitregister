//! The reader: RFC 8259, one value per input, with no recursion.

use super::{Json, JsonError, Limits};

/// The JSON value that `text` holds: one value, with optional whitespace around it.
pub fn parse(text: &[u8], limits: Limits) -> Result<Json, JsonError> {
    let (mut reader, max_depth) = Reader::new(text, limits)?;
    reader.document(max_depth)
}

/// A container whose end has not been read yet.
enum Open {
    Array(Vec<Json>),
    /// The members so far, and the key of the value that comes next.
    Object(Vec<(String, Json)>, String),
}

pub(super) struct Reader<'a> {
    /// The length of the whole input.
    len: usize,
    /// What has not been read yet.
    rest: &'a str,
}

impl Reader<'_> {
    /// A reader at the start of `text`, and the depth that it may go to.
    pub(super) fn new(text: &[u8], limits: Limits) -> Result<(Reader<'_>, usize), JsonError> {
        if text.len() > limits.max_bytes {
            return Err(JsonError::TooLong(limits.max_bytes));
        }
        let text =
            str::from_utf8(text).map_err(|error| JsonError::InvalidUtf8(error.valid_up_to()))?;
        if text.starts_with('\u{feff}') {
            return Err(JsonError::ByteOrderMark(0));
        }
        let reader = Reader {
            len: text.len(),
            rest: text,
        };
        // The ceiling of `Limits::max_depth`.
        let max_depth = limits.max_depth.min(Limits::TRANSCRIPT_LINE.max_depth);
        Ok((reader, max_depth))
    }

    /// Whether everything has been read.
    pub(super) fn is_at_end(&self) -> bool {
        self.rest.is_empty()
    }

    /// Reads the whole input. Every turn of the outer loop reads at least one byte, and every turn of the inner
    /// one closes a container.
    fn document(&mut self, max_depth: usize) -> Result<Json, JsonError> {
        let mut open: Vec<Open> = Vec::new();
        loop {
            // A value starts here, one deeper than the containers around it.
            self.skip_whitespace();
            if open.len() >= max_depth && !self.rest.is_empty() {
                return Err(JsonError::TooDeep(self.offset()));
            }
            let mut value = if self.eat('[') {
                self.skip_whitespace();
                if !self.eat(']') {
                    open.push(Open::Array(Vec::new()));
                    continue;
                }
                Json::Array(Vec::new())
            } else if self.eat('{') {
                self.skip_whitespace();
                if !self.eat('}') {
                    let key = self.key()?;
                    open.push(Open::Object(Vec::new(), key));
                    continue;
                }
                Json::Object(Vec::new())
            } else {
                self.scalar()?
            };
            // The value is complete. It goes into its container, which may be complete with it, and so on.
            loop {
                self.skip_whitespace();
                match open.pop() {
                    None if self.rest.is_empty() => return Ok(value),
                    None => return Err(JsonError::TrailingData(self.offset())),
                    Some(Open::Array(mut items)) => {
                        items.push(value);
                        if self.eat(',') {
                            open.push(Open::Array(items));
                            break;
                        }
                        if !self.eat(']') {
                            return Err(self.missing(JsonError::ExpectedCommaOrEnd));
                        }
                        value = Json::Array(items);
                    }
                    Some(Open::Object(mut members, key)) => {
                        members.push((key, value));
                        if self.eat(',') {
                            let key = self.key()?;
                            open.push(Open::Object(members, key));
                            break;
                        }
                        if !self.eat('}') {
                            return Err(self.missing(JsonError::ExpectedCommaOrEnd));
                        }
                        value = Json::Object(members);
                    }
                }
            }
        }
    }

    /// Reads a key and the colon after it.
    pub(super) fn key(&mut self) -> Result<String, JsonError> {
        self.skip_whitespace();
        if !self.eat('"') {
            return Err(self.missing(JsonError::ExpectedKey));
        }
        let key = self.string()?;
        self.skip_whitespace();
        if !self.eat(':') {
            return Err(self.missing(JsonError::ExpectedColon));
        }
        Ok(key)
    }

    /// Reads a value that is not a container.
    pub(super) fn scalar(&mut self) -> Result<Json, JsonError> {
        if self.eat('"') {
            return Ok(Json::String(self.string()?));
        }
        if self
            .rest
            .starts_with(|c: char| c == '-' || c.is_ascii_digit())
        {
            return Ok(Json::Number(self.number()?));
        }
        for (name, value) in [
            ("null", Json::Null),
            ("true", Json::Bool(true)),
            ("false", Json::Bool(false)),
        ] {
            if let Some(after) = self.rest.strip_prefix(name) {
                self.rest = after;
                return Ok(value);
            }
        }
        Err(self.missing(JsonError::ExpectedValue))
    }

    /// Reads a number and gives its text.
    fn number(&mut self) -> Result<String, JsonError> {
        let start = self.rest;
        self.eat('-');
        // A zero stands alone: whatever digit follows it is not part of this number.
        if !self.eat('0') {
            self.digits()?;
        }
        if self.eat('.') {
            self.digits()?;
        }
        if self.eat('e') || self.eat('E') {
            if !self.eat('+') {
                self.eat('-');
            }
            self.digits()?;
        }
        let len = start.len().saturating_sub(self.rest.len());
        Ok(start.get(..len).unwrap_or_default().to_string())
    }

    /// Skips one or more digits.
    fn digits(&mut self) -> Result<(), JsonError> {
        let after = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if after.len() == self.rest.len() {
            return Err(self.missing(JsonError::InvalidNumber));
        }
        self.rest = after;
        Ok(())
    }

    /// Reads the rest of a string whose opening quote has been read.
    fn string(&mut self) -> Result<String, JsonError> {
        let mut text = String::new();
        loop {
            // Everything up to the next quote, backslash or control character stands for itself.
            let plain_len = self
                .rest
                .bytes()
                .position(|byte| byte == b'"' || byte == b'\\' || byte < 0x20)
                .unwrap_or(self.rest.len());
            let (plain, after) = self
                .rest
                .split_at_checked(plain_len)
                .unwrap_or((self.rest, ""));
            text.push_str(plain);
            self.rest = after;

            let at = self.offset();
            if self.eat('"') {
                return Ok(text);
            }
            if !self.eat('\\') {
                return Err(self.missing(JsonError::ControlCharacter));
            }
            text.push(self.escape(at)?);
        }
    }

    /// Reads the rest of an escape whose backslash, at offset `at`, has been read.
    fn escape(&mut self, at: usize) -> Result<char, JsonError> {
        let mut chars = self.rest.chars();
        let Some(name) = chars.next() else {
            return Err(JsonError::UnexpectedEnd(self.offset()));
        };
        self.rest = chars.as_str();
        match name {
            '"' | '\\' | '/' => Ok(name),
            'b' => Ok('\u{8}'),
            'f' => Ok('\u{c}'),
            'n' => Ok('\n'),
            'r' => Ok('\r'),
            't' => Ok('\t'),
            'u' => self.unicode_escape(at),
            _ => Err(JsonError::InvalidEscape(at)),
        }
    }

    /// Reads the digits of a `\u` escape at offset `at`, and the second escape if it is a surrogate pair.
    fn unicode_escape(&mut self, at: usize) -> Result<char, JsonError> {
        let first = self.code_unit(at)?;
        if let Some(c) = char::from_u32(u32::from(first)) {
            return Ok(c);
        }
        let second_at = self.offset();
        let Some(after) = self.rest.strip_prefix("\\u") else {
            return Err(JsonError::LoneSurrogate(at));
        };
        self.rest = after;
        let second = self.code_unit(second_at)?;
        match char::decode_utf16([first, second]).next() {
            Some(Ok(c)) => Ok(c),
            _ => Err(JsonError::LoneSurrogate(at)),
        }
    }

    /// Reads the four hexadecimal digits of the `\u` escape at offset `at`.
    fn code_unit(&mut self, at: usize) -> Result<u16, JsonError> {
        let invalid = JsonError::InvalidEscape(at);
        let Some((digits, after)) = self.rest.split_at_checked(4) else {
            return Err(invalid);
        };
        // `from_str_radix` alone would take a plus sign.
        if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid);
        }
        self.rest = after;
        u16::from_str_radix(digits, 16).map_err(|_| invalid)
    }

    pub(super) fn skip_whitespace(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\n', '\r']);
    }

    /// Reads `expected` if it comes next, and says whether it did.
    pub(super) fn eat(&mut self, expected: char) -> bool {
        match self.rest.strip_prefix(expected) {
            Some(after) => {
                self.rest = after;
                true
            }
            None => false,
        }
    }

    /// The error for something that should come next and does not: `kind`, or the end of the input.
    pub(super) fn missing(&self, kind: fn(usize) -> JsonError) -> JsonError {
        if self.rest.is_empty() {
            JsonError::UnexpectedEnd(self.offset())
        } else {
            kind(self.offset())
        }
    }

    /// The offset of the next byte.
    pub(super) fn offset(&self) -> usize {
        self.len.saturating_sub(self.rest.len())
    }
}
