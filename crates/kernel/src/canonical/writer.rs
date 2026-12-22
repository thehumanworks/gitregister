//! From a value to its canonical bytes.

use std::fmt;

use super::{Limits, Value};
use crate::hex;
use crate::limits::{MAX_DEPTH_CEILING, MAX_INT};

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
    let mut out = Vec::new();
    let max_depth = limits.max_depth.min(MAX_DEPTH_CEILING);
    write_value(value, max_depth, limits.max_bytes, &mut out)?;
    Ok(out)
}

/// Appends `text` as a canonical JSON string, with its quotes, to `out`. Fails only when `text`
/// contains U+0000, and then leaves `out` as it was.
pub fn write_string(text: &str, out: &mut Vec<u8>) -> Result<(), EncodeError> {
    if text.contains('\0') {
        return Err(EncodeError::NulInString);
    }
    out.push(b'"');
    for &byte in text.as_bytes() {
        match byte {
            b'"' => out.extend(b"\\\""),
            b'\\' => out.extend(b"\\\\"),
            0x00..=0x1f => {
                out.extend(b"\\u00");
                out.extend(hex::encode(&[byte]).as_bytes());
            }
            _ => out.push(byte),
        }
    }
    out.push(b'"');
    Ok(())
}

/// Appends `value`, which may have up to `depth` levels, unless `out` gets longer than `max_bytes`.
fn write_value(
    value: &Value,
    depth: usize,
    max_bytes: usize,
    out: &mut Vec<u8>,
) -> Result<(), EncodeError> {
    let Some(below) = depth.checked_sub(1) else {
        return Err(EncodeError::TooDeep);
    };
    match value {
        Value::Bool(true) => out.extend(b"true"),
        Value::Bool(false) => out.extend(b"false"),
        Value::Int(value) if *value > MAX_INT => return Err(EncodeError::IntTooLarge),
        Value::Int(value) => out.extend(value.to_string().as_bytes()),
        Value::Str(text) => write_string(text, out)?,
        Value::Array(items) => {
            out.push(b'[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_value(item, below, max_bytes, out)?;
            }
            out.push(b']');
        }
        Value::Object(entries) => {
            out.push(b'{');
            for (index, (key, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_string(key, out)?;
                out.push(b':');
                write_value(item, below, max_bytes, out)?;
            }
            out.push(b'}');
        }
    }
    // Every inner value was checked here too, so a value far over the limit is not written to its end.
    if out.len() > max_bytes {
        return Err(EncodeError::TooLarge);
    }
    Ok(())
}
