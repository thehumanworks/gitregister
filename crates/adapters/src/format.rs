//! The transcript formats, how one is recognised, and the one way to read all of them.

use std::fmt;
use std::sync::Arc;

use register_core::ids::SessionKey;
use register_core::json;
use register_core::record::{Prompt, Provider};

use crate::entry::len;
use crate::{AdapterError, Entry, Known, antigravity, claude, codex, generic, pi};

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
    /// A transcript of Antigravity (FORMATS section 5.5). It does not state its session: see [`Known`].
    AntigravityJsonl,
    /// A Pi coding agent session file.
    PiJsonl,
}

impl Format {
    /// Whether a transcript names its session. The ID of any other is given with the file: see [`Known`].
    pub fn states_session(self) -> bool {
        match self {
            Format::GenericJsonl
            | Format::ClaudeCodeJsonl
            | Format::CodexJsonl
            | Format::PiJsonl => true,
            Format::AntigravityJsonl => false,
        }
    }

    /// The name of the format in a manifest.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::GenericJsonl => "generic-jsonl",
            Format::ClaudeCodeJsonl => "claude-code-jsonl",
            Format::CodexJsonl => "codex-jsonl",
            Format::AntigravityJsonl => "antigravity-jsonl",
            Format::PiJsonl => "pi-jsonl",
        }
    }

    /// The format with this name.
    pub fn parse(name: &str) -> Result<Format, AdapterError> {
        [
            Format::GenericJsonl,
            Format::ClaudeCodeJsonl,
            Format::CodexJsonl,
            Format::AntigravityJsonl,
            Format::PiJsonl,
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

/// Whether a file is compressed with zstd, as Codex leaves its older ones. No reader takes it before somebody has unpacked it.
pub fn is_compressed(bytes: &[u8]) -> bool {
    bytes.starts_with(&ZSTD)
}

/// The format of a transcript, by its first lines: the header of the generic format or Pi; or the start of a Codex thread or a
/// step of Antigravity as the first object, or a message of Claude Code, among the first 1,000 lines. The version of the
/// format is not looked at: a newer one is recognised here, and refused with that reason when it is read. A compressed file
/// has none.
pub fn detect(bytes: &[u8], limits: Limits) -> Option<Format> {
    if is_compressed(bytes) {
        None
    } else if generic::is_generic(bytes, limits) {
        Some(Format::GenericJsonl)
    } else if pi::is_pi(bytes, limits) {
        Some(Format::PiJsonl)
    } else if codex::is_codex(bytes, limits) {
        Some(Format::CodexJsonl)
    } else if antigravity::is_antigravity(bytes, limits) {
        Some(Format::AntigravityJsonl)
    } else {
        claude::is_claude(bytes, limits).then_some(Format::ClaudeCodeJsonl)
    }
}

/// Reads a transcript entry by entry.
///
/// It holds a line or two at a time and no entry it has given. A clone goes on from the same place, so a second pass
/// costs time and not memory. For every format but the generic one, `entries` goes over the whole transcript once to find what an entry
/// needs from later lines, such as where the results of tool calls are, and holds a few bytes for each call.
#[derive(Clone)]
pub struct Entries<'a>(Reader<'a>);

#[derive(Clone)]
enum Reader<'a> {
    Generic(generic::Reader<'a>),
    Claude(claude::Reader<'a>),
    Codex(codex::Reader<'a>),
    Antigravity(Box<antigravity::Reader<'a>>),
    Pi(pi::Reader<'a>),
}

/// The entries of a transcript in a `format` that states its session. A compressed file is refused in every format, so that
/// the person is told so also when `detect` finds none.
pub fn entries(format: Format, bytes: &[u8], limits: Limits) -> Result<Entries<'_>, AdapterError> {
    entries_known(format, bytes, limits, Known::default())
}

/// The session key that the header of `entries_known` would give.
pub fn session_known(
    format: Format,
    bytes: &[u8],
    limits: Limits,
    known: Known<'_>,
) -> Result<SessionKey, AdapterError> {
    // For Claude Code the first turn fixes the identity. Indexing the rest of
    // the file adds only a cleaned model to the header. Keep the usual refusal
    // of compressed files, even when a later line looks like a conversation.
    if format == Format::ClaudeCodeJsonl && !is_compressed(bytes) {
        return Ok(claude::initial_header(bytes, limits)?.session);
    }
    let entries = entries_known(format, bytes, limits, known)?;
    Ok(entries.header().session.clone())
}

/// The entries of a transcript in any `format`, with what is known of it from outside its bytes. A format that states its
/// session does not look at that.
pub fn entries_known<'a>(
    format: Format,
    bytes: &'a [u8],
    limits: Limits,
    known: Known<'_>,
) -> Result<Entries<'a>, AdapterError> {
    if is_compressed(bytes) {
        return Err(AdapterError::Compressed);
    }
    let reader = match format {
        Format::GenericJsonl => Reader::Generic(generic::Reader::new(bytes, limits)?),
        Format::ClaudeCodeJsonl => Reader::Claude(claude::Reader::new(bytes, limits)?),
        Format::CodexJsonl => Reader::Codex(codex::Reader::new(bytes, limits)?),
        Format::PiJsonl => Reader::Pi(pi::Reader::new(bytes, limits)?),
        Format::AntigravityJsonl => {
            Reader::Antigravity(Box::new(antigravity::Reader::new(bytes, limits, known)?))
        }
    };
    Ok(Entries(reader))
}

/// The files that the tool calls of a transcript wrote or tried to write, each with the directory that a relative one is
/// in. They are for the exclusion of a session (`register.exclude`): a call that failed, or whose result is missing, can
/// have written the file, and its arguments hold text of the file either way.
///
/// `Entry::files` keeps only link evidence. Here a path counts independently of that decision.
pub fn tried_files<'a>(
    format: Format,
    bytes: &'a [u8],
    limits: Limits,
    known: Known<'a>,
) -> Result<impl Iterator<Item = (String, Option<Arc<str>>)> + 'a, AdapterError> {
    let entries = entries_known(format, bytes, limits, known)?;
    let cwd = entries.header().cwd.clone();
    let claude = (format == Format::ClaudeCodeJsonl)
        .then(|| claude::edits(bytes, limits, cwd.clone()))
        .into_iter()
        .flatten();
    let codex = (format == Format::CodexJsonl).then(|| codex::edits(bytes, limits));
    let antigravity =
        (format == Format::AntigravityJsonl).then(|| antigravity::edits(bytes, limits));
    let pi = (format == Format::PiJsonl).then(|| pi::edits(bytes, limits));
    let own = codex
        .into_iter()
        .flatten()
        .chain(antigravity.into_iter().flatten())
        .chain(pi.into_iter().flatten())
        .map(move |path| (path, cwd.clone()));
    // A generic file already lists edits. Claude Code also reports observed changes of a shell command.
    let use_entries = matches!(format, Format::GenericJsonl | Format::ClaudeCodeJsonl);
    let written = use_entries
        .then_some(entries)
        .into_iter()
        .flatten()
        .filter(move |entry| format == Format::GenericJsonl || entry.shell);
    let written = written.flat_map(|entry| {
        let cwd = entry.cwd;
        let files = entry.files.into_iter();
        files.map(move |path| (path, cwd.clone()))
    });
    Ok(claude.chain(own).chain(written))
}

impl Entries<'_> {
    /// What the transcript says about the whole session.
    pub fn header(&self) -> &Header {
        match &self.0 {
            Reader::Generic(reader) => reader.header(),
            Reader::Claude(reader) => reader.header(),
            Reader::Codex(reader) => reader.header(),
            Reader::Antigravity(reader) => reader.header(),
            Reader::Pi(reader) => reader.header(),
        }
    }

    /// How many of the lines read so far are neither the header nor an entry. For Antigravity a line that ends a call is not
    /// among them (FORMATS section 5.5).
    pub fn other_lines(&self) -> u64 {
        match &self.0 {
            Reader::Generic(reader) => reader.other_lines(),
            Reader::Claude(reader) => reader.other_lines(),
            Reader::Codex(reader) => reader.other_lines(),
            Reader::Antigravity(reader) => reader.other_lines(),
            Reader::Pi(reader) => reader.other_lines(),
        }
    }

    /// Tokens stated so far on lines without an entry.
    pub(crate) fn other_tokens(&self) -> Option<u64> {
        match &self.0 {
            Reader::Antigravity(reader) => reader.other_tokens(),
            Reader::Pi(reader) => reader.other_tokens(),
            Reader::Generic(_) | Reader::Claude(_) | Reader::Codex(_) => None,
        }
    }

    /// The text that the session's title is derived from, and the first prompt that a person typed. None in the generic
    /// format, where the prompts among the entries say both.
    pub(crate) fn began(&self) -> Option<(Option<String>, Option<Prompt>)> {
        let (title, prompt) = match &self.0 {
            Reader::Generic(_) => return None,
            Reader::Claude(reader) => (reader.title(), reader.prompt()),
            Reader::Codex(reader) => (reader.title(), reader.prompt()),
            Reader::Antigravity(reader) => (reader.title(), reader.prompt()),
            Reader::Pi(reader) => (reader.title(), reader.prompt()),
        };
        Some((title.map(str::to_string), prompt.cloned()))
    }

    /// How many tool calls of the transcript are past `Limits::calls`, so that no result was looked for. They are
    /// `pending`, whether they ended or not. Always 0 for a format whose calls have their result in their own line, and for
    /// Antigravity, where a result stands before the next response.
    pub fn unpaired(&self) -> u64 {
        match &self.0 {
            Reader::Generic(_) | Reader::Antigravity(_) => 0,
            Reader::Claude(reader) => reader.unpaired(),
            Reader::Codex(reader) => reader.unpaired(),
            Reader::Pi(reader) => reader.unpaired(),
        }
    }

    /// Whether Pi omitted calls or their arguments from its nested tool records.
    pub(crate) fn incomplete_tools(&self) -> bool {
        matches!(&self.0, Reader::Pi(reader) if reader.incomplete_tools())
    }
}

impl Iterator for Entries<'_> {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        match &mut self.0 {
            Reader::Generic(reader) => reader.next(),
            Reader::Claude(reader) => reader.next(),
            Reader::Codex(reader) => reader.next(),
            Reader::Antigravity(reader) => reader.next(),
            Reader::Pi(reader) => reader.next(),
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
