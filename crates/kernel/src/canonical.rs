//! The canonical encoding of FORMATS section 1, in which a value has exactly one byte representation.
//!
//! This is not a general JSON parser: `decode` accepts only what `encode` can produce, and repairs nothing.

mod reader;
mod writer;

use std::collections::BTreeMap;

pub use reader::{DecodeError, decode, decode_with};
pub use writer::{EncodeError, encode, encode_with, write_string};

use crate::limits::{MAX_CANONICAL_BYTES, MAX_CANONICAL_DEPTH};

/// A value that the canonical encoding can hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// `true` or `false`.
    Bool(bool),
    /// An integer from 0 to `limits::MAX_INT`.
    Int(u64),
    /// Text without U+0000.
    Str(String),
    /// Values in a given order.
    Array(Vec<Value>),
    /// Values by key. The map keeps its keys in the canonical order, that of their UTF-8 bytes.
    Object(BTreeMap<String, Value>),
}

impl Value {
    /// The truth value, if this is one.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// The integer, if this is one.
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Int(value) => Some(*value),
            _ => None,
        }
    }

    /// The text, if this is a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(text) => Some(text),
            _ => None,
        }
    }

    /// The items, if this is an array.
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Value::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The entries, if this is an object.
    pub fn as_object(&self) -> Option<&BTreeMap<String, Value>> {
        match self {
            Value::Object(entries) => Some(entries),
            _ => None,
        }
    }

    /// The value at `key`, if this is an object that has one.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_object()?.get(key)
    }
}

/// How large a value may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes in the encoding.
    pub max_bytes: usize,
    /// The most levels; a value that contains nothing has one. Both directions recurse once per level,
    /// so more than `limits::MAX_DEPTH_CEILING` counts as that many.
    pub max_depth: usize,
}

impl Limits {
    /// The limits of the format.
    pub const DEFAULT: Limits = Limits {
        max_bytes: MAX_CANONICAL_BYTES,
        max_depth: MAX_CANONICAL_DEPTH,
    };
}
