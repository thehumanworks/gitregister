//! From a transcript file to what may be stored of it (ARCHITECTURE section 5.3, steps 2 to 4).

use std::collections::BTreeSet;
use std::fmt;

use register_kernel::redact::Redacted;

use super::{Neutral, Part, Rules, scope};
use crate::hashed::Hashed;
use crate::ids::{SessionKey, Time};
use crate::json::{self, Json};
use crate::record::{
    Prompt, Provider, RecordError, Scope, SessionParts, Stats, StatsParts, TranscriptInfo,
    derive_title,
};
use crate::redaction::{Found, Options, RedactionError, redact_transcript};

/// The most places of changed files that the scope is decided by. A session with more counts as one that worked elsewhere.
const MAX_PLACES: usize = 100_000;

/// A transcript file.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    /// Its absolute path.
    pub path: &'a str,
    pub bytes: &'a [u8],
    /// The size of the file at `path`: that of `bytes`, unless there are `parts`.
    pub size: u64,
    /// The other files when `bytes` are several files joined, in the order in which they are joined.
    pub parts: &'a [Part],
    /// When it was changed last. This is the end of a session whose transcript has no time (FORMATS section 3.3).
    pub modified: Time,
    /// The same in nanoseconds, if the next capture may know the file by it: see [`super::settled`].
    pub settled: Option<u64>,
    /// The name of its format.
    pub format: &'a str,
    /// The session that it says it is of, before anything was redacted.
    pub session: &'a SessionKey,
    /// The directory that the session worked in, when somebody else than the transcript says it: see [`Given`].
    pub directory: Option<&'a str>,
    /// Whether the session had a directory outside the repository that the transcript does not name. Then its scope is
    /// `Mixed`, whatever the transcript shows.
    pub is_outside: bool,
}

/// What a transcript may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes, before redaction and after it: `register.maxTranscriptBytes`.
    pub bytes: usize,
    /// The most lines (FORMATS section 5).
    pub lines: u64,
    /// The limits for one line.
    pub line: json::Limits,
}

/// What a capture depends on beside the file.
#[derive(Clone, Copy)]
pub struct Settings<'a> {
    pub rules: &'a Rules,
    pub limits: Limits,
    /// The absolute paths of the worktrees of the repository. They are compared with the names in the transcript as they
    /// are written; see [`Prepared::decide_scope`].
    pub worktrees: &'a [String],
}

/// What a transcript says about its session. It holds text of the transcript, so it has no `Debug`.
#[derive(Clone)]
pub struct Facts {
    pub session: SessionKey,
    /// True when the transcript does not name its session, so that this is the one of [`Given`]. Redaction did not go over
    /// that, so `prepare` does.
    pub is_session_given: bool,
    /// The session that started this one. None when the transcript states none.
    pub parent: Option<SessionKey>,
    pub provider: Provider,
    /// The first and the last time, when there is one.
    pub times: Option<(Time, Time)>,
    pub prompts: u64,
    pub responses: u64,
    pub tools: u64,
    pub tokens: Option<u64>,
    /// The directories that the session worked in.
    pub directories: Vec<String>,
    /// Whether it worked in others too, which are not listed.
    pub has_more_directories: bool,
    /// The files that it changed.
    pub files: Vec<String>,
    /// Whether it changed others too, or can have, which are not listed.
    pub has_more_files: bool,
    /// The text that the title is derived from: a title that the transcript states, or its first prompt.
    pub title: Option<String>,
    /// How the session began: of the first prompt that a person typed, also when the title is another text.
    pub prompt: Option<Prompt>,
}

/// What is known of a transcript from outside its bytes, for a format that does not state it (FORMATS section 5.5). It has
/// no `Debug`, because a path is private.
#[derive(Clone, Copy)]
pub struct Given<'a> {
    /// The session that the capture is of. The facts must name the same one.
    pub session: &'a SessionKey,
    /// The absolute path of the file.
    pub path: Option<&'a str>,
    /// The directory that the session worked in.
    pub directory: Option<&'a str>,
}

/// Why a reader has no facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// It is no transcript of the format, or the session cannot be told.
    NoTranscript,
    /// It has more lines than this, or as many entries (FORMATS section 5.5).
    TooManyLines { limit: u64 },
}

/// Reads the facts of a transcript in the named format, or says why there are none. This crate has no readers, so the
/// caller gives one. It is a function and not a closure so that it cannot hold the transcript as it was before
/// redaction.
pub type Reader =
    fn(format: &str, given: Given<'_>, transcript: &Redacted) -> Result<Facts, Unread>;

/// Why a transcript is not captured, as a whole (REQ-STORE-005). It holds nothing of the transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Redaction(RedactionError),
    TooManyLines {
        limit: u64,
    },
    /// After redaction the transcript does not name the session, or the one that started it, any more.
    NameRedacted,
    /// What it says does not fit in a record.
    Record(RecordError),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Redaction(error) => write!(f, "{error}"),
            Refusal::TooManyLines { limit } => write!(
                f,
                "the transcript has more than {limit} lines and is not stored; split it into several sessions"
            ),
            Refusal::NameRedacted => write!(
                f,
                "redaction changes the first line of the transcript so that it does not name its session or its parent any more, and the transcript is not stored; the parent, the session ID or the provider holds a secret, so write another ID in the file, or in the name of the folder that the ID comes from"
            ),
            Refusal::Record(error) => write!(
                f,
                "what the transcript says about its session cannot be recorded, so it is not stored: {error}"
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// A transcript that may be stored, and all that a manifest says about it but for the snapshots that it replaces.
///
/// There is no other way to make one than [`prepare`].
pub struct Prepared<'a> {
    pub(super) source: Source<'a>,
    pub(super) rules: Option<String>,
    pub(super) transcript: Hashed,
    pub(super) parts: SessionParts,
    pub(super) title: Option<String>,
    pub(super) prompt: Option<Prompt>,
    found: Vec<Found>,
    directories: Vec<String>,
    /// Where the files are that it changed.
    files: Vec<String>,
    /// Whether it worked at more places than these.
    has_more: bool,
}

/// Shows sizes only.
impl fmt::Debug for Prepared<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prepared")
            .field("source", &self.source.bytes.len())
            .field("transcript", self.transcript())
            .field("found", &self.found.len())
            .finish_non_exhaustive()
    }
}

impl Prepared<'_> {
    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.parts.session
    }

    /// The transcript as it is stored.
    pub fn transcript(&self) -> &Redacted {
        self.transcript.text()
    }

    /// The same with its digest.
    pub fn hashed(&self) -> &Hashed {
        &self.transcript
    }

    /// One entry for each marker that redaction wrote, by line.
    pub fn found(&self) -> &[Found] {
        &self.found
    }

    /// The directories that the session worked in, as the stored transcript names them.
    pub fn directories(&self) -> &[String] {
        &self.directories
    }

    /// The absolute paths at which the files that the session changed can be. A relative path is here once for each
    /// directory of the session, because the facts do not say in which of them it was changed.
    pub fn files(&self) -> &[String] {
        &self.files
    }

    /// Decides the scope again, by where the session really worked. The transcript only has names, and a symbolic link
    /// gives one place several. This crate cannot look, so the caller hands in what [`Prepared::directories`] and
    /// [`Prepared::files`] are without any link, and the worktrees and the places that say nothing likewise. A session that
    /// worked at more places than are listed stays `Mixed`.
    pub fn decide_scope(
        &mut self,
        directories: &[String],
        files: &[String],
        worktrees: &[String],
        neutral: &Neutral,
    ) {
        self.parts.scope = scope_of(directories, files, self.has_more, worktrees, neutral);
    }

    /// Whether the session worked in this repository only.
    pub fn scope(&self) -> Scope {
        self.parts.scope
    }

    /// The size of the transcript as it is stored.
    pub fn bytes(&self) -> u64 {
        self.parts.transcript.bytes()
    }
}

/// Redacts a transcript and lets `read` say what the result tells about the session.
pub fn prepare<'a>(
    source: Source<'a>,
    settings: &Settings<'_>,
    read: Reader,
) -> Result<Prepared<'a>, Refusal> {
    let Limits { bytes, lines, line } = settings.limits;
    let options = Options {
        custom: settings.rules.custom(),
        max_bytes: bytes,
        line,
    };
    let redacted = redact_transcript(source.bytes, &options).map_err(Refusal::Redaction)?;
    if redacted.lines > lines {
        return Err(Refusal::TooManyLines { limit: lines });
    }
    let transcript = redacted.transcript;
    let given = Given {
        session: source.session,
        path: Some(source.path),
        directory: source.directory,
    };
    let facts = match read(source.format, given, &transcript) {
        Ok(facts) if facts.session == *source.session => facts,
        // The source was a transcript of that session.
        Ok(_) | Err(Unread::NoTranscript) => return Err(Refusal::NameRedacted),
        Err(Unread::TooManyLines { limit }) => return Err(Refusal::TooManyLines { limit }),
    };
    if facts.is_session_given && !is_kept(facts.session.native(), &options) {
        return Err(Refusal::NameRedacted);
    }

    let (started, ended) = match facts.times {
        Some((started, ended)) => (Some(started), ended),
        None => (None, source.modified),
    };
    let count = |number: usize| u64::try_from(number).unwrap_or(u64::MAX);
    let stats = Stats::new(StatsParts {
        prompts: facts.prompts,
        responses: facts.responses,
        tools: facts.tools,
        // Not the count of the redacted value: that forgets the markers that made a text line into a JSON line.
        redactions: count(redacted.found.len()),
        tokens: facts.tokens,
    })
    .map_err(Refusal::Record)?;
    let transcript = Hashed::new(transcript);
    let bytes = count(transcript.as_bytes().len());
    let info =
        TranscriptInfo::new(bytes, source.format, transcript.sha256()).map_err(Refusal::Record)?;
    let places = places(&facts.files, &facts.directories);
    let has_more =
        source.is_outside || facts.has_more_directories || facts.has_more_files || places.is_none();
    let files = places.unwrap_or_default();
    let neutral = Neutral::default();
    let scope = scope_of(
        &facts.directories,
        &files,
        has_more,
        settings.worktrees,
        &neutral,
    );
    Ok(Prepared {
        source,
        rules: settings.rules.digest().map(str::to_string),
        parts: SessionParts {
            session: facts.session,
            parent: facts.parent,
            provider: facts.provider,
            started,
            ended,
            stats,
            transcript: info,
            replaces: Vec::new(),
            scope,
        },
        title: facts.title.as_deref().and_then(derive_title),
        prompt: facts.prompt,
        transcript,
        found: redacted.found,
        directories: facts.directories,
        files,
        has_more,
    })
}

/// Whether redaction leaves this ID as it is, as a string of a transcript.
fn is_kept(native: &str, options: &Options<'_>) -> bool {
    let line = json::write(&Json::String(native.to_string()));
    let options = Options {
        // The limit is that of the transcript, which this is not.
        max_bytes: usize::MAX,
        ..*options
    };
    let redacted = redact_transcript(line.as_bytes(), &options);
    redacted.is_ok_and(|redacted| redacted.found.is_empty())
}

/// [`scope`] of a session that may have worked at more places than these.
fn scope_of(
    directories: &[String],
    files: &[String],
    has_more: bool,
    worktrees: &[String],
    neutral: &Neutral,
) -> Scope {
    match has_more {
        true => Scope::Mixed,
        false => scope(directories, files, worktrees, neutral),
    }
}

/// The absolute paths at which `files` can be, each once: a relative one in each of the directories. None when there are
/// more than [`MAX_PLACES`].
fn places(files: &[String], directories: &[String]) -> Option<Vec<String>> {
    let files: BTreeSet<&str> = files.iter().map(String::as_str).collect();
    let mut places = BTreeSet::new();
    for file in files {
        if file.starts_with('/') {
            places.insert(file.to_string());
        } else {
            for directory in directories {
                places.insert(format!("{directory}/{file}"));
                if places.len() > MAX_PLACES {
                    return None;
                }
            }
        }
    }
    (places.len() <= MAX_PLACES).then(|| places.into_iter().collect())
}
