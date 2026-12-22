//! Reading the keys of a canonical object strictly, and building one.

use std::collections::BTreeMap;

use register_kernel::canonical::Value;

use super::RecordError;
use crate::ids::Time;

/// The keys and values of an object.
#[derive(Clone, Copy)]
pub(super) struct Fields<'a>(&'a BTreeMap<String, Value>);

impl<'a> Fields<'a> {
    /// The fields of `value`, if it is an object.
    pub fn new(value: &'a Value) -> Result<Self, RecordError> {
        value
            .as_object()
            .map(Fields)
            .ok_or(RecordError::NotAnObject)
    }

    /// Fails when there is a key that `known` does not list.
    pub fn only(self, known: &[&str]) -> Result<Self, RecordError> {
        if self.0.keys().all(|key| known.contains(&key.as_str())) {
            Ok(self)
        } else {
            Err(RecordError::UnknownKey)
        }
    }

    /// What `read` makes of the value at `key`, if there is one.
    pub fn optional<T>(
        self,
        key: &'static str,
        read: impl Fn(&'static str, &'a Value) -> Result<T, RecordError>,
    ) -> Result<Option<T>, RecordError> {
        self.0.get(key).map(|value| read(key, value)).transpose()
    }

    /// What `read` makes of the value at `key`, which must be there.
    pub fn required<T>(
        self,
        key: &'static str,
        read: impl Fn(&'static str, &'a Value) -> Result<T, RecordError>,
    ) -> Result<T, RecordError> {
        self.optional(key, read)?
            .ok_or(RecordError::MissingKey(key))
    }
}

/// Reads a string.
pub(super) fn text<'a>(key: &'static str, value: &'a Value) -> Result<&'a str, RecordError> {
    value.as_str().ok_or(RecordError::WrongType(key))
}

/// Reads an integer.
pub(super) fn int(key: &'static str, value: &Value) -> Result<u64, RecordError> {
    value.as_u64().ok_or(RecordError::WrongType(key))
}

/// Reads a time.
pub(super) fn time(key: &'static str, value: &Value) -> Result<Time, RecordError> {
    Time::new(int(key, value)?).ok_or(RecordError::BadValue(key))
}

/// Reads an object.
pub(super) fn object<'a>(key: &'static str, value: &'a Value) -> Result<Fields<'a>, RecordError> {
    value
        .as_object()
        .map(Fields)
        .ok_or(RecordError::WrongType(key))
}

/// Reads a string that `parse` accepts.
pub(super) fn parsed<T>(
    parse: impl Fn(&str) -> Option<T>,
) -> impl Fn(&'static str, &Value) -> Result<T, RecordError> {
    move |key, value| parse(text(key, value)?).ok_or(RecordError::BadValue(key))
}

/// Reads an array of strings that `parse` accepts, sorted by their bytes and without repeats.
pub(super) fn sorted<T>(
    parse: impl Fn(&str) -> Option<T>,
) -> impl Fn(&'static str, &Value) -> Result<Vec<T>, RecordError> {
    move |key, value| {
        let items = value.as_array().ok_or(RecordError::WrongType(key))?;
        let mut parsed = Vec::new();
        let mut last: Option<&str> = None;
        for item in items {
            let item = text(key, item)?;
            if last.is_some_and(|last| last >= item) {
                return Err(RecordError::Rule(
                    "the items of a list must be sorted, without repeats",
                ));
            }
            parsed.push(parse(item).ok_or(RecordError::BadValue(key))?);
            last = Some(item);
        }
        Ok(parsed)
    }
}

/// A key and its value, or `None` for a key to leave out.
pub(super) type Entry = (&'static str, Option<Value>);

/// The object of the entries that have a value.
pub(super) fn to_object(entries: impl IntoIterator<Item = Entry>) -> Value {
    let present = entries
        .into_iter()
        .filter_map(|(key, value)| Some((key.to_string(), value?)));
    Value::Object(present.collect())
}

/// The value of a string.
pub(super) fn to_text(text: &str) -> Value {
    Value::Str(text.to_string())
}

/// The value of an array of strings.
pub(super) fn to_array<'a>(items: impl IntoIterator<Item = &'a str>) -> Value {
    Value::Array(items.into_iter().map(to_text).collect())
}
