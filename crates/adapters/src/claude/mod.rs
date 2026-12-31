//! Session files of Claude Code: JSON Lines, one object per line, without a header.
//!
//! Only lines with the `type` `user` or `assistant` carry the conversation. In the file of a main session, one of those
//! with `isSidechain` `true` is a sub-agent's and carries nothing. The fields that are read, and nothing else:
//!
//! | Field | Where it goes |
//! |---|---|
//! | `type` | `user` or `assistant`; a line of any other type is an other line. `custom-title` and `ai-title` state a title |
//! | `customTitle`, `aiTitle` | The title: the last one that a person gave, else the last one that the program made up, else the first prompt that a person typed. That prompt is a fact of its own whatever the title is |
//! | `sessionId`, `uuid` | Both strings: the line can be the first of the conversation. `sessionId` of that line is the session. `uuid` is the ID of a prompt or response |
//! | `isSidechain`, `agentId` | `true` and a string on the first line of the conversation: the file is a sub-agent's, its session is `<sessionId>.<agentId>` and its parent `<sessionId>` |
//! | `entrypoint`, `version` | Of the first line of the conversation: the provider's client and version |
//! | `timestamp` | The time of an entry; on the line of a result, the end of its call |
//! | `cwd` | Of the first line of the conversation: the directory of the session. Of an entry's line: that of the entry |
//! | `isMeta`, `isCompactSummary` | `true`: a user line that nobody typed, so it is no prompt |
//! | `scheduledTaskId`, `textNotTyped` | A string, or `true`: the prompt was not typed by a person, so it is neither the title nor the first prompt. Neither is one that begins with `<` |
//! | `message.model` | Of the last assistant line where it is an identifier: the provider's model |
//! | `message.id` | Assistant lines with the same one are one reply, whose tokens count once |
//! | `message.usage` | `input_tokens` + `output_tokens` + `cache_creation_input_tokens`: the tokens |
//! | `message.content` | A string is one text. In a list, items of these types: |
//! | `text`: `text` | The text of a prompt or response; several are joined with a line feed |
//! | `tool_use`: `id`, `name`, `input` | The ID, name and arguments of a tool call. `Bash` is a shell call |
//! | `input.description` | The summary of a tool call |
//! | `input.file_path` | The file that `Edit`, `Write` or `MultiEdit` wrote |
//! | `input.notebook_path` | The file that `NotebookEdit` wrote |
//! | `tool_result`: `tool_use_id`, `content`, `is_error` | The call that ended, the text of its result, and `failure` when `true` |
//! | `toolUseResult.interrupted` | `true`: the call was `cancelled`, unless it is a `failure` |
//! | `toolUseResult.bashEditDiff` | `changedFiles`, `createdFiles`, `deletedFiles`: the files that a `Bash` call wrote. None when `shared` or `unavailable` is `true`, or `changedFiles` is shorter than `files` and the number `moreFiles` together: it was cut |
//!
//! A line is one entry at most. An assistant line with several items is its first tool call, or else its text.

mod files;
mod index;
mod title;
mod turn;

use std::collections::BTreeSet;
use std::sync::Arc;

use register_core::ids::SessionKey;
use register_core::record::{Prompt, Provider};
use register_kernel::names;
use register_kernel::sha256::digest;

use crate::line::{Line, Lines, Members, value};
use crate::{AdapterError, Entry, Header, Kind, Limits, Moment, Status, Tool};
use index::{Index, Outcome};
use turn::{Item, Speaker, Turn, first_call, text};

pub use files::claude_transcripts;
pub(crate) use files::project_and_below;

/// Explicit file arguments are also present before a result, on failure, past the call limit and
/// beyond the first call of a line. Exclusion sees them all, including sidechain text kept in this file.
pub(crate) fn edits(
    bytes: &[u8],
    limits: Limits,
    cwd: Option<Arc<str>>,
) -> impl Iterator<Item = (String, Option<Arc<str>>)> {
    Lines::new(bytes)
        .take_while(move |line| line.number <= limits.lines)
        .filter_map(move |line| {
            let members = Members::of(value(line.bytes, limits).ok()?)?;
            Turn::of(members, false)
        })
        .filter(|turn| matches!(turn.speaker, Speaker::Assistant))
        .flat_map(move |mut turn| {
            let directory = turn.line.text("cwd").map(Arc::from).or_else(|| cwd.clone());
            turn.items.into_iter().filter_map(move |item| {
                let Item::Call(mut call) = item else {
                    return None;
                };
                let key = file_argument(&call.text("name")?)?;
                let file = call.object("input")?.text(key)?;
                Some((file, directory.clone()))
            })
        })
}

fn file_argument(name: &str) -> Option<&'static str> {
    match name {
        "Edit" | "Write" | "MultiEdit" => Some("file_path"),
        "NotebookEdit" => Some("notebook_path"),
        _ => None,
    }
}

const PROVIDER: &str = "claude-code";
/// How many lines of a file are looked at for the first one of the conversation. In the files that were looked at it
/// was line 22 at the latest.
const HEAD_LINES: usize = 1000;

/// True when the file has a line of the conversation among its first ones.
pub(crate) fn is_claude(bytes: &[u8], limits: Limits) -> bool {
    first_turn(bytes, limits).is_some()
}

/// Reads the entries of a session file.
///
/// A result stands in a later line than its call, so `new` goes over the whole file once and keeps where the result of
/// each call is: a line number and a slice, for at most `Limits::calls` calls. That and one hash for each reply of the
/// model is all that grows with the file. Every line is parsed at most twice, and that of a result once
/// more for each of its calls (`index::RESULTS_IN_LINE`). Clones share the index.
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    lines: Lines<'a>,
    limits: Limits,
    header: Header,
    index: Arc<Index<'a>>,
    /// The replies whose tokens have been counted.
    replies: BTreeSet<[u8; 32]>,
    /// The last directory of an entry that was not that of the header.
    cwd: Option<Arc<str>>,
    other_lines: u64,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], limits: Limits) -> Result<Reader<'a>, AdapterError> {
        let mut header = initial_header(bytes, limits)?;
        let index = Index::new(bytes, limits, header.parent.is_none());
        header.provider = provider(
            header.provider.client(),
            index.model.as_deref(),
            header.provider.version(),
        )?;
        Ok(Reader {
            lines: Lines::new(bytes),
            limits,
            header,
            index: Arc::new(index),
            replies: BTreeSet::new(),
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

    /// How many calls of the file are past the limit, so that no result was looked for.
    pub fn unpaired(&self) -> u64 {
        self.index.left_out
    }

    /// The entry on a line, if there is one.
    fn entry(&mut self, line: Line<'_>) -> Option<Entry> {
        let members = Members::of(value(line.bytes, self.limits).ok()?)?;
        let mut turn = Turn::of(members, self.header.parent.is_none())?;
        let mut entry = Entry {
            line: line.number,
            id: turn.line.text("uuid"),
            kind: Kind::Prompt,
            at: time(&mut turn.line),
            end: None,
            text: None,
            tool: None,
            files: Vec::new(),
            shell: false,
            cwd: None,
            tokens: None,
        };
        match turn.speaker {
            Speaker::User => entry.text = Some(turn.prompt()?),
            Speaker::Assistant => {
                if turn.items.iter().any(|item| matches!(item, Item::Call(_))) {
                    self.add_call(&mut entry, first_call(turn.items)?);
                } else {
                    entry.kind = Kind::Response;
                    entry.text = Some(text(&turn.items)?);
                }
                entry.tokens = self.tokens(&mut turn.message);
            }
        }
        entry.cwd = self.directory(turn.line.text("cwd"));
        Some(entry)
    }

    /// Makes the entry the one of a tool call.
    fn add_call(&self, entry: &mut Entry, mut call: Members) {
        entry.kind = Kind::Tool;
        entry.id = call.text("id");
        let name = call.text("name");
        let args = call.take("input");
        let argument = |key| Some(args.as_ref()?.get(key)?.as_str()?.to_string());
        let summary = argument("description");
        let outcome = self.index.outcome(entry, self.limits).unwrap_or(Outcome {
            end: None,
            result: None,
            status: Status::Pending,
            changed: Vec::new(),
        });
        entry.end = outcome.end;
        entry.shell = name.as_deref() == Some("Bash");
        // The paths were absolute in every file that was looked at. A relative one stays as it is and matches no file
        // of a commit.
        if matches!(outcome.status, Status::Success | Status::Cancelled) {
            entry.files = match name.as_deref() {
                Some("Bash") => outcome.changed,
                other => other
                    .and_then(file_argument)
                    .and_then(argument)
                    .into_iter()
                    .collect(),
            };
        }
        entry.tool = Some(Tool {
            name,
            args,
            summary,
            result: outcome.result,
            status: outcome.status,
        });
    }

    /// What the model processed anew for a reply, on the first line of that reply that is an entry. What it read from
    /// its cache was processed before, and would count a long session many times over.
    fn tokens(&mut self, message: &mut Members) -> Option<u64> {
        let reply = message.text("id")?;
        let mut usage = message.object("usage")?;
        let tokens = [
            "input_tokens",
            "output_tokens",
            "cache_creation_input_tokens",
        ]
        .into_iter()
        .filter_map(|key| usage.take(key)?.as_u64())
        .reduce(u64::saturating_add)?;
        self.replies
            .insert(digest(reply.as_bytes()))
            .then_some(tokens)
    }

    /// The directory of an entry, shared with the header or an entry before where it is the same.
    fn directory(&mut self, stated: Option<String>) -> Option<Arc<str>> {
        let Some(stated) = stated else {
            return self.header.cwd.clone();
        };
        for known in [&self.header.cwd, &self.cwd].into_iter().flatten() {
            if **known == *stated {
                return Some(Arc::clone(known));
            }
        }
        self.cwd = Some(Arc::from(stated));
        self.cwd.clone()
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

/// The time of a line.
fn time(line: &mut Members) -> Option<Moment> {
    Moment::parse(&line.text("timestamp")?)
}

/// The first line of the conversation: its session and its other members.
fn first_turn(bytes: &[u8], limits: Limits) -> Option<(String, Members)> {
    Lines::new(bytes)
        .take(HEAD_LINES)
        .take_while(|line| line.number <= limits.lines)
        .find_map(|line| {
            let members = Members::of(value(line.bytes, limits).ok()?)?;
            let mut members = Turn::of(members, false)?.line;
            members.text("uuid")?;
            Some((members.text("sessionId")?, members))
        })
}

/// What the first line of the conversation says about the session. The model is not known yet.
pub(crate) fn initial_header(bytes: &[u8], limits: Limits) -> Result<Header, AdapterError> {
    let (session, mut line) = first_turn(bytes, limits).ok_or(AdapterError::NoConversation)?;
    let key = |native: &str| SessionKey::new(&[PROVIDER, ":", native].concat());
    let main = key(&session).ok_or(AdapterError::BadValue("sessionId"))?;
    let agent = match line.is_true("isSidechain") {
        true => line.text("agentId"),
        false => None,
    };
    let (session, parent) = match agent {
        None => (main, None),
        Some(agent) => {
            let native = [session.as_str(), ".", &agent].concat();
            let sub = key(&native).filter(|_| names::is_native_id(&agent));
            (sub.ok_or(AdapterError::BadValue("agentId"))?, Some(main))
        }
    };
    let mut field = |key| Provider::clean(&line.text(key)?);
    let (client, version) = (field("entrypoint"), field("version"));
    Ok(Header {
        session,
        parent,
        provider: provider(client.as_deref(), None, version.as_deref())?,
        cwd: line.text("cwd").map(Arc::from),
    })
}

/// The provider with these fields, which are identifiers already.
fn provider(
    client: Option<&str>,
    model: Option<&str>,
    version: Option<&str>,
) -> Result<Provider, AdapterError> {
    Provider::new(PROVIDER, Some(PROVIDER), client, model, version)
        .map_err(|_| AdapterError::BadValue("version"))
}
