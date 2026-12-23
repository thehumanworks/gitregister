//! The generic format, version 1 (FORMATS section 5.1): JSON Lines, a header and then one entry per line.

use std::sync::Arc;

use register_core::ids::SessionKey;
use register_core::json::Json;
use register_core::record::Provider;
use register_kernel::names;

use crate::line::{Line, Lines, Members, value};
use crate::{AdapterError, Entry, Header, Kind, Limits, Moment, Status, Tool};

/// True when the first line is a header of this format, of any version.
pub(crate) fn is_generic(bytes: &[u8], limits: Limits) -> bool {
    let mut lines = Lines::new(bytes);
    header_members(&mut lines, limits).is_ok()
}

/// Reads the entries of a transcript in this format.
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    lines: Lines<'a>,
    limits: Limits,
    header: Header,
    other_lines: u64,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], limits: Limits) -> Result<Reader<'a>, AdapterError> {
        let mut lines = Lines::new(bytes);
        let header = header(header_members(&mut lines, limits)?)?;
        Ok(Reader {
            lines,
            limits,
            header,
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
    fn entry(&self, line: Line<'_>) -> Option<Entry> {
        let mut members = Members::of(value(line.bytes, self.limits).ok()?)?;
        let kind = Kind::parse(&members.text("kind")?)?;
        let mut entry = Entry {
            line: line.number,
            id: None,
            kind,
            at: time(&mut members, "at"),
            end: None,
            text: members.text("text"),
            tool: None,
            files: Vec::new(),
            shell: false,
            cwd: members
                .text("cwd")
                .map(Arc::from)
                .or_else(|| self.header.cwd.clone()),
            tokens: members.take("tokens").and_then(|tokens| tokens.as_u64()),
        };
        // These describe a tool call and mean nothing on another kind of line.
        if kind == Kind::Tool {
            entry.end = time(&mut members, "end");
            entry.tool = tool(&mut members);
            entry.files = members.texts("files").collect();
            entry.shell = members.is_true("shell");
        }
        Some(entry)
    }
}

impl Iterator for Reader<'_> {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        loop {
            let line = self.lines.next()?;
            if line.number <= self.limits.lines
                && let Some(entry) = self.entry(line)
            {
                return Some(entry);
            }
            self.other_lines = self.other_lines.saturating_add(1);
        }
    }
}

/// The time of a member: RFC 3339, or integer seconds.
fn time(members: &mut Members, key: &str) -> Option<Moment> {
    match members.take(key)? {
        Json::String(text) => Moment::parse(&text),
        value => Moment::from_seconds(value.as_u64()?),
    }
}

fn tool(members: &mut Members) -> Option<Tool> {
    let mut members = members.object("tool")?;
    Some(Tool {
        name: members.text("name"),
        args: members.take("args"),
        summary: members.text("summary"),
        result: members.text("result"),
        status: members
            .text("status")
            .map_or(Status::Unknown, |word| Status::parse(&word)),
    })
}

/// Reads the first line and gives its members, if it is a header of any version.
fn header_members(lines: &mut Lines<'_>, limits: Limits) -> Result<Members, AdapterError> {
    let line = lines.next().ok_or(AdapterError::Empty)?;
    let header = value(line.bytes, limits).map_err(AdapterError::HeaderNotJson)?;
    Members::of(header)
        .filter(|header| header.has_text("gitregister", Some("transcript")))
        .ok_or(AdapterError::NotAHeader)
}

/// What the members of a header say.
fn header(mut members: Members) -> Result<Header, AdapterError> {
    check_version(&members.take("v").ok_or(AdapterError::MissingKey("v"))?)?;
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
    let mut field = |key| Provider::clean(&members.text(key)?);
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
        cwd: members.text("cwd").map(Arc::from),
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
    match members.take(key) {
        None => Err(AdapterError::MissingKey(key)),
        Some(Json::String(text)) if is_valid(&text) => Ok(text),
        Some(Json::String(_)) => Err(AdapterError::BadValue(key)),
        Some(_) => Err(AdapterError::WrongType(key)),
    }
}
