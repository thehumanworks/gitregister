//! Rollout files of Codex: JSON Lines, one object per line with a `type` and a `payload`.
//!
//! The first object of the file is a `session_meta` and states the thread, which is the session. The conversation is stated
//! twice: `response_item` lines are what went to the model and came from it, `event_msg` lines are what happened. The
//! entries are what happened, so the other lines are read only in a file that has no `item_completed` event at all. In the
//! tables, "own lines" are those that are not history of another thread (`subagent_history_start_ordinal` below). The
//! fields that are read, and nothing else:
//!
//! | Field | Where it goes |
//! |---|---|
//! | `type` | `session_meta`, `turn_context`, `event_msg` or `response_item`; a line of any other type is an other line |
//! | `timestamp` | The time of a prompt or response. The end of a call whose item states none, or whose output stands on this line |
//! | `ordinal` | The number of the line, which `subagent_history_start_ordinal` refers to |
//! | **`session_meta`** | Of the first one: |
//! | `payload.id` | The session. A later `session_meta` is an other line, whatever its ID |
//! | `payload.parent_thread_id` | The parent; where it is no string, `payload.source.subagent.thread_spawn.parent_thread_id` |
//! | `payload.subagent_history_start_ordinal` | The program copied history of the thread that started this one into the file. The own lines begin at the first line whose `ordinal` is this number or higher, or at the first `event_msg` whose `payload.turn_id` is not older than the thread, whichever comes first. What stands before gives no entry, model, title or tokens. Without this field every line is the thread's own |
//! | `payload.turn_id` of an `event_msg`, and `payload.id` | For that rule only. Both are UUIDs of version 7, whose first 48 bits are the milliseconds since 1970. When one of them is not, the `ordinal` alone counts. The rule is needed because versions 0.147 to 0.156 can state the number of all lines. It is wrong in one case: when the first turn of the parent began a moment after this thread did, that turn is taken for this thread's own, and its prompt stands in both sessions |
//! | `payload.originator`, `payload.cli_version` | The provider's client and version |
//! | `payload.cwd` | The directory of the session, and of each entry but a command |
//! | `payload.timestamp` | When the file begins. Only for a thread with several files: the order in which they are joined |
//! | `payload.thread_source` | `guardian_review`: nobody typed the prompts of this thread |
//! | **`turn_context`** | |
//! | `payload.model` | On the last own line where it is an identifier: the provider's model |
//! | **`event_msg`** | By `payload.type`: |
//! | `task_started`: `turn_attribution.turn_trigger` | `guardian_review`, `app_update_resume`, `resume_interrupted_task` or `plugin_onboarding`: nobody typed the prompts of this turn, so none is the title or the first prompt. Neither is one that begins with `<` |
//! | `token_count`: `info.total_token_usage.total_tokens` | An event with the same number as the own one before it repeats that one and does not count |
//! | `token_count`: `info.last_token_usage` | `input_tokens` − `cached_input_tokens` + `output_tokens`, summed over the own events: the tokens of the session. They stand on the last response, or without a response on the last entry |
//! | `item_completed`: `started_at_ms`, `completed_at_ms` | The start and the end of a call |
//! | `item_completed`: `item.type`, `item.id` | What happened, by the rows below, and the ID of the entry; an item of any other type is an other line |
//! | `UserMessage`, `AgentMessage`: `content` | A prompt, a response: the `text` of its items of the type `text` or `Text`, joined with a line feed |
//! | `CommandExecution`: `command` | A shell call named `shell`. The words are joined with spaces, in single quotes where a shell needs them |
//! | `cwd` | Of a `CommandExecution`: its directory. A `file:` URL, which becomes the path |
//! | `status`, `exit_code` | `failure` for `failed` or an exit code that is not 0, `success` for `completed` or the exit code 0 |
//! | `aggregated_output` | Of a `CommandExecution`: its result |
//! | `duration`: `secs`, `nanos` | How long before its end a call began that has no `started_at_ms` |
//! | `FileChange`: `changes` | A call named `apply_patch`. When its `status` is `completed`, the keys and each `move_path` are the files that it wrote |
//! | `stdout`, `stderr` | Of a `FileChange`: its result |
//! | `McpToolCall`: `server`, `tool`, `arguments` | A call named `<server>.<tool>`, and its arguments |
//! | `result.content`, `result.isError`, `error.message` | Of an `McpToolCall`: the text of its result, `failure` when `true`, and the result when there is no text |
//! | **`response_item`** | Only in a file without `item_completed`. By `payload.type`: |
//! | `message`: `id`, `role`, `content` | A prompt for the `role` `user`, a response for `assistant`: the texts as above, of the types `input_text` and `output_text` |
//! | `internal_chat_message_metadata_passthrough.content_item_kinds` | One word for each item of `content`. Of a prompt only those with `user.text` count: the program wrote the others |
//! | `function_call`, `custom_tool_call`: `call_id`, `name`, `arguments`, `input` | A call that is no evidence for a link: nothing says whether it ran a shell or what it wrote. `arguments` is JSON in a string |
//! | `function_call_output`, `custom_tool_call_output`: `call_id`, `output` | The call that ended, and its result: a text, or a list of items as above. The status is `unknown` |

mod files;
mod index;
mod item;
mod parts;
mod sent;
mod shell;

use std::sync::Arc;

use register_core::ids::SessionKey;
use register_core::json::Json;
use register_core::record::{Prompt, Provider};

use crate::line::{Line, Lines, Members, value};
use crate::{AdapterError, Entry, Header, Kind, Limits, Moment};
use index::Index;

pub use files::codex_transcripts;
pub(crate) use files::{DAY, ENDINGS, names_of_day};
pub use parts::{CodexPart, CodexPartsError, codex_join, codex_order};

const PROVIDER: &str = "codex";
/// For exclusion a patch can hold private text even when there is no completed item. The stored
/// transcript can include both representations and copied history. None of this creates link evidence.
pub(crate) fn edits(bytes: &[u8], limits: Limits) -> impl Iterator<Item = String> {
    Lines::new(bytes)
        .take_while(move |line| line.number <= limits.lines)
        .filter_map(move |line| Record::of(line, limits))
        .filter_map(move |mut record| {
            if record.is_event("item_completed") || record.is_event("item_started") {
                let tool = item::entry(&mut record)?.tool?;
                return (tool.name.as_deref() == Some("apply_patch")).then(|| item::files(&tool));
            }
            if !record.is("response_item") {
                return None;
            }
            let tool = sent::entry(&mut record, limits)?.tool?;
            if tool.name.as_deref() != Some("apply_patch") {
                return None;
            }
            let mut files = item::files(&tool);
            let args = tool.args.as_ref()?;
            let text = args
                .as_str()
                .or_else(|| args.get("input")?.as_str())
                .or_else(|| args.get("patch")?.as_str());
            if let Some(text) = text {
                let headers = [
                    "*** Add File: ",
                    "*** Update File: ",
                    "*** Delete File: ",
                    "*** Move to: ",
                ];
                for line in text.lines() {
                    let path = headers.iter().find_map(|header| line.strip_prefix(header));
                    if let Some(path) = path.filter(|path| !path.is_empty()) {
                        files.push(path.to_string());
                    }
                }
            }
            Some(files)
        })
        .flatten()
}

/// How many lines of a file are looked at for the first object. It was the first line in every file that was looked at.
const HEAD_LINES: usize = 1000;

/// True when the first object of the file states a thread.
pub(crate) fn is_codex(bytes: &[u8], limits: Limits) -> bool {
    first_meta(bytes, limits).is_some()
}

/// Reads the entries of a rollout file.
///
/// What an entry needs from later lines is not much: whether the file has items at all, where the history of another thread
/// ends, and which response is the last. So `new` goes over the whole file once, and every line is parsed twice. Only for a
/// file without items it keeps where the output of each call is, a line number and a slice for at most `Limits::calls`
/// calls, and the line of an output is parsed once more. Nothing else grows with the file. Clones share the index.
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    lines: Lines<'a>,
    limits: Limits,
    header: Header,
    /// The line of the header.
    first: u64,
    index: Arc<Index<'a>>,
    /// The last directory of an entry that was not that of the header.
    cwd: Option<Arc<str>>,
    other_lines: u64,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], limits: Limits) -> Result<Reader<'a>, AdapterError> {
        let mut meta = first_meta(bytes, limits).ok_or(AdapterError::NoThread)?;
        let mut header = header(&mut meta)?;
        let index = Index::new(bytes, limits, &mut meta);
        header.provider = provider(
            header.provider.client(),
            index.model.as_deref(),
            header.provider.version(),
        )?;
        Ok(Reader {
            lines: Lines::new(bytes),
            limits,
            header,
            first: meta.line,
            index: Arc::new(index),
            cwd: None,
            other_lines: 0,
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn other_lines(&self) -> u64 {
        self.other_lines
    }

    /// The title of the session, as `derive_title` makes one.
    pub fn title(&self) -> Option<&str> {
        self.index.title.as_deref()
    }

    /// The first prompt that a person typed, also when the title is another text.
    pub fn prompt(&self) -> Option<&Prompt> {
        self.index.prompt.as_ref()
    }

    /// How many calls of the file are past the limit, so that no output was looked for.
    pub fn unpaired(&self) -> u64 {
        self.index.left_out
    }

    /// The entry on a line, if there is one.
    fn entry(&mut self, line: Line<'_>) -> Option<Entry> {
        if line.number < self.index.own_from {
            return None;
        }
        let mut record = Record::of(line, self.limits)?;
        let mut entry = record.entry(self.index.has_items, self.limits)?;
        self.index.add_output(&mut entry, self.limits);
        if let Some((line, tokens)) = self.index.tokens
            && line == entry.line
        {
            entry.tokens = Some(tokens);
        }
        entry.cwd = self.directory(entry.cwd);
        Some(entry)
    }

    /// The directory of an entry, shared with the header or an entry before where it is the same.
    fn directory(&mut self, stated: Option<Arc<str>>) -> Option<Arc<str>> {
        let Some(stated) = stated else {
            return self.header.cwd.clone();
        };
        for known in [&self.header.cwd, &self.cwd].into_iter().flatten() {
            if *known == stated {
                return Some(Arc::clone(known));
            }
        }
        self.cwd = Some(stated);
        self.cwd.clone()
    }
}

impl Iterator for Reader<'_> {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        loop {
            let line = self.lines.next()?;
            if line.number == self.first {
                continue;
            }
            if line.number <= self.limits.lines
                && let Some(entry) = self.entry(line)
            {
                return Some(entry);
            }
            self.other_lines = self.other_lines.saturating_add(1);
        }
    }
}

/// A line of the file that is an object.
struct Record {
    number: u64,
    kind: Option<String>,
    at: Option<Moment>,
    ordinal: Option<u64>,
    payload: Members,
}

impl Record {
    fn of(line: Line<'_>, limits: Limits) -> Option<Record> {
        let mut members = Members::of(value(line.bytes, limits).ok()?)?;
        Some(Record {
            number: line.number,
            kind: members.text("type"),
            at: members.text("timestamp").and_then(|at| Moment::parse(&at)),
            ordinal: members.take("ordinal").and_then(|number| number.as_u64()),
            payload: members.object("payload").unwrap_or_default(),
        })
    }

    fn is(&self, kind: &str) -> bool {
        self.kind.as_deref() == Some(kind)
    }

    /// True for an event of this type.
    fn is_event(&self, event: &str) -> bool {
        self.is("event_msg") && self.payload.has_text("type", Some(event))
    }

    /// The entry on this line, if there is one, without what only the index knows. Its directory is `None` when the line
    /// states none.
    fn entry(&mut self, has_items: bool, limits: Limits) -> Option<Entry> {
        if has_items {
            self.is_event("item_completed").then_some(())?;
            item::entry(self)
        } else {
            self.is("response_item").then_some(())?;
            sent::entry(self, limits)
        }
    }

    /// An entry of this line that says nothing yet.
    fn blank(&self, kind: Kind) -> Entry {
        Entry {
            line: self.number,
            id: None,
            kind,
            at: self.at,
            end: None,
            text: None,
            tool: None,
            files: Vec::new(),
            shell: false,
            cwd: None,
            tokens: None,
        }
    }
}

/// The texts in a content, joined with a line feed. A string is short for one text. `None` when there is none.
fn text(content: Option<Json>) -> Option<String> {
    let of_item = |item| {
        let mut item = Members::of(item)?;
        let kind = item.text("type")?;
        let is_text = matches!(
            kind.as_str(),
            "text" | "Text" | "input_text" | "output_text"
        );
        item.text("text").filter(|_| is_text)
    };
    match content? {
        Json::String(text) => Some(text),
        Json::Array(items) => {
            let texts: Vec<String> = items.into_iter().filter_map(of_item).collect();
            (!texts.is_empty()).then(|| texts.join("\n"))
        }
        _ => None,
    }
}

/// The object that states the thread.
struct Meta {
    line: u64,
    id: String,
    /// The other members of its payload.
    payload: Members,
}

/// The first object of the file, if it states a thread.
fn first_meta(bytes: &[u8], limits: Limits) -> Option<Meta> {
    let mut lines = Lines::new(bytes)
        .take(HEAD_LINES)
        .take_while(|line| line.number <= limits.lines);
    let mut record = lines.find_map(|line| Record::of(line, limits))?;
    let id = record
        .payload
        .text("id")
        .filter(|_| record.is("session_meta"))?;
    Some(Meta {
        line: record.number,
        id,
        payload: record.payload,
    })
}

/// What the first object says about the session. The model is not known yet.
fn header(meta: &mut Meta) -> Result<Header, AdapterError> {
    let key = |native: &str| SessionKey::new(&[PROVIDER, ":", native].concat());
    let session = key(&meta.id).ok_or(AdapterError::BadValue("id"))?;
    let spawned_by = |payload: &mut Members| {
        let mut source = payload.object("source")?.object("subagent")?;
        source.object("thread_spawn")?.text("parent_thread_id")
    };
    let payload = &mut meta.payload;
    let parent = payload.text("parent_thread_id");
    let parent = match parent.or_else(|| spawned_by(payload)) {
        None => None,
        Some(native) => {
            let parent = key(&native).filter(|parent| *parent != session);
            Some(parent.ok_or(AdapterError::BadValue("parent_thread_id"))?)
        }
    };
    let mut field = |key| Provider::clean(&payload.text(key)?);
    let (client, version) = (field("originator"), field("cli_version"));
    Ok(Header {
        session,
        parent,
        provider: provider(client.as_deref(), None, version.as_deref())?,
        cwd: payload.text("cwd").map(Arc::from),
    })
}

/// The provider with these fields, which are identifiers already.
fn provider(
    client: Option<&str>,
    model: Option<&str>,
    version: Option<&str>,
) -> Result<Provider, AdapterError> {
    Provider::new(PROVIDER, Some(PROVIDER), client, model, version)
        .map_err(|_| AdapterError::BadValue("cli_version"))
}
