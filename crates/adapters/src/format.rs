//! The transcript formats, how one is recognised, and the one way to read all of them.

use std::fmt;
use std::sync::Arc;

use register_core::ids::SessionKey;
use register_core::json;
use register_core::record::{Prompt, Provider};

use crate::entry::len;
use crate::{AdapterError, Entry, claude, codex, generic};

/// How a file begins that is compressed with zstd (RFC 8878, section 3.1.1).
const ZSTD: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// A transcript format that this version reads (FORMATS section 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// The documented format for agents without a reader of their own (FORMATS section 5.1).
    GenericJsonl,
    /// A session file of Claude Code (FORMATS section 5.3).
    ClaudeCodeJsonl,
    /// A rollout file of Codex (FORMATS section 5.4).
    CodexJsonl,
}

impl Format {
    /// The name of the format in a manifest.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::GenericJsonl => "generic-jsonl",
            Format::ClaudeCodeJsonl => "claude-code-jsonl",
            Format::CodexJsonl => "codex-jsonl",
        }
    }

    /// The format with this name.
    pub fn parse(name: &str) -> Result<Format, AdapterError> {
        [
            Format::GenericJsonl,
            Format::ClaudeCodeJsonl,
            Format::CodexJsonl,
        ]
        .into_iter()
        .find(|format| format.as_str() == name)
        .ok_or(AdapterError::UnsupportedFormat)
    }
}

/// What a reader does not go beyond. A line past the first two limits is text, and no entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The length and the depth of a line.
    pub line: json::Limits,
    /// The lines of a file, the header among them.
    pub lines: u64,
    /// The edits that `facts` lists; it counts those after them.
    pub edits: usize,
    /// The shell calls that `facts` lists; it counts those after them. Also the tool calls whose results a reader looks
    /// for, where a result does not stand in the line of its call.
    pub calls: usize,
    /// The directories that `facts` lists.
    pub directories: usize,
}

impl Limits {
    /// The limits of FORMATS section 5, and those of the lists of facts.
    pub const TRANSCRIPT: Limits = Limits {
        line: json::Limits::TRANSCRIPT_LINE,
        lines: 1_000_000,
        edits: 100_000,
        calls: 100_000,
        directories: 10_000,
    };
}

/// What a transcript says about the whole session.
#[derive(Clone, PartialEq, Eq)]
pub struct Header {
    pub session: SessionKey,
    /// The session that started this one, when the transcript states it.
    pub parent: Option<SessionKey>,
    /// The agent program, as the identifiers that a record can hold (FORMATS section 3.3).
    pub provider: Provider,
    /// The directory that the session started in.
    pub cwd: Option<Arc<str>>,
}

impl fmt::Debug for Header {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Header")
            .field("session", &self.session)
            .field("parent", &self.parent)
            .field("provider", &self.provider)
            .field("cwd", &len(&self.cwd))
            .finish()
    }
}

/// The format of a transcript, by its first lines: the header of the generic format; or the start of a Codex thread as the
/// first object, or a message of Claude Code, among the first 1,000 lines. The version of the format is not looked at: a
/// newer one is recognised here, and refused with that reason when it is read. A compressed file has none.
pub fn detect(bytes: &[u8], limits: Limits) -> Option<Format> {
    if bytes.starts_with(&ZSTD) {
        None
    } else if generic::is_generic(bytes, limits) {
        Some(Format::GenericJsonl)
    } else if codex::is_codex(bytes, limits) {
        Some(Format::CodexJsonl)
    } else {
        claude::is_claude(bytes, limits).then_some(Format::ClaudeCodeJsonl)
    }
}

/// Reads a transcript entry by entry.
///
/// It holds a line or two at a time and no entry it has given. A clone goes on from the same place, so a second pass
/// costs time and not memory. For Claude Code and Codex, `entries` goes over the whole transcript once to find what an entry
/// needs from later lines, such as where the results of tool calls are, and holds a few bytes for each call.
#[derive(Clone)]
pub struct Entries<'a>(Reader<'a>);

#[derive(Clone)]
enum Reader<'a> {
    Generic(generic::Reader<'a>),
    Claude(claude::Reader<'a>),
    Codex(codex::Reader<'a>),
}

/// The entries of a transcript in `format`. A compressed file is refused in every format, so that the person is told so
/// also when `detect` finds none.
pub fn entries(format: Format, bytes: &[u8], limits: Limits) -> Result<Entries<'_>, AdapterError> {
    if bytes.starts_with(&ZSTD) {
        return Err(AdapterError::Compressed);
    }
    let reader = match format {
        Format::GenericJsonl => Reader::Generic(generic::Reader::new(bytes, limits)?),
        Format::ClaudeCodeJsonl => Reader::Claude(claude::Reader::new(bytes, limits)?),
        Format::CodexJsonl => Reader::Codex(codex::Reader::new(bytes, limits)?),
    };
    Ok(Entries(reader))
}

impl Entries<'_> {
    /// What the transcript says about the whole session.
    pub fn header(&self) -> &Header {
        match &self.0 {
            Reader::Generic(reader) => reader.header(),
            Reader::Claude(reader) => reader.header(),
            Reader::Codex(reader) => reader.header(),
        }
    }

    /// How many of the lines read so far are neither the header nor an entry.
    pub fn other_lines(&self) -> u64 {
        match &self.0 {
            Reader::Generic(reader) => reader.other_lines(),
            Reader::Claude(reader) => reader.other_lines(),
            Reader::Codex(reader) => reader.other_lines(),
        }
    }

    /// The text that the session's title is derived from, and the first prompt that a person typed. None in the generic
    /// format, where the prompts among the entries say both.
    pub(crate) fn began(&self) -> Option<(Option<String>, Option<Prompt>)> {
        let (title, prompt) = match &self.0 {
            Reader::Generic(_) => return None,
            Reader::Claude(reader) => (reader.title(), reader.prompt()),
            Reader::Codex(reader) => (reader.title(), reader.prompt()),
        };
        Some((title.map(str::to_string), prompt.cloned()))
    }

    /// How many tool calls of the transcript are past `Limits::calls`, so that no result was looked for. They are
    /// `pending`, whether they ended or not. Always 0 for a format whose calls have their result in their own line.
    pub fn unpaired(&self) -> u64 {
        match &self.0 {
            Reader::Generic(_) => 0,
            Reader::Claude(reader) => reader.unpaired(),
            Reader::Codex(reader) => reader.unpaired(),
        }
    }
}

impl Iterator for Entries<'_> {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        match &mut self.0 {
            Reader::Generic(reader) => reader.next(),
            Reader::Claude(reader) => reader.next(),
            Reader::Codex(reader) => reader.next(),
        }
    }
}

impl fmt::Debug for Entries<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entries")
            .field("header", self.header())
            .field("other_lines", &self.other_lines())
            .finish_non_exhaustive()
    }
}
