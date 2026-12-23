//! From a value to its canonical bytes.

use std::fmt;

use super::{Limits, Value};
use crate::hex;
use crate::limits::{MAX_DEPTH_CEILING, MAX_INT, bounded_add};

/// Why a value has no canonical encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    /// An integer is above `limits::MAX_INT`.
    IntTooLarge,
    /// A string or a key contains U+0000.
    NulInString,
    /// The value has more levels than the limit.
    TooDeep,
    /// The encoding takes more bytes than the limit.
    TooLarge,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::IntTooLarge => {
                write!(
                    f,
                    "an integer is too large; the largest allowed is {MAX_INT}"
                )
            }
            EncodeError::NulInString => {
                write!(f, "a string contains the character U+0000; remove it")
            }
            EncodeError::TooDeep => {
                write!(f, "the value is nested too deeply; use fewer levels")
            }
            EncodeError::TooLarge => {
                write!(f, "the encoded value is too large; shorten or split it")
            }
        }
    }
}

impl std::error::Error for EncodeError {}

/// The canonical bytes of `value`.
pub fn encode(value: &Value) -> Result<Vec<u8>, EncodeError> {
    encode_with(value, Limits::DEFAULT)
}

/// The canonical bytes of `value`, within `limits`.
pub fn encode_with(value: &Value, limits: Limits) -> Result<Vec<u8>, EncodeError> {
    let mut bytes = Vec::new();
    let mut out = Output {
        bytes: &mut bytes,
        max_bytes: limits.max_bytes,
        is_over: false,
    };
    write_value(value, limits.max_depth.min(MAX_DEPTH_CEILING), &mut out)?;
    Ok(bytes)
}

/// Appends `text` as a canonical JSON string, with its quotes, to `out`. Fails only when `text`
/// contains U+0000, and then leaves `out` as it was.
pub fn write_string(text: &str, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    let mut out = Output {
        bytes: out,
        // No vector gets this long, so everything fits.
        max_bytes: usize::MAX,
        is_over: false,
    };
    write_text(text, &mut out)
}

/// Where the encoding goes. Only `add` makes it longer, and never longer than `max_bytes`.
struct Output<'a> {
    bytes: &'a mut Vec<u8>,
    max_bytes: usize,
    /// Whether something did not fit, which cannot be undone.
    is_over: bool,
}

impl Output<'_> {
    /// Appends `piece` if it fits.
    fn add(&mut self, piece: &[u8]) {
        if bounded_add(self.bytes.len(), piece.len(), self.max_bytes).is_none() {
            self.is_over = true;
        } else {
            self.bytes.extend_from_slice(piece);
        }
    }
}

/// Appends `text` as a string, up to the first part that does not fit.
fn write_text(text: &str, out: &mut Output<'_>) -> Result<(), EncodeError> {
    if text.contains('\0') {
        return Err(EncodeError::NulInString);
    }
    out.add(b"\"");
    for &byte in text.as_bytes() {
        if out.is_over {
            break;
        }
        match byte {
            b'"' => out.add(b"\\\""),
            b'\\' => out.add(b"\\\\"),
            0x00..=0x1f => {
                out.add(b"\\u00");
                out.add(hex::encode(&[byte]).as_bytes());
            }
            _ => out.add(&[byte]),
        }
    }
    out.add(b"\"");
    Ok(())
}

/// Appends `value`, which may have up to `depth` levels. Fails with `TooLarge` when it does not fit, and with what
/// else is wrong with it when that comes before its end.
fn write_value(value: &Value, depth: usize, out: &mut Output<'_>) -> Result<(), EncodeError> {
    let Some(below) = depth.checked_sub(1) else {
        return Err(EncodeError::TooDeep);
    };
    match value {
        Value::Bool(true) => out.add(b"true"),
        Value::Bool(false) => out.add(b"false"),
        Value::Int(value) if *value > MAX_INT => return Err(EncodeError::IntTooLarge),
        Value::Int(value) => out.add(value.to_string().as_bytes()),
        Value::Str(text) => write_text(text, out)?,
        Value::Array(items) => {
            out.add(b"[");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.add(b",");
                }
                write_value(item, below, out)?;
            }
            out.add(b"]");
        }
        Value::Object(entries) => {
            out.add(b"{");
            for (index, (key, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.add(b",");
                }
                write_text(key, out)?;
                out.add(b":");
                write_value(item, below, out)?;
            }
            out.add(b"}");
        }
    }
    // Every inner value ends here too, so nothing is looked at after the first one that does not fit.
    if out.is_over {
        return Err(EncodeError::TooLarge);
    }
    Ok(())
}
