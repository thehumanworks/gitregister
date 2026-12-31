//! The state file `facts/<session id>`: what the link decision needs of a transcript, so that a commit does not make the
//! drain read the transcript again (REQ-NFR-004).
//!
//! The value has a place for paths, times and hex words, and for one bit of a command. It is made by
//! [`SessionFacts::read`] alone, or read back from its file, and `read` gets the transcript as it is stored: a
//! [`Reader`] is a plain function, so it has nowhere to take the file of the agent program from. This one is a reader:
//!
//! ```
//! use register_core::drain::{Reader, Stated};
//! let _: Reader = |_format, _given, _redacted| None::<Stated>;
//! ```
//!
//! and one that holds on to other bytes is not:
//!
//! ```compile_fail,E0308
//! use register_core::drain::{Reader, Stated};
//! let source = b"the file as it is".to_vec();
//! let _: Reader = |_format, _given, _redacted| (source.len() > 1).then(|| None::<Stated>).flatten();
//! ```

use std::fmt;
use std::sync::Arc;

use register_kernel::canonical::Value;
use register_kernel::redact::Redacted;

use super::state::{self, Parsed, State, StateError, field, object, optional, text};
use crate::capture::Given;
use crate::event::AbsolutePath;
use crate::ids::{SessionKey, SnapshotId, Time};
use crate::link::{self, HexWords};

/// The limits of FORMATS section 6. They are for one file, but for the last, which is for one path.
const MAX_EDITS: usize = 65_536;
const MAX_CALLS: usize = 65_536;
const MAX_WORDS: usize = 65_536;
const MAX_PATH_BYTES: usize = 4096;

/// What a reader finds in a transcript. It can hold text of the transcript, so it has no `Debug`.
#[derive(Clone, Default)]
pub struct Stated {
    /// The session that started this one.
    pub parent: Option<SessionKey>,
    /// The first and the last time, when there is one.
    pub times: Option<(Time, Time)>,
    pub edits: Vec<StatedEdit>,
    /// The tool calls that ran a shell command.
    pub calls: Vec<StatedCall>,
    /// Whether the transcript says more than this.
    pub is_partial: bool,
}

/// A file that a tool call wrote.
#[derive(Clone)]
pub struct StatedEdit {
    /// When the call started, or else when it ended.
    pub at: Option<Time>,
    pub path: String,
}

/// A tool call that ran a shell command.
#[derive(Clone, Default)]
pub struct StatedCall {
    pub start: Option<Time>,
    pub end: Option<Time>,
    pub cwd: Option<Arc<str>>,
    /// The command. Only whether it names a Git command that commits is kept.
    pub command: Option<String>,
    /// The hex words of the output, when there is one.
    pub words: Option<HexWords>,
}

/// Reads a stored transcript in the named format, with what is known of it from elsewhere, or gives none when it is not one.
/// This crate has no readers, so the caller gives one.
pub type Reader = fn(format: &str, given: Given<'_>, transcript: &Redacted) -> Option<Stated>;

/// What the link decision needs to know about one session.
#[derive(Clone, PartialEq, Eq)]
pub struct SessionFacts {
    snapshot: SnapshotId,
    parent: Option<SessionKey>,
    times: Option<(Time, Time)>,
    edits: Vec<Edit>,
    calls: Vec<Call>,
    is_partial: bool,
}

#[derive(Clone, PartialEq, Eq)]
struct Edit {
    at: Option<Time>,
    /// Absolute.
    path: String,
}

#[derive(Clone, PartialEq, Eq)]
struct Call {
    start: Option<Time>,
    end: Option<Time>,
    /// Absolute. Most calls of a session share one.
    cwd: Option<Arc<str>>,
    commits: bool,
    words: HexWords,
}

impl SessionFacts {
    /// The facts of the transcript of `snapshot`, if `read` takes it.
    ///
    /// Where there are more edits, calls or words than the file has room for, the last ones are kept: the next commit
    /// follows them.
    pub fn read(
        snapshot: SnapshotId,
        format: &str,
        given: Given<'_>,
        transcript: &Redacted,
        read: Reader,
    ) -> Option<SessionFacts> {
        let mut stated = read(format, given, transcript)?;
        let spare_edits = stated.edits.len().saturating_sub(MAX_EDITS);
        stated.edits.drain(..spare_edits);
        let spare_calls = stated.calls.len().saturating_sub(MAX_CALLS);
        stated.calls.drain(..spare_calls);
        let mut is_partial = stated.is_partial || spare_edits > 0 || spare_calls > 0;

        let mut edits = Vec::with_capacity(stated.edits.len());
        for StatedEdit { at, path } in stated.edits {
            is_partial |= path.len() > MAX_PATH_BYTES;
            if is_place(&path) {
                edits.push(Edit { at, path });
            }
        }
        let mut calls = Vec::with_capacity(stated.calls.len());
        let mut room = MAX_WORDS;
        for call in stated.calls.into_iter().rev() {
            let cwd = call.cwd;
            is_partial |= cwd.as_ref().is_some_and(|cwd| cwd.len() > MAX_PATH_BYTES);
            let words = call.words.unwrap_or_default();
            let has_room = words.count() <= room;
            is_partial |= words.is_cut() || !has_room;
            // The ID of a commit can be among the words that have no room.
            let names_commits = words.names_commits() && has_room;
            // Made again, because whether an output was cut is said once for the whole file.
            let words = HexWords::from_words(words.iter().take(room));
            let words = words.and_then(|words| with_commits(words, names_commits));
            let words = words.unwrap_or_default();
            room = room.saturating_sub(words.count());
            calls.push(Call {
                start: call.start,
                end: call.end,
                cwd: cwd.filter(|cwd| is_place(cwd)),
                commits: call.command.as_deref().is_some_and(link::commits),
                words,
            });
        }
        calls.reverse();
        Some(SessionFacts {
            snapshot,
            parent: stated.parent,
            times: stated.times,
            edits,
            calls,
            is_partial,
        })
    }

    /// The snapshot whose transcript this was read from. The file is used only while `captured/` names the same one
    /// and is itself of the file as it is (`Captured::is_of`).
    pub fn snapshot(&self) -> &SnapshotId {
        &self.snapshot
    }

    /// The first time in the transcript.
    pub fn first(&self) -> Option<Time> {
        self.times.map(|(first, _)| first)
    }

    /// The last time in the transcript.
    pub fn last(&self) -> Option<Time> {
        self.times.map(|(_, last)| last)
    }

    /// Whether the transcript says more than this, because of a limit.
    pub fn is_partial(&self) -> bool {
        self.is_partial
    }

    /// The absolute paths of the files that the session wrote.
    pub fn edited(&self) -> impl Iterator<Item = &str> {
        self.edits.iter().map(|edit| edit.path.as_str())
    }

    /// Work in a second worktree must be stated by an edit or the directory of a call.
    pub(super) fn work_paths(&self) -> impl Iterator<Item = &str> {
        self.edited()
            .chain(self.calls.iter().filter_map(|call| call.cwd.as_deref()))
    }

    /// The session as the link decision takes it.
    pub fn session(&self) -> link::Session<'_> {
        let edits = self.edits.iter().map(|edit| link::Edit {
            at: edit.at,
            path: &edit.path,
        });
        let calls = self.calls.iter().map(|call| link::Call {
            start: call.start,
            end: call.end,
            cwd: call.cwd.as_deref(),
            commits: call.commits,
            output: Some(&call.words),
        });
        link::Session {
            parent: self.parent.clone(),
            edits: edits.collect(),
            calls: calls.collect(),
            last: self.last(),
        }
    }

    /// The session that started it, if its transcript names one.
    pub fn parent(&self) -> Option<&SessionKey> {
        self.parent.as_ref()
    }

    /// The bytes of the file, or none when the facts are too large to keep. Then the transcript is read again when they
    /// are needed.
    pub fn encode(&self) -> Option<Vec<u8>> {
        state::encode(self)
    }

    /// What the bytes of a file say.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<SessionFacts>, StateError> {
        state::parse(bytes)
    }
}

/// True for an absolute path that a state file has room for.
fn is_place(path: &str) -> bool {
    path.len() <= MAX_PATH_BYTES && AbsolutePath::new(path).is_some()
}

impl State for SessionFacts {
    const TYPE: &'static str = "facts";
    // All that the limits allow would be 268 MiB of paths. This holds the largest numbers of edits, calls and words with
    // paths of a usual length.
    const MAX_BYTES: usize = 32 << 20;

    fn fields(&self) -> Vec<(&'static str, Value)> {
        let time = |time: Time| Value::Int(time.seconds());
        let present = |fields: Vec<(&'static str, Option<Value>)>| {
            let fields = fields.into_iter();
            fields.filter_map(|(key, value)| Some((key, value?)))
        };
        let edits = self.edits.iter().map(|edit| {
            object(present(vec![
                ("at", edit.at.map(time)),
                ("path", Some(text(&edit.path))),
            ]))
        });
        let calls = self.calls.iter().map(|call| {
            object(present(vec![
                ("start", call.start.map(time)),
                ("end", call.end.map(time)),
                ("cwd", call.cwd.as_deref().map(text)),
                ("commits", Some(Value::Bool(call.commits))),
                (
                    "made",
                    call.words.names_commits().then_some(Value::Bool(true)),
                ),
                (
                    "words",
                    Some(Value::Array(call.words.iter().map(text).collect())),
                ),
            ]))
        });
        let fields = vec![
            ("snapshot", Some(text(self.snapshot.as_str()))),
            ("parent", self.parent.as_ref().map(|key| text(key.as_str()))),
            ("first", self.times.map(|(first, _)| time(first))),
            ("last", self.times.map(|(_, last)| time(last))),
            ("partial", Some(Value::Bool(self.is_partial))),
            ("edits", Some(Value::Array(edits.collect()))),
            ("calls", Some(Value::Array(calls.collect()))),
        ];
        present(fields).collect()
    }

    fn read(value: &Value) -> Result<SessionFacts, StateError> {
        let times = match (time(value, "first")?, time(value, "last")?) {
            (None, None) => None,
            (Some(first), Some(last)) if first <= last => Some((first, last)),
            _ => return Err(StateError::BadField("first")),
        };
        let list = |key, limit| {
            let items = field(value, key, Value::as_array)?;
            (items.len() <= limit)
                .then_some(items)
                .ok_or(StateError::BadField(key))
        };
        let edits = list("edits", MAX_EDITS)?.iter().map(read_edit);
        let edits = edits.collect::<Result<_, _>>()?;
        let calls = list("calls", MAX_CALLS)?.iter().map(read_call);
        let calls: Vec<Call> = calls.collect::<Result<_, _>>()?;
        let words = calls.iter().map(|call| call.words.count());
        if words.fold(0, usize::saturating_add) > MAX_WORDS {
            return Err(StateError::BadField("words"));
        }
        Ok(SessionFacts {
            snapshot: field(value, "snapshot", |id| SnapshotId::new(id.as_str()?))?,
            parent: optional(value, "parent", |key| SessionKey::new(key.as_str()?))?,
            times,
            edits,
            calls,
            is_partial: field(value, "partial", Value::as_bool)?,
        })
    }
}

/// The words, said to name the commits that the call made when they do. None when they cannot, because there are none.
fn with_commits(words: HexWords, names_commits: bool) -> Option<HexWords> {
    match names_commits {
        true => words.naming_commits(),
        false => Some(words),
    }
}

fn read_edit(value: &Value) -> Result<Edit, StateError> {
    let path = field(value, "path", |path| {
        path.as_str().filter(|path| is_place(path))
    })?;
    Ok(Edit {
        at: time(value, "at")?,
        path: path.to_string(),
    })
}

fn read_call(value: &Value) -> Result<Call, StateError> {
    let cwd = optional(value, "cwd", |path| {
        path.as_str().filter(|path| is_place(path))
    })?;
    let words = field(value, "words", |words| {
        let words: Option<Vec<&str>> = words.as_array()?.iter().map(Value::as_str).collect();
        HexWords::from_words(words?)
    })?;
    // Absent when it is not true, and in the files of earlier versions.
    let made = optional(value, "made", |made| made.as_bool().filter(|made| *made))?;
    let words = with_commits(words, made.is_some()).ok_or(StateError::BadField("made"))?;
    Ok(Call {
        start: time(value, "start")?,
        end: time(value, "end")?,
        cwd: cwd.map(Arc::from),
        commits: field(value, "commits", Value::as_bool)?,
        words,
    })
}

fn time(value: &Value, key: &'static str) -> Result<Option<Time>, StateError> {
    optional(value, key, |time| Time::new(time.as_u64()?))
}

/// Sizes only: paths and words are text of a transcript.
impl fmt::Debug for SessionFacts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionFacts")
            .field("snapshot", &self.snapshot)
            .field("parent", &self.parent)
            .field("times", &self.times)
            .field("edits", &self.edits.len())
            .field("calls", &self.calls.len())
            .field("is_partial", &self.is_partial)
            .finish()
    }
}
