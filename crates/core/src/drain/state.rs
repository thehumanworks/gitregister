//! What the state files of the drain have in common (FORMATS section 6): one canonical object with a type and a version.

use std::fmt;

use register_kernel::canonical::{self, DecodeError, Limits, Value};
use register_kernel::limits::MAX_CANONICAL_DEPTH;

use crate::event::is_local_type;

/// What a state file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed<T> {
    /// A value that this version understands.
    Known(T),
    /// One of a newer version, or of a type that this version does not know. The file is not damaged: it is left where
    /// it is and never written over, except `packed` which a drain always replaces when due (D102).
    Newer,
}

/// Why something is not a state file. It names keys of the format, and never holds content of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateError {
    /// The bytes are not in the canonical encoding, or more than the file may have.
    NotCanonical(DecodeError),
    /// The value at a key is missing, or not one that the format allows.
    BadField(&'static str),
    /// Every key that the type has is valid, but there is an unknown one.
    NotExact,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StateError::NotCanonical(error) => write!(f, "{error}"),
            StateError::BadField(key) => write!(
                f,
                "invalid state file: `{key}` is missing or has a value that the format does not allow; delete the file, it is made again"
            ),
            StateError::NotExact => write!(
                f,
                "invalid state file: it has an unknown key; delete the file, it is made again"
            ),
        }
    }
}

impl std::error::Error for StateError {}

/// The types of local files that version 1 has.
const TYPES: [&str; 12] = [
    "captured",
    "commit",
    "consent",
    "facts",
    "packed",
    "pushed",
    "rewrite",
    "session",
    "session-state",
    "sharing",
    "since",
    "tried",
];

/// A value with a state file of its own.
pub(super) trait State: Sized {
    /// The type `t`.
    const TYPE: &'static str;
    /// The most bytes of the file.
    const MAX_BYTES: usize;

    /// The earliest version that can represent this state.
    fn version(&self) -> u64 {
        1
    }

    /// The keys and their values, without `t` and `v`.
    fn fields(&self) -> Vec<(&'static str, Value)>;

    /// The value that the keys describe. Unknown keys need no look.
    fn read(value: &Value) -> Result<Self, StateError>;
}

fn limits<S: State>() -> Limits {
    Limits {
        max_bytes: S::MAX_BYTES,
        max_depth: MAX_CANONICAL_DEPTH,
    }
}

/// The bytes of the file, or none when they would be more than it may have.
pub(super) fn encode<S: State>(state: &S) -> Option<Vec<u8>> {
    let envelope = [("t", text(S::TYPE)), ("v", Value::Int(state.version()))];
    let value = object(envelope.into_iter().chain(state.fields()));
    canonical::encode_with(&value, limits::<S>()).ok()
}

/// What the bytes of a file say.
pub(super) fn parse<S: State>(bytes: &[u8]) -> Result<Parsed<S>, StateError> {
    let value = canonical::decode_with(bytes, limits::<S>()).map_err(StateError::NotCanonical)?;
    if envelope(&value, S::TYPE)? == Parsed::Newer {
        return Ok(Parsed::Newer);
    }
    let state = S::read(&value)?;
    // A value has one encoding, so a key that the state does not hold shows here, at any level.
    match encode(&state).as_deref() == Some(bytes) {
        true => Ok(Parsed::Known(state)),
        false => Err(StateError::NotExact),
    }
}

/// Whether a value is of this type and of a known version, or one that this version does not know.
pub(crate) fn envelope(value: &Value, is: &str) -> Result<Parsed<()>, StateError> {
    let t = field(value, "t", |t| t.as_str().filter(|t| is_local_type(t)))?;
    let v = field(value, "v", |v| v.as_u64().filter(|v| *v > 0))?;
    let watches = v == 2 && t == "tried" && is == t;
    if (v > 1 && !watches) || !TYPES.contains(&t) {
        return Ok(Parsed::Newer);
    }
    if t != is {
        return Err(StateError::BadField("t"));
    }
    Ok(Parsed::Known(()))
}

/// What `read` makes of the value at `key`.
pub(super) fn field<'a, T>(
    value: &'a Value,
    key: &'static str,
    read: impl FnOnce(&'a Value) -> Option<T>,
) -> Result<T, StateError> {
    let field = value.get(key).and_then(read);
    field.ok_or(StateError::BadField(key))
}

/// The same for a key that is absent when it has no value.
pub(super) fn optional<'a, T>(
    value: &'a Value,
    key: &'static str,
    read: impl FnOnce(&'a Value) -> Option<T>,
) -> Result<Option<T>, StateError> {
    match value.get(key) {
        Some(_) => field(value, key, read).map(Some),
        None => Ok(None),
    }
}

pub(super) fn text(text: &str) -> Value {
    Value::Str(text.to_string())
}

pub(super) fn object(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let entries = entries.into_iter();
    Value::Object(
        entries
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}
