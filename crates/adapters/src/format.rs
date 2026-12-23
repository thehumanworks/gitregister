//! The transcript formats, how one is recognised, and the one way to read all of them.

use std::fmt;
use std::sync::Arc;

use register_core::ids::SessionKey;
use register_core::json;
use register_core::record::Provider;

use crate::entry::len;
use crate::{AdapterError, Entry, generic};

/// A transcript format that this version reads (FORMATS section 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// The documented format for agents without a reader of their own (FORMATS section 5.1).
    GenericJsonl,
}

impl Format {
    /// The name of the format in a manifest.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::GenericJsonl => "generic-jsonl",
        }
    }

    /// The format with this name.
    pub fn parse(name: &str) -> Result<Format, AdapterError> {
        [Format::GenericJsonl]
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
    /// The shell calls that `facts` lists; it counts those after them.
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

/// The format of a transcript, by its first line. The version of the format is not looked at: a newer one is
/// recognised here, and refused with that reason when it is read.
pub fn detect(bytes: &[u8], limits: Limits) -> Option<Format> {
    generic::is_generic(bytes, limits).then_some(Format::GenericJsonl)
}

/// Reads a transcript entry by entry.
///
/// It holds one line at a time and no entry it has given. A clone goes on from the same place, so a second pass
/// costs time and not memory.
#[derive(Clone)]
pub struct Entries<'a>(generic::Reader<'a>);

/// The entries of a transcript in `format`.
pub fn entries(format: Format, bytes: &[u8], limits: Limits) -> Result<Entries<'_>, AdapterError> {
    match format {
        Format::GenericJsonl => Ok(Entries(generic::Reader::new(bytes, limits)?)),
    }
}

impl Entries<'_> {
    /// What the transcript says about the whole session.
    pub fn header(&self) -> &Header {
        self.0.header()
    }

    /// How many of the lines read so far are neither the header nor an entry.
    pub fn other_lines(&self) -> u64 {
        self.0.other_lines()
    }
}

impl Iterator for Entries<'_> {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        self.0.next()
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
