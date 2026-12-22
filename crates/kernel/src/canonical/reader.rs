//! From canonical bytes to the value, refusing everything else.

use std::collections::BTreeMap;
use std::fmt;

use super::{Limits, Value};
use crate::hex;
use crate::limits::{MAX_DEPTH_CEILING, MAX_INT};

/// Why bytes are not the canonical encoding of a value. `at` is the byte offset of the problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The input is longer than the limit, which is `at`.
    TooLarge { at: usize },
    /// The input is not valid UTF-8.
    NotUtf8 { at: usize },
    /// The input ends inside a value.
    UnexpectedEnd { at: usize },
    /// A byte that cannot stand here, such as whitespace, a sign or the start of `null`.
    UnexpectedByte { at: usize },
    /// Bytes follow the value.
    TrailingBytes { at: usize },
    /// A value starts below the deepest level allowed.
    TooDeep { at: usize },
    /// An integer starts with a zero that it does not need.
    LeadingZero { at: usize },
    /// An integer is above `limits::MAX_INT`.
    IntTooLarge { at: usize },
    /// An escape that the encoder does not write.
    BadEscape { at: usize },
    /// A string contains a byte below 0x20 that is not escaped.
    ControlByte { at: usize },
    /// An object key does not sort after the key before it.
    KeyOrder { at: usize },
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (at, problem) = match self {
            DecodeError::TooLarge { at } => (at, "the input is longer than allowed"),
            DecodeError::NotUtf8 { at } => (at, "the input is not valid UTF-8"),
            DecodeError::UnexpectedEnd { at } => (at, "the input ends too early"),
            DecodeError::UnexpectedByte { at } => (at, "this byte is not allowed here"),
            DecodeError::TrailingBytes { at } => (at, "there is more after the value"),
            DecodeError::TooDeep { at } => (at, "the value is nested too deeply"),
            DecodeError::LeadingZero { at } => (at, "the integer has a leading zero"),
            DecodeError::IntTooLarge { at } => (at, "the integer is too large"),
            DecodeError::BadEscape { at } => (at, "the escape is not a canonical one"),
            DecodeError::ControlByte { at } => (at, "the control character is not escaped"),
            DecodeError::KeyOrder { at } => (at, "the key is repeated or out of order"),
        };
        write!(
            f,
            "not in canonical form at byte {at}: {problem}; the data is damaged or was not written by gitregister"
        )
    }
}

impl std::error::Error for DecodeError {}

/// The value that `bytes` encodes. Accepts exactly what `encode` can produce.
pub fn decode(bytes: &[u8]) -> Result<Value, DecodeError> {
    decode_with(bytes, Limits::DEFAULT)
}

/// The value that `bytes` encodes. Accepts exactly what `encode_with` can produce within `limits`.
pub fn decode_with(bytes: &[u8], limits: Limits) -> Result<Value, DecodeError> {
    if bytes.len() > limits.max_bytes {
        return Err(DecodeError::TooLarge {
            at: limits.max_bytes,
        });
    }
    let rest = str::from_utf8(bytes).map_err(|error| DecodeError::NotUtf8 {
        at: error.valid_up_to(),
    })?;
    let mut reader = Reader {
        rest,
        len: bytes.len(),
    };
    let value = reader.value(limits.max_depth.min(MAX_DEPTH_CEILING))?;
    if !reader.rest.is_empty() {
        return Err(DecodeError::TrailingBytes { at: reader.at() });
    }
    Ok(value)
}

/// The input that is not read yet. Every loop below shortens it on each turn, so each one ends.
struct Reader<'a> {
    rest: &'a str,
    /// Length of the whole input.
    len: usize,
}

impl Reader<'_> {
    /// Offset of the next byte.
    fn at(&self) -> usize {
        self.len.saturating_sub(self.rest.len())
    }

    /// Reads `token` if it comes next.
    fn eat(&mut self, token: &str) -> bool {
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    /// Reads `token`, which has to come next.
    fn require(&mut self, token: &str) -> Result<(), DecodeError> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(self.unexpected())
        }
    }

    /// The error for input that cannot go on as it does.
    fn unexpected(&self) -> DecodeError {
        let at = self.at();
        if self.rest.is_empty() {
            DecodeError::UnexpectedEnd { at }
        } else {
            DecodeError::UnexpectedByte { at }
        }
    }

    /// Reads a value of up to `depth` levels.
    fn value(&mut self, depth: usize) -> Result<Value, DecodeError> {
        let Some(below) = depth.checked_sub(1) else {
            return Err(DecodeError::TooDeep { at: self.at() });
        };
        if self.eat("true") {
            Ok(Value::Bool(true))
        } else if self.eat("false") {
            Ok(Value::Bool(false))
        } else if self.eat("\"") {
            self.string().map(Value::Str)
        } else if self.eat("[") {
            self.array(below).map(Value::Array)
        } else if self.eat("{") {
            self.object(below).map(Value::Object)
        } else {
            self.int().map(Value::Int)
        }
    }

    /// Reads the rest of an array, after its bracket.
    fn array(&mut self, depth: usize) -> Result<Vec<Value>, DecodeError> {
        let mut items = Vec::new();
        if self.eat("]") {
            return Ok(items);
        }
        loop {
            items.push(self.value(depth)?);
            if self.eat("]") {
                return Ok(items);
            }
            self.require(",")?;
        }
    }

    /// Reads the rest of an object, after its brace.
    fn object(&mut self, depth: usize) -> Result<BTreeMap<String, Value>, DecodeError> {
        let mut entries: BTreeMap<String, Value> = BTreeMap::new();
        if self.eat("}") {
            return Ok(entries);
        }
        loop {
            let at = self.at();
            self.require("\"")?;
            let key = self.string()?;
            // Strings compare by their UTF-8 bytes.
            if entries
                .last_key_value()
                .is_some_and(|(last, _)| *last >= key)
            {
                return Err(DecodeError::KeyOrder { at });
            }
            self.require(":")?;
            let value = self.value(depth)?;
            entries.insert(key, value);
            if self.eat("}") {
                return Ok(entries);
            }
            self.require(",")?;
        }
    }

    /// Reads an integer.
    fn int(&mut self) -> Result<u64, DecodeError> {
        let at = self.at();
        match self.rest.as_bytes() {
            [b'0', b'0'..=b'9', ..] => return Err(DecodeError::LeadingZero { at }),
            [b'0'..=b'9', ..] => {}
            _ => return Err(self.unexpected()),
        }
        let mut value = 0;
        for digit in self.rest.bytes().take_while(u8::is_ascii_digit) {
            value = append_digit(value, digit).ok_or(DecodeError::IntTooLarge { at })?;
        }
        self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        Ok(value)
    }

    /// Reads the rest of a string, after its opening quote.
    fn string(&mut self) -> Result<String, DecodeError> {
        let mut text = String::new();
        loop {
            let at = self.at();
            let mut chars = self.rest.chars();
            let next = chars.next();
            self.rest = chars.as_str();
            match next {
                None => return Err(DecodeError::UnexpectedEnd { at }),
                Some('"') => return Ok(text),
                Some('\\') => text.push(self.escape().ok_or(DecodeError::BadEscape { at })?),
                Some('\0'..='\x1f') => return Err(DecodeError::ControlByte { at }),
                Some(other) => text.push(other),
            }
        }
    }

    /// Reads the rest of an escape, after its backslash. `None` if the encoder does not write it.
    fn escape(&mut self) -> Option<char> {
        if self.eat("\"") {
            return Some('"');
        }
        if self.eat("\\") {
            return Some('\\');
        }
        let (digits, rest) = self.rest.strip_prefix('u')?.split_at_checked(4)?;
        self.rest = rest;
        // `hex::decode` takes lowercase digits only.
        match hex::decode(digits)?.as_slice() {
            [0, code @ 0x01..=0x1f] => Some(char::from(*code)),
            _ => None,
        }
    }
}

/// `value` with a decimal `digit` after it, if that is an allowed integer.
fn append_digit(value: u64, digit: u8) -> Option<u64> {
    // The digits follow each other from 0x30, so the low four bits are the value.
    let digit = u64::from(digit & 0x0f);
    let value = value.checked_mul(10)?.checked_add(digit)?;
    (value <= MAX_INT).then_some(value)
}
