//! Native Pi JSON Lines sessions (v1 to v3, Pi 1.12). Read the recorded work in file order, including all
//! branches. Compaction and context edits only change what the model sees on later turns.
//!
//! | Field | What it gives |
//! |---|---|
//! | First line: type session, id, timestamp, cwd | Session key and working directory. Version is the file format's, not Pi's |
//! | parentSession | A fork or clone, not a sub-agent. Entries older than the header were copied. They give no link evidence |
//! | session_info.name | Latest title, else first typed prompt |
//! | model_change.modelId | Selected model, when no assistant message says which model replied |
//! | message: id, timestamp | Entry ID and time, falling back to the nested message's Unix milliseconds |
//! | message.role user or assistant: content | String or text blocks joined by LF. The assistant's responseModel or model names the actual model |
//! | assistant content: toolCall | Each id, name and arguments, in order after the text. bash and powershell are shell calls |
//! | toolResult: toolCallId, toolName, content, isError | Outcome, text and end time of the matching call. Only explicit successes give edit and write evidence |
//! | toolResult.nestedCalls.calls | Tools invoked by this call. Each has its own status and arguments, even when the parent failed. Only ok means success. Pi records no individual timestamps, so the enclosing call bounds their times |
//! | edit and write: arguments.path | The file, relative to cwd or absolute. Exclusion sees all attempts, including copied ones |
//! | assistant, toolResult, usage, compaction, branch_summary: usage | totalTokens, else input + output + cacheRead + cacheWrite, once per line |
//!
//! System messages, extension data, user-run shell commands, images and thinking are not conversation entries.

mod index;
mod row;

use std::sync::Arc;
use std::vec::IntoIter;

use register_core::ids::SessionKey;
use register_core::json::Json;
use register_core::record::{Prompt, Provider};

use crate::line::{Lines, Members, value};
use crate::{AdapterError, Entry, Header, Kind, Limits, Moment, Status, Tool};
use index::Index;
use row::{Call, NestedCall, Row};

/// Match the link decision's path bound. A header can be megabytes long and its directory
/// would be copied into each relative edit, also by the capture scope and exclusion checks.
const MAX_CWD: usize = 4096;

struct Session {
    id: String,
    cwd: String,
    timestamp: String,
    fork: bool,
    version: Option<Json>,
}

fn session(lines: &mut Lines<'_>, limits: Limits) -> Option<Session> {
    let line = lines.next().filter(|line| line.number <= limits.lines)?;
    let mut header = Members::of(value(line.bytes, limits).ok()?)?;
    if !header.has_text("type", Some("session")) {
        return None;
    }
    Some(Session {
        id: header.text("id")?,
        cwd: header.text("cwd")?,
        timestamp: header.text("timestamp")?,
        fork: header.text("parentSession").is_some(),
        version: header.take("version"),
    })
}

pub(crate) fn is_pi(bytes: &[u8], limits: Limits) -> bool {
    session(&mut Lines::new(bytes), limits).is_some()
}

/// Whether a Pi session may contain history copied from another working directory.
pub fn pi_fork(bytes: &[u8], limits: Limits) -> bool {
    session(&mut Lines::new(bytes), limits).is_some_and(|session| session.fork)
}

/// Two passes: index the locations of results, then stream entries. At most one line of calls waits for
/// the next iteration. Clones share the index, and a result line can be used by at most one call.
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    header: Header,
    limits: Limits,
    lines: Lines<'a>,
    since: Option<Moment>,
    index: Arc<Index<'a>>,
    position: usize,
    calls: IntoIter<Call>,
    nested: IntoIter<NestedCall>,
    nested_end: Option<Moment>,
    line: u64,
    at: Option<Moment>,
    tokens: Option<u64>,
    other_lines: u64,
    other_tokens: Option<u64>,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], limits: Limits) -> Result<Self, AdapterError> {
        let mut lines = Lines::new(bytes);
        let first = session(&mut lines, limits).ok_or(AdapterError::NoPiSession)?;
        let session = SessionKey::new(&format!("pi:{}", first.id))
            .ok_or(AdapterError::BadValue("Pi session id"))?;
        match first.version {
            None => {} // v1
            Some(Json::Number(n)) if matches!(n.as_str(), "1" | "2" | "3") => {}
            Some(Json::Number(n)) if n != "0" && n.bytes().all(|b| b.is_ascii_digit()) => {
                return Err(AdapterError::Newer);
            }
            _ => return Err(AdapterError::BadValue("version")),
        }
        let since = if first.fork {
            Some(Moment::parse(&first.timestamp).ok_or(AdapterError::BadValue("timestamp"))?)
        } else {
            None
        };
        let index = Index::new(lines.clone(), limits, since)?;
        let provider = Provider::new("pi", Some("pi"), None, index.model.as_deref(), None)
            .map_err(|_| AdapterError::BadValue("model"))?;
        Ok(Reader {
            header: Header {
                session,
                parent: None,
                provider,
                cwd: (first.cwd.len() <= MAX_CWD).then(|| Arc::from(first.cwd)),
            },
            limits,
            lines,
            since,
            index: Arc::new(index),
            position: 0,
            calls: Vec::new().into_iter(),
            nested: Vec::new().into_iter(),
            nested_end: None,
            line: 0,
            at: None,
            tokens: None,
            other_lines: 0,
            other_tokens: None,
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn title(&self) -> Option<&str> {
        self.index.title.as_deref()
    }

    pub fn prompt(&self) -> Option<&Prompt> {
        self.index.prompt.as_ref()
    }

    pub fn other_lines(&self) -> u64 {
        self.other_lines
    }

    pub fn other_tokens(&self) -> Option<u64> {
        self.other_tokens
    }

    pub fn unpaired(&self) -> u64 {
        self.index.left_out
    }

    pub fn incomplete_tools(&self) -> bool {
        self.index.incomplete_tools
    }

    fn entry(&mut self, kind: Kind, id: Option<String>) -> Entry {
        Entry {
            line: self.line,
            id,
            kind,
            at: self.at,
            end: None,
            text: None,
            tool: None,
            files: Vec::new(),
            shell: false,
            cwd: self.header.cwd.clone(),
            tokens: self.tokens.take(),
        }
    }

    fn parent(&mut self, call: Call) -> Entry {
        let outcome = self.index.result(self.position, &call, self.limits);
        self.position = self.position.saturating_add(1);
        let Some(outcome) = outcome else {
            return self.tool(call, Status::Pending, None, None);
        };
        self.nested = outcome.nested.calls.into_iter();
        self.nested_end = outcome.at;
        self.tool(call, outcome.status, outcome.at, outcome.text)
    }

    fn tool(
        &mut self,
        call: Call,
        status: Status,
        end: Option<Moment>,
        result: Option<String>,
    ) -> Entry {
        let path = (status == Status::Success).then(|| edited(&call)).flatten();
        let mut entry = self.entry(Kind::Tool, call.id);
        entry.end = end;
        entry.shell = matches!(call.name.as_str(), "bash" | "powershell");
        if let Some(path) = path {
            entry.files.push(pi_resolve(path, entry.cwd.as_deref()));
        }
        entry.tool = Some(Tool {
            name: Some(call.name),
            args: call.args,
            summary: None,
            result,
            status,
        });
        entry
    }
}

impl Iterator for Reader<'_> {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        loop {
            if let Some(nested) = self.nested.next() {
                let mut entry =
                    self.tool(nested.call, nested.status, self.nested_end, nested.error);
                // Pi reports no individual shell output or times. A failed or unfinished command
                // cannot claim a commit anywhere in the enclosing call's interval.
                entry.shell &= nested.status == Status::Success;
                return Some(entry);
            }
            if let Some(call) = self.calls.next() {
                return Some(self.parent(call));
            }
            let line = self.lines.next()?;
            let row = (line.number <= self.limits.lines)
                .then(|| Row::read(line.bytes, self.limits, self.since))
                .flatten();
            let tokens = match row {
                Some(Row::Message(message)) => {
                    self.line = line.number;
                    self.at = message.at;
                    self.calls = message.calls.into_iter();
                    self.tokens = message.tokens;
                    if message.text.is_some() {
                        let kind = if message.user {
                            Kind::Prompt
                        } else {
                            Kind::Response
                        };
                        let mut entry = self.entry(kind, message.id);
                        entry.text = message.text;
                        return Some(entry);
                    }
                    if self.calls.len() > 0 {
                        continue;
                    }
                    self.tokens.take()
                }
                Some(Row::Usage(n)) => Some(n),
                Some(Row::Result(outcome)) => outcome.tokens,
                _ => None,
            };
            self.other_lines = self.other_lines.saturating_add(1);
            if let Some(n) = tokens {
                self.other_tokens = Some(self.other_tokens.unwrap_or(0).saturating_add(n));
            }
        }
    }
}

/// Exclusion needs every attempted path, even after the pairing limit or in a copied branch.
pub(crate) fn edits(bytes: &[u8], limits: Limits) -> impl Iterator<Item = String> + '_ {
    Lines::new(bytes)
        .skip(1)
        .take_while(move |line| line.number <= limits.lines)
        .filter_map(move |line| match Row::read(line.bytes, limits, None)? {
            Row::Message(message) => Some(message.calls),
            Row::Result(outcome) => Some(
                outcome
                    .nested
                    .calls
                    .into_iter()
                    .map(|one| one.call)
                    .collect(),
            ),
            _ => None,
        })
        .flatten()
        .filter_map(|call| edited(&call))
}

fn edited(call: &Call) -> Option<String> {
    if !matches!(call.name.as_str(), "edit" | "write") {
        return None;
    }
    let path = call.args.as_ref()?.get("path")?.as_str()?;
    // Pi uses fileURLToPath for URLs. An escaped '?' or '#' is part of the name.
    let path = if path.starts_with("file://") {
        path.split(['?', '#']).next()?
    } else {
        path
    };
    Some(crate::file_url::path(path.to_string()))
}

/// Pi uses Node's path.resolve, which removes dot segments before following any symlinks. Leave an
/// unresolved name relative (no link evidence).
pub fn pi_resolve(path: String, cwd: Option<&str>) -> String {
    let base = if path.starts_with('/') {
        ""
    } else if path == "~"
        || path.starts_with("~/")
        || path.starts_with("file://")
        || path.is_empty()
    {
        return path;
    } else if let Some(cwd) = cwd.filter(|cwd| cwd.starts_with('/')) {
        cwd
    } else {
        return path;
    };
    let mut result = String::new();
    for part in base.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => result.truncate(result.rfind('/').unwrap_or(0)),
            name => {
                result.push('/');
                result.push_str(name);
            }
        }
    }
    if result.is_empty() {
        result.push('/');
    }
    result
}
