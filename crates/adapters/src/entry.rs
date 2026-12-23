//! What a person sees of a session: prompts, tool calls and responses.
//!
//! These types hold what the transcript says, which is private. Their `Debug` shows lines, kinds, times and
//! lengths, so that a log or a failed assertion does not give it away.

use std::fmt;
use std::sync::Arc;

use register_core::json::Json;

use crate::Moment;

/// One entry of a transcript.
#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    /// The line of the file, from 1.
    pub line: u64,
    /// The entry's own ID, in a format that has them.
    pub id: Option<String>,
    pub kind: Kind,
    /// When it happened. For a tool call, when it started.
    pub at: Option<Moment>,
    /// When a tool call finished.
    pub end: Option<Moment>,
    pub text: Option<String>,
    /// What a tool call says about itself.
    pub tool: Option<Tool>,
    /// The paths that a tool call wrote, as the transcript has them; the format asks for absolute ones.
    pub files: Vec<String>,
    /// True for a tool call that ran a shell command.
    pub shell: bool,
    /// The working directory: the entry's own, else that of the session. It is shared, because a transcript can
    /// have a million entries and a hostile one a directory of megabytes.
    pub cwd: Option<Arc<str>>,
    /// The tokens that this entry used.
    pub tokens: Option<u64>,
}

/// What an entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Prompt,
    Tool,
    Response,
}

impl Kind {
    /// The word for the kind, in the generic format and in the view.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Prompt => "prompt",
            Kind::Tool => "tool",
            Kind::Response => "response",
        }
    }

    /// The kind with this word, if there is one.
    pub fn parse(word: &str) -> Option<Kind> {
        [Kind::Prompt, Kind::Tool, Kind::Response]
            .into_iter()
            .find(|kind| kind.as_str() == word)
    }
}

/// How a tool call ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    Success,
    Failure,
    Cancelled,
    /// The transcript does not say, or says something else.
    Unknown,
}

impl Status {
    /// The word for the status, in the generic format and in the view.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Pending => "pending",
            Status::Success => "success",
            Status::Failure => "failure",
            Status::Cancelled => "cancelled",
            Status::Unknown => "unknown",
        }
    }

    /// The status with this word, `Unknown` for any other word.
    pub fn parse(word: &str) -> Status {
        [
            Status::Pending,
            Status::Success,
            Status::Failure,
            Status::Cancelled,
        ]
        .into_iter()
        .find(|status| status.as_str() == word)
        .unwrap_or(Status::Unknown)
    }
}

/// A tool call.
#[derive(Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: Option<String>,
    /// Any JSON, as the transcript has it.
    pub args: Option<Json>,
    pub summary: Option<String>,
    pub result: Option<String>,
    pub status: Status,
}

/// The length of a text that is not shown.
pub(crate) fn len(text: &Option<impl AsRef<str>>) -> Option<usize> {
    text.as_ref().map(|text| text.as_ref().len())
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry")
            .field("line", &self.line)
            .field("id", &len(&self.id))
            .field("kind", &self.kind)
            .field("at", &self.at)
            .field("end", &self.end)
            .field("text", &len(&self.text))
            .field("tool", &self.tool)
            .field("files", &self.files.len())
            .field("shell", &self.shell)
            .field("cwd", &len(&self.cwd))
            .field("tokens", &self.tokens)
            .finish()
    }
}

impl fmt::Debug for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tool")
            .field("name", &len(&self.name))
            .field("args", &self.args.is_some())
            .field("summary", &len(&self.summary))
            .field("result", &len(&self.result))
            .field("status", &self.status)
            .finish()
    }
}
