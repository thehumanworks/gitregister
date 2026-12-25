//! Transcripts of Antigravity: JSON Lines, one step of a conversation per line, without a header.
//!
//! No line names the conversation, the directory it works in, or the model. The ID, the path and the directory are given with
//! the file ([`Known`]). The fields that are read, and nothing else:
//!
//! | Field | Where it goes |
//! |---|---|
//! | `step_index` | The order of the lines; a line whose number is not higher than that of every earlier line that counted, or that is no whole number from 0 to 2^64 - 1, is an other line. Only a line of a type that is read counts: `USER_INPUT`, `PLANNER_RESPONSE`, `GENERIC`. The ID of an entry is `step-<n>`, of a call `step-<n>-<k>` with `k` from 0 |
//! | `created_at` | The time of the entry. Of a call: its start |
//! | `type`, `source` | Strings, with `step_index` and `created_at` on the first object: the file is one of Antigravity. Beyond that `source` is not read |
//! | `type` `USER_INPUT`: `content` | A prompt. The title and the first prompt of the session are what stands in it between `<USER_REQUEST>` and `</USER_REQUEST>`, when it begins so |
//! | `type` `PLANNER_RESPONSE`: `content` | A response, when it is a string that is not empty |
//! | `tool_calls[]`: `name`, `args` | One call each, in their order, after the response of their line. An item that is no object with a string `name` is no call. `args` is an object, or the JSON of one in a string. With anything else the call has no arguments |
//! | `args.CommandLine` of a call named `run_command` | A shell call with that command. The argument is called `command` in the entry, as every reader calls it |
//! | `args.Path` of a call named `edit_file` | The file that it wrote, when the call was a success. The exclusion looks at the path of every such call, whatever became of it, also on a line that is an other line ([`tried_files`](crate::tried_files)). In a path that the cut file cut the escapes of JSON are read; one that is broken is left away. A relative path stays as it stands: it is no evidence for a link, and `register.exclude` has to see it |
//! | `input_tokens`, `output_tokens` | Their sum, on the response of the line, or on its first call when it has no response. Of a line with neither it counts for the session. `cache_read_tokens` is not read and not part of the sum: it was higher than `input_tokens` on nearly every line |
//! | `type` `GENERIC`: `content`, `error`, `status` | The result of the oldest call that waits for one: its text, or that of the `error` when it has none, `failure` when there is an `error` or the `status` is `ERROR`, else `success`, and its `created_at` as the end of the call |
//! | `type` `ERROR_MESSAGE`, `thinking`, every other `type` | Not read: an other line |
//!
//! `transcript.jsonl` has the value of each argument as JSON in a string, so a path stands in it as `"\"/work/a\""`, and it
//! cuts long ones; `transcript_full.jsonl` has the values themselves. The command and the path are read in both forms.
//!
//! **An assumption.** Nothing in the file says which call a result belongs to. That results come in the order of the calls was
//! read off one conversation, with 81 calls and 81 results, where no response and no prompt came while a call still waited. So
//! a call waits no longer than the next `PLANNER_RESPONSE` or `USER_INPUT` line, and one that such a line finds waiting is
//! `unknown` and ends at its time. One that waits at the end of the file is `unknown` and has no end. When fewer results came
//! than the line of the response has calls, nobody knows whose they are: all of its calls are `unknown`, and the results are
//! other lines, as is a result when no call waits. A call that ended on a line without a time ended at the next time that a
//! line has, or else at the last one before it. Only lines that count are asked for their time.
//!
//! **Limits.** Prompts, responses and calls together are at most as many as a file can have lines. A file with more is refused.

mod call;
mod escapes;
mod index;
mod order;
mod place;
mod times;
mod waiting;

use std::mem;
use std::sync::Arc;
use std::vec::IntoIter;

use register_core::ids::SessionKey;
use register_core::record::{Prompt, Provider};

use crate::line::{Lines, Members, value};
use crate::{AdapterError, Entry, Header, Kind, Known, Limits, Moment, Status, Tool};
use call::Call;
use index::Index;
use order::{Order, Reply, Step, What};
use times::Times;
use waiting::Results;

pub(crate) use call::edits;
pub use place::{client_of_path, full_beside, session_of_path};

const PROVIDER: &str = "antigravity";
/// How many lines of a file are looked at for the first object. It was the first line in both files that were looked at.
const HEAD_LINES: usize = 1000;

/// True when the first object of the file is a step of a conversation.
pub(crate) fn is_antigravity(bytes: &[u8], limits: Limits) -> bool {
    let mut lines = Lines::new(bytes)
        .take(HEAD_LINES)
        .take_while(|line| line.number <= limits.lines);
    let first = lines.find_map(|line| Members::of(value(line.bytes, limits).ok()?));
    first.is_some_and(|mut first| {
        let is_numbered = first
            .take("step_index")
            .is_some_and(|index| index.as_u64().is_some());
        let mut texts = ["type", "source", "created_at"].into_iter();
        is_numbered && texts.all(|key| first.text(key).is_some())
    })
}

/// Reads the entries of a transcript.
///
/// `new` goes over the whole file once. After that the reader is at one line, and for a response with calls it looks ahead
/// for their results, which are kept as slices until the last of these calls was given. Nothing grows with the file. Every
/// line is parsed three times at most, that of a result once more, and in a file where a call ended on a line without a
/// time every line once more. Clones share what was found.
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    lines: Lines<'a>,
    limits: Limits,
    header: Header,
    index: Arc<Index>,
    order: Order,
    times: Times<'a>,
    /// What is left of the response that was read last.
    rest: Option<Rest<'a>>,
    /// How many of the results that come next belong to a call.
    expected: usize,
    other_lines: u64,
    other_tokens: Option<u64>,
}

/// The calls of a line that were not given yet.
#[derive(Clone)]
struct Rest<'a> {
    line: u64,
    step: u64,
    at: Option<Moment>,
    calls: IntoIter<Call>,
    results: Arc<Results<'a>>,
    /// How many were given.
    given: usize,
    /// The tokens of the line, for the next call.
    tokens: Option<u64>,
}

impl<'a> Reader<'a> {
    pub fn new(
        bytes: &'a [u8],
        limits: Limits,
        known: Known<'_>,
    ) -> Result<Reader<'a>, AdapterError> {
        if !is_antigravity(bytes, limits) {
            return Err(AdapterError::NoStep);
        }
        Ok(Reader {
            lines: Lines::new(bytes),
            limits,
            header: header(known)?,
            index: Arc::new(Index::new(bytes, limits)?),
            order: Order::default(),
            times: Times::new(Lines::new(bytes), limits),
            rest: None,
            expected: 0,
            other_lines: 0,
            other_tokens: None,
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    pub fn other_lines(&self) -> u64 {
        self.other_lines
    }

    /// The tokens of the other lines so far that state some: responses without a text and without a call.
    pub fn other_tokens(&self) -> Option<u64> {
        self.other_tokens
    }

    /// The title of the session, as `derive_title` makes one.
    pub fn title(&self) -> Option<&str> {
        self.index.title.as_deref()
    }

    /// The first prompt that a person typed.
    pub fn prompt(&self) -> Option<&Prompt> {
        self.index.prompt.as_ref()
    }

    /// The next call of the response that was read last.
    fn next_call(&mut self) -> Option<Entry> {
        let rest = self.rest.as_mut()?;
        let call = rest.calls.next()?.with_command(self.limits);
        let outcome = rest.results.outcome(rest.given, self.limits);
        let is_success = outcome.status == Status::Success;
        let file = is_success.then(|| call.edited(self.limits)).flatten();
        let entry = Entry {
            line: rest.line,
            id: Some(format!("step-{}-{}", rest.step, rest.given)),
            kind: Kind::Tool,
            at: rest.at,
            end: outcome.end,
            text: None,
            files: file.into_iter().collect(),
            shell: call.is_shell(),
            tool: Some(Tool {
                name: Some(call.name),
                args: call.args,
                summary: None,
                result: outcome.result,
                status: outcome.status,
            }),
            cwd: self.header.cwd.clone(),
            tokens: rest.tokens.take(),
        };
        rest.given = rest.given.saturating_add(1);
        Some(entry)
    }

    /// The entry of a line that has a text.
    fn said(&self, line: u64, step: &Step, kind: Kind, text: String) -> Entry {
        Entry {
            line,
            id: Some(format!("step-{}", step.index)),
            kind,
            at: step.at,
            end: None,
            text: Some(text),
            tool: None,
            files: Vec::new(),
            shell: false,
            cwd: self.header.cwd.clone(),
            tokens: None,
        }
    }

    /// The response of a line, if it has a text. Its calls come next.
    fn reply(&mut self, line: u64, step: &Step, reply: Reply) -> Option<Entry> {
        let Reply {
            text,
            calls,
            mut tokens,
        } = reply;
        if text.is_none() && calls.is_empty() {
            self.pass_over();
            let sum = self.other_tokens.into_iter().chain(tokens);
            self.other_tokens = sum.reduce(u64::saturating_add);
            return None;
        }
        let said = text.map(|text| Entry {
            tokens: tokens.take(),
            ..self.said(line, step, Kind::Response, text)
        });
        if !calls.is_empty() {
            let (lines, order) = (self.lines.clone(), self.order.clone());
            let results = Results::of(calls.len(), lines, order, &mut self.times, self.limits);
            self.expected = results.count();
            self.rest = Some(Rest {
                line,
                step: step.index,
                at: step.at,
                calls: calls.into_iter(),
                results: Arc::new(results),
                given: 0,
                tokens,
            });
        }
        said
    }

    /// Counts a line that is an other line.
    fn pass_over(&mut self) {
        self.other_lines = self.other_lines.saturating_add(1);
    }
}

impl Iterator for Reader<'_> {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        loop {
            if let Some(call) = self.next_call() {
                return Some(call);
            }
            let line = self.lines.next()?;
            let number = line.number;
            let step = match number <= self.limits.lines {
                true => self.order.read(&line, self.limits),
                false => None,
            };
            let Some(mut step) = step else {
                self.pass_over();
                continue;
            };
            match mem::replace(&mut step.what, What::Result) {
                What::Prompt(Some(text)) => {
                    return Some(self.said(number, &step, Kind::Prompt, text));
                }
                What::Reply(reply) => {
                    if let Some(said) = self.reply(number, &step, reply) {
                        return Some(said);
                    }
                }
                // It is part of the entry of its call.
                What::Result if self.expected > 0 => {
                    self.expected = self.expected.saturating_sub(1);
                }
                What::Prompt(None) | What::Result => self.pass_over(),
            }
        }
    }
}

/// What is known of the session, none of which is in the file.
fn header(known: Known<'_>) -> Result<Header, AdapterError> {
    let native = known
        .session
        .map(str::to_string)
        .or_else(|| session_of_path(known.path?))
        .ok_or(AdapterError::NoSession)?;
    let session = SessionKey::new(&[PROVIDER, ":", &native].concat());
    let client = known.path.and_then(client_of_path);
    let provider = Provider::new(PROVIDER, Some(PROVIDER), client, None, None);
    let directory = known.directory.filter(|path| path.starts_with('/'));
    Ok(Header {
        session: session.ok_or(AdapterError::BadSession)?,
        parent: None,
        provider: provider.map_err(|_| AdapterError::BadSession)?,
        cwd: directory.map(Arc::from),
    })
}
