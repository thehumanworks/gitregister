//! Lines of JSON, and the members of the objects on them: what every reader of JSON Lines needs.

use std::mem;

use register_core::json::{self, Json, JsonError};

use crate::Limits;

/// A line with its line feed, and its number from 1.
pub(crate) struct Line<'a> {
    pub number: u64,
    pub bytes: &'a [u8],
}

/// The lines of a file, as redaction sees them: no line starts after the last line feed.
#[derive(Clone)]
pub(crate) struct Lines<'a> {
    rest: &'a [u8],
    number: u64,
}

impl<'a> Lines<'a> {
    pub fn new(bytes: &'a [u8]) -> Lines<'a> {
        Lines {
            rest: bytes,
            number: 0,
        }
    }
}

impl<'a> Iterator for Lines<'a> {
    type Item = Line<'a>;

    fn next(&mut self) -> Option<Line<'a>> {
        let bytes = self.rest.split_inclusive(|byte| *byte == b'\n').next()?;
        self.rest = self.rest.get(bytes.len()..).unwrap_or_default();
        self.number = self.number.saturating_add(1);
        Some(Line {
            number: self.number,
            bytes,
        })
    }
}

/// The value of a line. JSON allows the line feed, and the carriage return before it, as whitespace.
pub(crate) fn value(line: &[u8], limits: Limits) -> Result<Json, JsonError> {
    json::parse(line.strip_suffix(b"\n").unwrap_or(line), limits.line)
}

/// The members of an object, which are taken out one by one. Of two with one name the first counts.
#[derive(Default)]
pub(crate) struct Members(Vec<(String, Json)>);

impl Members {
    /// The members of `value`, if it is an object.
    pub fn of(value: Json) -> Option<Members> {
        match value {
            Json::Object(members) => Some(Members(members)),
            _ => None,
        }
    }

    /// True when a member is exactly this string.
    pub fn has_text(&self, key: &str, text: Option<&str>) -> bool {
        let member = self.0.iter().find(|(name, _)| name == key);
        text.is_some() && member.and_then(|(_, value)| value.as_str()) == text
    }

    pub fn take(&mut self, key: &str) -> Option<Json> {
        let (_, value) = self.0.iter_mut().find(|(name, _)| name == key)?;
        Some(mem::replace(value, Json::Null))
    }

    /// The text of a member that is a string.
    pub fn text(&mut self, key: &str) -> Option<String> {
        match self.take(key)? {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn is_true(&mut self, key: &str) -> bool {
        self.take(key) == Some(Json::Bool(true))
    }

    /// The members of a member that is an object.
    pub fn object(&mut self, key: &str) -> Option<Members> {
        Members::of(self.take(key)?)
    }

    /// The strings of a member that is a list; anything else in it is passed over.
    pub fn texts(&mut self, key: &str) -> impl Iterator<Item = String> + use<> {
        let items = match self.take(key) {
            Some(Json::Array(items)) => items,
            _ => Vec::new(),
        };
        items.into_iter().filter_map(|item| match item {
            Json::String(text) => Some(text),
            _ => None,
        })
    }
}
