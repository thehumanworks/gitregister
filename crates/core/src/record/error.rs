//! Why something is not a record.

use std::fmt;

use register_kernel::canonical::DecodeError;

/// Why bytes or values are not a record. It names keys and rules of the format, and never holds record content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordError {
    /// The bytes are not in the canonical encoding.
    NotCanonical(DecodeError),
    /// The value is not an object.
    NotAnObject,
    /// A required key is missing.
    MissingKey(&'static str),
    /// There is a key that the type and version do not have. Its name is content, so it is not here.
    UnknownKey,
    /// The value at a key is of the wrong JSON type.
    WrongType(&'static str),
    /// The value at a key is outside its grammar or range.
    BadValue(&'static str),
    /// A manifest was expected, and the type is another one.
    UnknownType,
    /// The version is 0.
    BadVersion,
    /// A manifest is of a version that this program does not know.
    NewerVersion,
    /// Values that are each valid break a rule together.
    Rule(&'static str),
    /// The record has no canonical encoding or no path.
    Encoding,
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecordError::NotCanonical(error) => write!(f, "{error}"),
            RecordError::NotAnObject => write!(f, "invalid record: not an object"),
            RecordError::MissingKey(key) => write!(f, "invalid record: `{key}` is missing"),
            RecordError::UnknownKey => write!(f, "invalid record: it has an unknown key"),
            RecordError::WrongType(key) => {
                write!(f, "invalid record: `{key}` has the wrong type")
            }
            RecordError::BadValue(key) => {
                write!(
                    f,
                    "invalid record: `{key}` has a value that the format does not allow"
                )
            }
            RecordError::UnknownType => {
                write!(f, "not a snapshot manifest: it has an unknown type")
            }
            RecordError::BadVersion => write!(f, "invalid record: there is no version 0"),
            RecordError::NewerVersion => {
                write!(
                    f,
                    "this manifest was written by a newer version; update gitregister to read it"
                )
            }
            RecordError::Rule(rule) => write!(f, "invalid record: {rule}"),
            RecordError::Encoding => {
                write!(
                    f,
                    "the record cannot be encoded; please report this as a bug"
                )
            }
        }
    }
}

impl std::error::Error for RecordError {}
