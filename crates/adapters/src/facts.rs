//! What capture and the link decision need to know about a session, in one pass over its transcript.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use register_core::ids::{SessionKey, Time};
use register_core::json::Json;
use register_core::link::HexWords;
use register_core::record::{Prompt, Provider, derive_prompt};
use register_kernel::limits::MAX_INT;

use crate::entry::len;
use crate::{
    AdapterError, Entry, Format, Header, Kind, Known, Limits, Moment, Status, Tool, entries_known,
};

/// What a transcript says about its session.
///
/// Facts are only as clean as the bytes that they were read from: a title, or anything else that is stored or
/// shown, needs the facts of the redacted transcript.
///
/// Times are whole seconds, as those of records and commits are. A time after the last one that a record can hold
/// (in the year 5138) counts as none.
#[derive(Clone, PartialEq, Eq)]
pub struct Facts {
    pub session: SessionKey,
    /// The session that started this one, when the transcript states it.
    pub parent: Option<SessionKey>,
    /// The agent program, as the identifiers that a record can hold.
    pub provider: Provider,
    /// The directory of the header.
    pub cwd: Option<Arc<str>>,
    /// `None` when no entry has a time. Then the caller has to know when the session ended (FORMATS section 3.3).
    pub times: Option<Times>,
    pub prompts: u64,
    pub responses: u64,
    pub tools: u64,
    /// The sum over all entries, at most the largest integer of a record. `None` when no entry states any.
    pub tokens: Option<u64>,
    /// The lines after the header that are not entries: of another kind, not JSON, or beyond the limits.
    pub other_lines: u64,
    pub edits: Bounded<Edit>,
    /// The tool calls that ran a shell command.
    pub calls: Bounded<Call>,
    /// The directories that the session worked in, sorted: those of the header and of the entries, not those of
    /// edited files. What was left out is a number of entries, not of directories.
    pub directories: Bounded<Arc<str>>,
    /// The tool calls whose result was not looked for (`Entries::unpaired`). What they wrote is not among the edits.
    pub unpaired: u64,
    /// The agent omitted tool calls or their arguments, so its file edits may be incomplete.
    pub incomplete_tools: bool,
    /// The text that the title is derived from: that of the first prompt, or a title that the transcript states.
    pub title: Option<String>,
    /// How the session began: the first prompt that a person typed and that has any text, also when the title is another
    /// text.
    pub prompt: Option<Prompt>,
}

impl Facts {
    /// True when a list has less than the transcript says, because of a limit.
    pub fn is_partial(&self) -> bool {
        self.unpaired > 0
            || self.incomplete_tools
            || self.edits.left_out > 0
            || self.calls.left_out > 0
            || self.directories.left_out > 0
            || self.calls.items.iter().any(Call::is_cut)
    }
}

/// The first and the last time in a transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Times {
    pub started: Time,
    /// Not before `started`.
    pub ended: Time,
}

/// A list with a limit, and how many items there were after it was full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bounded<T> {
    pub items: Vec<T>,
    pub left_out: u64,
}

impl<T> Bounded<T> {
    fn new() -> Bounded<T> {
        Bounded {
            items: Vec::new(),
            left_out: 0,
        }
    }

    fn push(&mut self, item: T, limit: usize) {
        if self.items.len() < limit {
            self.items.push(item);
        } else {
            self.left_out = self.left_out.saturating_add(1);
        }
    }
}

/// A file that a tool call wrote.
#[derive(Clone, PartialEq, Eq)]
pub struct Edit {
    /// When the call started, or else when it finished.
    pub at: Option<Time>,
    /// The path as the transcript has it; the format asks for an absolute one.
    pub path: String,
}

/// A tool call that ran a shell command.
#[derive(Clone, PartialEq, Eq)]
pub struct Call {
    pub start: Option<Time>,
    /// When it finished. A call without a result ends with the next prompt after it, if that has a time: by then every
    /// earlier call is over.
    pub end: Option<Time>,
    pub cwd: Option<Arc<str>>,
    /// The string `command` of the arguments.
    pub command: Option<String>,
    /// Of the output only what the link decision looks at. `None` when the call has no result.
    pub output: Option<HexWords>,
}

impl Call {
    /// True when the output has more words than were kept.
    fn is_cut(&self) -> bool {
        self.output.as_ref().is_some_and(HexWords::is_cut)
    }
}

/// The facts of a transcript in a `format` that states its session.
pub fn facts(format: Format, bytes: &[u8], limits: Limits) -> Result<Facts, AdapterError> {
    facts_known(format, bytes, limits, Known::default())
}

/// The facts of a transcript in any `format`, with what is known of it from outside its bytes.
pub fn facts_known(
    format: Format,
    bytes: &[u8],
    limits: Limits,
    known: Known<'_>,
) -> Result<Facts, AdapterError> {
    let mut entries = entries_known(format, bytes, limits, known)?;
    let mut sum = Sum::new(entries.header(), limits);
    for entry in &mut entries {
        sum.add(entry);
    }
    sum.add_tokens(entries.other_tokens());
    let mut facts = sum.finish();
    facts.other_lines = entries.other_lines();
    facts.unpaired = entries.unpaired();
    facts.incomplete_tools = entries.incomplete_tools();
    if let Some(began) = entries.began() {
        (facts.title, facts.prompt) = began;
    }
    Ok(facts)
}

/// The facts of the entries so far.
struct Sum {
    limits: Limits,
    facts: Facts,
    directories: BTreeSet<Arc<str>>,
    /// Where in the list the calls without a result since the last prompt are.
    open: Vec<usize>,
}

impl Sum {
    fn new(header: &Header, limits: Limits) -> Sum {
        let mut sum = Sum {
            limits,
            facts: Facts {
                session: header.session.clone(),
                parent: header.parent.clone(),
                provider: header.provider.clone(),
                cwd: header.cwd.clone(),
                times: None,
                prompts: 0,
                responses: 0,
                tools: 0,
                tokens: None,
                other_lines: 0,
                edits: Bounded::new(),
                calls: Bounded::new(),
                directories: Bounded::new(),
                unpaired: 0,
                incomplete_tools: false,
                title: None,
                prompt: None,
            },
            directories: BTreeSet::new(),
            open: Vec::new(),
        };
        if let Some(cwd) = &header.cwd {
            sum.add_directory(cwd);
        }
        sum
    }

    fn add(&mut self, entry: Entry) {
        let [at, end] = [entry.at, entry.end].map(|time| time.and_then(Moment::time));
        for time in [at, end].into_iter().flatten() {
            self.add_time(time);
        }
        if let Some(cwd) = &entry.cwd {
            // Most entries share the directory of the header, which is in the list. Its text can be megabytes long,
            // so it is not compared for each of them.
            let header = self.facts.cwd.as_ref();
            if !header.is_some_and(|header| Arc::ptr_eq(header, cwd)) {
                self.add_directory(cwd);
            }
        }
        self.add_tokens(entry.tokens);
        let facts = &mut self.facts;
        for path in entry.files {
            let edit = Edit {
                at: at.or(end),
                path,
            };
            facts.edits.push(edit, self.limits.edits);
        }
        if entry.shell {
            if entry.end.is_none() && !has_result(entry.tool.as_ref()) {
                self.open.push(facts.calls.items.len());
            }
            let (args, result) = entry
                .tool
                .map_or((None, None), |tool| (tool.args, tool.result));
            let command = args.as_ref().and_then(|args| args.get("command"));
            let call = Call {
                start: at,
                end,
                cwd: entry.cwd,
                command: command.and_then(Json::as_str).map(str::to_string),
                output: result.as_deref().map(HexWords::of),
            };
            facts.calls.push(call, self.limits.calls);
        }
        let count = match entry.kind {
            Kind::Prompt => {
                for index in self.open.drain(..) {
                    if let Some(call) = facts.calls.items.get_mut(index) {
                        call.end = at;
                    }
                }
                if facts.prompt.is_none() {
                    facts.prompt = entry.text.as_deref().and_then(derive_prompt);
                }
                if facts.prompts == 0 {
                    facts.title = entry.text;
                }
                &mut facts.prompts
            }
            Kind::Tool => &mut facts.tools,
            Kind::Response => &mut facts.responses,
        };
        *count = count.saturating_add(1);
    }

    fn add_tokens(&mut self, tokens: Option<u64>) {
        if let Some(tokens) = tokens {
            let sum = self.facts.tokens.unwrap_or(0).saturating_add(tokens);
            self.facts.tokens = Some(sum.min(MAX_INT));
        }
    }

    fn add_time(&mut self, time: Time) {
        let times = self.facts.times.get_or_insert(Times {
            started: time,
            ended: time,
        });
        times.started = times.started.min(time);
        times.ended = times.ended.max(time);
    }

    fn add_directory(&mut self, path: &Arc<str>) {
        if self.directories.contains(path) {
            return;
        }
        if self.directories.len() < self.limits.directories {
            self.directories.insert(Arc::clone(path));
        } else {
            let left_out = &mut self.facts.directories.left_out;
            *left_out = left_out.saturating_add(1);
        }
    }

    fn finish(mut self) -> Facts {
        self.facts.directories.items = self.directories.into_iter().collect();
        self.facts
    }
}

/// True when a tool call says how it ended, or what came of it.
fn has_result(tool: Option<&Tool>) -> bool {
    tool.is_some_and(|tool| {
        tool.result.is_some() || !matches!(tool.status, Status::Pending | Status::Unknown)
    })
}

impl fmt::Debug for Facts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Facts")
            .field("session", &self.session)
            .field("parent", &self.parent)
            .field("provider", &self.provider)
            .field("cwd", &len(&self.cwd))
            .field("times", &self.times)
            .field("prompts", &self.prompts)
            .field("responses", &self.responses)
            .field("tools", &self.tools)
            .field("tokens", &self.tokens)
            .field("other_lines", &self.other_lines)
            .field("edits", &self.edits.items.len())
            .field("calls", &self.calls.items.len())
            .field("directories", &self.directories.items.len())
            .field("unpaired", &self.unpaired)
            .field("incomplete_tools", &self.incomplete_tools)
            .field("is_partial", &self.is_partial())
            .field("title", &len(&self.title))
            .field("prompt", &self.prompt)
            .finish()
    }
}

impl fmt::Debug for Edit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Edit")
            .field("at", &self.at)
            .field("path", &self.path.len())
            .finish()
    }
}

impl fmt::Debug for Call {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Call")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("cwd", &len(&self.cwd))
            .field("command", &len(&self.command))
            .field("output", &self.output)
            .finish()
    }
}
