//! JSON as other programs write it: a tolerant reader for transcript lines, and a compact writer.
//!
//! The reader takes anything RFC 8259 allows, within limits, and keeps what a redacted line must keep:
//! member order, duplicate keys and the text of numbers. Ledger records do not use it; their single byte form
//! is the kernel's canonical encoding.

mod locate;
mod parse;
mod write;

use std::fmt;

pub use locate::{Located, Member, Shape, locate};
pub use parse::parse;
pub use write::{write, write_string};

/// Transcript lines, including their line feeds. A line need not be UTF-8.
pub fn lines(mut input: &[u8]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        if input.is_empty() {
            return None;
        }
        let end = before(input, |&byte| byte == b'\n').saturating_add(1);
        let (line, rest) = input.split_at_checked(end).unwrap_or((input, &[]));
        input = rest;
        Some(line)
    })
}

/// Number of bytes before the first match. Look byte by byte in the first
/// block for short keys and values. After that test a whole block at once
/// so the compiler can use vector comparisons, then locate the first match.
fn before(input: &[u8], matches: impl Fn(&u8) -> bool) -> usize {
    let (start, mut rest) = input.split_at_checked(16).unwrap_or((input, &[]));
    if let Some(at) = start.iter().position(&matches) {
        return at;
    }
    while let Some((block, after)) = rest.split_first_chunk::<16>() {
        if block.iter().fold(false, |any, byte| any | matches(byte)) {
            break;
        }
        rest = after;
    }
    let skipped = input.len().saturating_sub(rest.len());
    skipped.saturating_add(rest.iter().position(matches).unwrap_or(rest.len()))
}

/// A JSON value that loses nothing of its input but whitespace and the way strings were escaped.
///
/// Dropping, cloning and comparing a value are recursive. That is safe because `parse` gives no value deeper than
/// 64, whatever limit it is given; code that builds values itself has to stay near that depth too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Json {
    Null,
    Bool(bool),
    /// The number exactly as written, for example `-1.50e3`. `write` copies this text.
    Number(String),
    String(String),
    Array(Vec<Json>),
    /// Members in input order; duplicate keys are kept.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// The text of a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    /// The value of `true` or `false`.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The items of an array.
    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The members of an object, in input order.
    pub fn as_object(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Object(members) => Some(members),
            _ => None,
        }
    }

    /// The value of the first member named `key`, if this is an object that has one.
    pub fn get(&self, key: &str) -> Option<&Json> {
        let (_, value) = self.as_object()?.iter().find(|(name, _)| name == key)?;
        Some(value)
    }

    /// A number written as a plain integer that fits. `1.0`, `1e3` and `-0` are not.
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Number(text) => text.parse().ok(),
            _ => None,
        }
    }

    /// A number written as a plain integer that fits. `1.0` and `1e3` are not; `-0` is 0.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Number(text) => text.parse().ok(),
            _ => None,
        }
    }
}

/// What `parse` refuses to go beyond.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The longest input, in bytes, whitespace included.
    pub max_bytes: usize,
    /// The deepest value. The top value is at depth 1, and what a container holds is one deeper than it.
    ///
    /// More than 64, the depth of `TRANSCRIPT_LINE`, counts as 64: dropping a value recurses once per level, so a
    /// deeper one could overflow the stack.
    pub max_depth: usize,
}

impl Limits {
    /// One line of a transcript (FORMATS section 5).
    pub const TRANSCRIPT_LINE: Limits = Limits {
        max_bytes: 8 * 1024 * 1024,
        max_depth: 64,
    };
}

/// Why an input is not accepted, with the offset of the byte where the problem is.
///
/// It never holds any of the input, which may be private.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonError {
    /// The input is longer than `max_bytes`; the offset is the first byte too many.
    TooLong(usize),
    /// A value is nested deeper than `max_depth`, or than 64.
    TooDeep(usize),
    InvalidUtf8(usize),
    ByteOrderMark(usize),
    /// The input ends before the value does, or holds no value.
    UnexpectedEnd(usize),
    ExpectedValue(usize),
    ExpectedKey(usize),
    ExpectedColon(usize),
    ExpectedCommaOrEnd(usize),
    /// A number lacks a digit that the grammar asks for.
    InvalidNumber(usize),
    /// The offset is that of the backslash.
    InvalidEscape(usize),
    /// A `\u` escape is one half of a surrogate pair without the other; the offset is that of its backslash.
    LoneSurrogate(usize),
    /// A byte below 0x20 stands unescaped in a string.
    ControlCharacter(usize),
    /// Something other than whitespace follows the value.
    TrailingData(usize),
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (problem, offset) = match self {
            JsonError::TooLong(at) => ("the JSON text is longer than the limit", at),
            JsonError::TooDeep(at) => ("the JSON value is nested deeper than the limit", at),
            JsonError::InvalidUtf8(at) => ("invalid JSON: not UTF-8", at),
            JsonError::ByteOrderMark(at) => ("invalid JSON: remove the byte order mark", at),
            JsonError::UnexpectedEnd(at) => ("invalid JSON: the text ends too early", at),
            JsonError::ExpectedValue(at) => ("invalid JSON: expected a value", at),
            JsonError::ExpectedKey(at) => ("invalid JSON: expected a key in double quotes", at),
            JsonError::ExpectedColon(at) => ("invalid JSON: expected a colon after the key", at),
            JsonError::ExpectedCommaOrEnd(at) => {
                ("invalid JSON: expected a comma or the closing bracket", at)
            }
            JsonError::InvalidNumber(at) => ("invalid JSON: expected a digit", at),
            JsonError::InvalidEscape(at) => ("invalid JSON: unknown escape in a string", at),
            JsonError::LoneSurrogate(at) => ("invalid JSON: half a surrogate pair", at),
            JsonError::ControlCharacter(at) => {
                ("invalid JSON: unescaped control character in a string", at)
            }
            JsonError::TrailingData(at) => ("invalid JSON: more text after the value", at),
        };
        write!(f, "{problem} (byte offset {offset})")
    }
}

impl std::error::Error for JsonError {}
