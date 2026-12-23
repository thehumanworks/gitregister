//! What the state files of this module have in common (FORMATS section 6): the envelope, and why a file is refused.

use std::fmt;

use register_kernel::canonical::{self, DecodeError, Value};
use register_kernel::limits::MAX_CANONICAL_BYTES;

use crate::event;
use crate::ids::Time;

/// What a state file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed<T> {
    /// What this version understands.
    Known(T),
    /// Something of a newer version. The file is not damaged, and is left as it is.
    Newer,
}

impl<T> Parsed<T> {
    /// The content, when this version understands it.
    pub fn known(self) -> Option<T> {
        match self {
            Parsed::Known(content) => Some(content),
            Parsed::Newer => None,
        }
    }
}

/// Why something is not a state file. It names keys and rules, and never holds content of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileError {
    /// The bytes are not in the canonical encoding.
    NotCanonical(DecodeError),
    /// The value at a key is missing, of the wrong JSON type, or outside its grammar or range.
    BadField(&'static str),
    /// Every key that the file must have is valid, but there is an unknown key, or a list is not sorted or repeats
    /// something.
    NotExact,
    /// The parts are valid, but together larger than a file may be.
    TooLarge,
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileError::NotCanonical(error) => write!(f, "{error}"),
            FileError::BadField(key) => write!(
                f,
                "invalid state file: `{key}` is missing or has a value that the format does not allow"
            ),
            FileError::NotExact => write!(
                f,
                "invalid state file: it has an unknown key, or a list that is not sorted without repeats"
            ),
            FileError::TooLarge => write!(
                f,
                "the state file would be larger than {MAX_CANONICAL_BYTES} bytes"
            ),
        }
    }
}

impl std::error::Error for FileError {}

/// The object in the file, or `None` when a newer version wrote it. `t` is the type of version 1.
pub(super) fn read(bytes: &[u8], t: &str) -> Result<Option<Value>, FileError> {
    let value = canonical::decode(bytes).map_err(FileError::NotCanonical)?;
    let stated = field(&value, "t", |t| {
        t.as_str().filter(|t| event::is_local_type(t))
    })?;
    let v = field(&value, "v", |v| v.as_u64().filter(|v| *v > 0))?;
    let is_known = stated == t && v == 1;
    Ok(is_known.then_some(value))
}

/// What `read` makes of the value at `key`.
pub(super) fn field<'a, T>(
    value: &'a Value,
    key: &'static str,
    read: impl Fn(&'a Value) -> Option<T>,
) -> Result<T, FileError> {
    let field = value.get(key).and_then(read);
    field.ok_or(FileError::BadField(key))
}

/// The time at the key `at`.
pub(super) fn at(value: &Value) -> Result<Time, FileError> {
    field(value, "at", |at| Time::new(at.as_u64()?))
}

/// The bytes of the file of type `t`, version 1, with these keys beside `t` and `v`.
pub(super) fn write(
    t: &str,
    at: Time,
    fields: impl IntoIterator<Item = (&'static str, Value)>,
) -> Result<Vec<u8>, FileError> {
    let envelope = [
        ("t", text(t)),
        ("v", Value::Int(1)),
        ("at", Value::Int(at.seconds())),
    ];
    let entries = envelope.into_iter().chain(fields);
    let object = entries.map(|(key, value)| (key.to_string(), value));
    canonical::encode(&Value::Object(object.collect())).map_err(|_| FileError::TooLarge)
}

pub(super) fn text(text: &str) -> Value {
    Value::Str(text.to_string())
}
