//! The generic format, version 1 (FORMATS section 5.1): JSON Lines, a header and then one entry per line.

use std::mem;
use std::slice::SplitInclusive;
use std::sync::Arc;

use register_core::ids::SessionKey;
use register_core::json::{self, Json};
use register_core::record::Provider;
use register_kernel::names;

use crate::{AdapterError, Entry, Header, Kind, Limits, Moment, Status, Tool};

/// True when the first line is a header of this format, of any version.
pub(crate) fn is_generic(bytes: &[u8], limits: Limits) -> bool {
    let mut lines = split(bytes);
    header_members(&mut lines, limits).is_ok()
}

/// Reads the entries of a transcript in this format.
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    lines: Lines<'a>,
    limits: Limits,
    header: Header,
    /// The number of the line read last.
    line: u64,
    other_lines: u64,
}

type Lines<'a> = SplitInclusive<'a, u8, fn(&u8) -> bool>;

/// The lines, each with its line feed, as redaction sees them: no line starts after the last line feed.
fn split(bytes: &[u8]) -> Lines<'_> {
    bytes.split_inclusive(|byte| *byte == b'\n')
}

/// The value of a line. JSON allows the line feed, and the carriage return before it, as whitespace.
fn value(line: &[u8], limits: Limits) -> Result<Json, json::JsonError> {
    json::parse(line.strip_suffix(b"\n").unwrap_or(line), limits.line)
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], limits: Limits) -> Result<Reader<'a>, AdapterError> {
        let mut lines = split(bytes);
        let header = header(header_members(&mut lines, limits)?)?;
        Ok(Reader {
            lines,
            limits,
            header,
            line: 1,
            other_lines: 0,
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn other_lines(&self) -> u64 {
        self.other_lines
    }

    /// The entry on a line, if there is one.
    fn entry(&self, line: &[u8]) -> Option<Entry> {
        let Ok(Json::Object(mut members)) = value(line, self.limits) else {
            return None;
        };
        let kind = Kind::parse(&text(&mut members, "kind")?)?;
        let mut entry = Entry {
            line: self.line,
            id: None,
            kind,
            at: time(&mut members, "at"),
            end: None,
            text: text(&mut members, "text"),
            tool: None,
            files: Vec::new(),
            shell: false,
            cwd: text(&mut members, "cwd")
                .map(Arc::from)
                .or_else(|| self.header.cwd.clone()),
            tokens: take(&mut members, "tokens").and_then(|tokens| tokens.as_u64()),
        };
        // These describe a tool call and mean nothing on another kind of line.
        if kind == Kind::Tool {
            entry.end = time(&mut members, "end");
            entry.tool = tool(&mut members);
            entry.files = files(&mut members);
            entry.shell = take(&mut members, "shell") == Some(Json::Bool(true));
        }
        Some(entry)
    }
}

impl Iterator for Reader<'_> {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        loop {
            let line = self.lines.next()?;
            self.line = self.line.saturating_add(1);
            if self.line <= self.limits.lines
                && let Some(entry) = self.entry(line)
            {
                return Some(entry);
            }
            self.other_lines = self.other_lines.saturating_add(1);
        }
    }
}

type Members = Vec<(String, Json)>;

/// Takes the value of the first member named `key` out of an object, as `Json::get` finds it.
fn take(members: &mut Members, key: &str) -> Option<Json> {
    let (_, value) = members.iter_mut().find(|(name, _)| name == key)?;
    Some(mem::replace(value, Json::Null))
}

/// The text of a member that is a string.
fn text(members: &mut Members, key: &str) -> Option<String> {
    match take(members, key)? {
        Json::String(text) => Some(text),
        _ => None,
    }
}

/// The time of a member: RFC 3339, or integer seconds.
fn time(members: &mut Members, key: &str) -> Option<Moment> {
    match take(members, key)? {
        Json::String(text) => Moment::parse(&text),
        value => Moment::from_seconds(value.as_u64()?),
    }
}

fn tool(members: &mut Members) -> Option<Tool> {
    let Json::Object(mut members) = take(members, "tool")? else {
        return None;
    };
    Some(Tool {
        name: text(&mut members, "name"),
        args: take(&mut members, "args"),
        summary: text(&mut members, "summary"),
        result: text(&mut members, "result"),
        status: text(&mut members, "status").map_or(Status::Unknown, |word| Status::parse(&word)),
    })
}

/// The strings of the list `files`; anything else in it is passed over.
fn files(members: &mut Members) -> Vec<String> {
    let Some(Json::Array(items)) = take(members, "files") else {
        return Vec::new();
    };
    let path = |item| match item {
        Json::String(path) => Some(path),
        _ => None,
    };
    items.into_iter().filter_map(path).collect()
}

/// Reads the first line and gives its members, if it is a header of any version.
fn header_members(lines: &mut Lines<'_>, limits: Limits) -> Result<Members, AdapterError> {
    let line = lines.next().ok_or(AdapterError::Empty)?;
    let header = value(line, limits).map_err(AdapterError::HeaderNotJson)?;
    let is_header = header.get("gitregister").and_then(Json::as_str) == Some("transcript");
    match header {
        Json::Object(members) if is_header => Ok(members),
        _ => Err(AdapterError::NotAHeader),
    }
}

/// What the members of a header say.
fn header(mut members: Members) -> Result<Header, AdapterError> {
    check_version(&take(&mut members, "v").ok_or(AdapterError::MissingKey("v"))?)?;
    let provider = name(&mut members, "provider", names::is_provider)?;
    let session = name(&mut members, "session", names::is_native_id)?;
    let key = |native: &str| SessionKey::new(&[provider.as_str(), ":", native].concat());
    let session = key(&session).ok_or(AdapterError::BadValue("session"))?;
    let parent = match name(&mut members, "parent", names::is_native_id) {
        Err(AdapterError::MissingKey(_)) => None,
        native => {
            let parent = key(&native?).filter(|parent| *parent != session);
            Some(parent.ok_or(AdapterError::BadValue("parent"))?)
        }
    };
    let mut field = |key| Provider::clean(&text(&mut members, key)?);
    let provider = Provider::new(
        &provider,
        field("agent").as_deref(),
        field("client").as_deref(),
        field("model").as_deref(),
        field("version").as_deref(),
    )
    .map_err(|_| AdapterError::BadValue("provider"))?;
    Ok(Header {
        session,
        parent,
        provider,
        cwd: text(&mut members, "cwd").map(Arc::from),
    })
}

/// Fails unless the version is 1. A newer one may be a number that no integer type holds.
fn check_version(version: &Json) -> Result<(), AdapterError> {
    match version {
        Json::Number(text) if text == "1" => Ok(()),
        Json::Number(text) if text == "0" => Err(AdapterError::BadValue("v")),
        Json::Number(text) if text.bytes().all(|byte| byte.is_ascii_digit()) => {
            Err(AdapterError::Newer)
        }
        _ => Err(AdapterError::WrongType("v")),
    }
}

/// The string at a key that must be there and that `is_valid` accepts.
fn name(
    members: &mut Members,
    key: &'static str,
    is_valid: fn(&str) -> bool,
) -> Result<String, AdapterError> {
    match take(members, key) {
        None => Err(AdapterError::MissingKey(key)),
        Some(Json::String(text)) if is_valid(&text) => Ok(text),
        Some(Json::String(_)) => Err(AdapterError::BadValue(key)),
        Some(_) => Err(AdapterError::WrongType(key)),
    }
}
