//! The event files of FORMATS section 6: what a hook leaves for the drain, as values that hold only valid parts.
//!
//! A hook builds an [`Event`] and writes its bytes to a file named by an [`EventName`]; the drain gives those bytes to
//! [`parse`]. Every event that can be built has a file that `parse` reads back as the same event.

mod name;
mod parts;

use std::collections::BTreeMap;
use std::fmt;

use register_kernel::canonical::{self, DecodeError, Value};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names;

use crate::ids::{CommitId, SessionKey, Time};
use crate::marker::Markers;
use crate::record;
pub use name::EventName;
pub use parts::{AbsolutePath, Pairs, Phase, RemoteName, Updates};

/// A commit was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub at: Time,
    pub commit: CommitId,
    /// The top directory of the worktree that the commit was made in.
    pub worktree: AbsolutePath,
    /// Those of the committing process.
    pub markers: Markers,
}

/// Git replaced commits by others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewrite {
    pub at: Time,
    pub worktree: AbsolutePath,
    pub how: record::Rewrite,
    pub pairs: Pairs,
}

/// The most workspaces Antigravity can name in one hook call (FORMATS section 6).
pub const MAX_WORKSPACES: usize = 8;

/// An agent program said that a session began, finished a turn or ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub at: Time,
    pub session: SessionKey,
    pub phase: Phase,
    pub transcript: AbsolutePath,
    /// The only directory, or the smallest workspace of one repository.
    pub cwd: AbsolutePath,
    /// The rest of the workspaces in the same call, sorted strictly after `cwd` (D107).
    pub also: Vec<AbsolutePath>,
    /// Whether the agent's hook named, for the same conversation, a directory that is not in this repository.
    pub is_outside: bool,
}

impl Session {
    /// Every directory the hook named in this repository, in byte order.
    pub fn directories(&self) -> impl Iterator<Item = &AbsolutePath> {
        std::iter::once(&self.cwd).chain(&self.also)
    }

    fn check_workspaces(&self) -> Result<(), EventError> {
        if self.also.is_empty() {
            return Ok(());
        }
        if self.session.provider() != crate::install::agent::Agent::Antigravity.name() {
            return Err(EventError::BadField("provider"));
        }
        if !matches!(self.phase, Phase::Start | Phase::Stop) {
            return Err(EventError::BadField("phase"));
        }
        if self.also.len() >= MAX_WORKSPACES || !self.directories().is_sorted_by(|a, b| a < b) {
            return Err(EventError::BadField("also"));
        }
        Ok(())
    }
}

/// A push to a remote was attempted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pushed {
    pub at: Time,
    pub remote: RemoteName,
    /// The pushing Git, if the hook could identify it (ARCHITECTURE section 5.5).
    pub pusher: Option<std::num::NonZeroU32>,
    /// The proposed code updates. A version 1 reminder carries no evidence.
    pub updates: Option<Updates>,
}

/// What an event says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    Commit(Commit),
    Rewrite(Rewrite),
    Session(Session),
    Pushed(Pushed),
}

/// An event with the bytes of its file, computed once when it is built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    body: Body,
    bytes: Vec<u8>,
}

/// What an event file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    /// An event that this version understands.
    Known(Event),
    /// One of a newer version, or of a type that this version does not know. The file is not damaged: a newer
    /// gitregister can read it.
    Newer,
}

/// Why something is not an event. It names keys and rules of the format, and never holds content of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventError {
    /// The bytes are not in the canonical encoding.
    NotCanonical(DecodeError),
    /// The value at a key is missing, of the wrong JSON type, or outside its grammar or range.
    BadField(&'static str),
    /// Every key that the type has is valid, but there is an unknown key, or the markers are not sorted or repeat a
    /// provider.
    NotExact,
    /// The parts are valid, but together larger than a canonical value may be.
    TooLarge,
}

impl Event {
    /// The event of `body`. A child-end must be for a provider that names its children in a hook
    /// and must not change the directories that the child worked in.
    pub fn new(body: Body) -> Result<Event, EventError> {
        if let Body::Session(event) = &body {
            event.check_workspaces()?;
        }
        if let Body::Session(event) = &body
            && event.phase == Phase::ChildEnd
        {
            if event.is_outside {
                return Err(EventError::BadField("outside"));
            }
            let native = event.session.native();
            match event.session.provider() {
                "claude-code" => {
                    let child = native.rsplit_once('.');
                    if !child.is_some_and(|(parent, id)| {
                        names::is_native_id(parent) && names::is_native_id(id)
                    }) {
                        return Err(EventError::BadField("native"));
                    }
                }
                "codex" => {}
                _ => return Err(EventError::BadField("provider")),
            }
        }
        // The parts hold no U+0000, no integer above the limit and four levels at most, so only the size is left.
        let bytes = canonical::encode(&to_value(&body)).map_err(|_| EventError::TooLarge)?;
        Ok(Event { body, bytes })
    }

    /// What the event says.
    pub fn body(&self) -> &Body {
        &self.body
    }

    /// The bytes of the file.
    pub fn encode(&self) -> &[u8] {
        &self.bytes
    }
}

/// The `rewrite` events of `pairs`, in their order, with as many pairs in each as the format allows. No pairs, no
/// events. A pair of two object formats makes the whole call fail with `BadField`.
pub fn rewrites(
    at: Time,
    worktree: &AbsolutePath,
    how: record::Rewrite,
    pairs: &[(CommitId, CommitId)],
) -> Result<Vec<Event>, EventError> {
    let event = |pairs: Option<Pairs>| {
        let pairs = pairs.ok_or(EventError::BadField("pairs"))?;
        let worktree = worktree.clone();
        Event::new(Body::Rewrite(Rewrite {
            at,
            worktree,
            how,
            pairs,
        }))
    };
    Pairs::split(pairs).map(event).collect()
}

/// The most bytes in the type of a local file.
const MAX_TYPE_BYTES: usize = 32;

/// True for the shape of the type `t` of a local file, an event or a state file, whether this version knows the type or
/// not (FORMATS section 6): 1 to 32 lower-case letters and `-`, with a letter at both ends.
pub fn is_local_type(text: &str) -> bool {
    let is_letter = |c: char| c.is_ascii_lowercase();
    text.len() <= MAX_TYPE_BYTES
        && text.starts_with(is_letter)
        && text.ends_with(is_letter)
        && text.chars().all(|c| is_letter(c) || c == '-')
}

/// The event that the bytes of a file hold.
pub fn parse(bytes: &[u8]) -> Result<Parsed, EventError> {
    let value = canonical::decode(bytes).map_err(EventError::NotCanonical)?;
    let t = field(&value, "t", |t| t.as_str().filter(|t| is_local_type(t)))?;
    let v = field(&value, "v", |v| v.as_u64().filter(|v| *v > 0))?;
    let at = || field(&value, "at", |at| Time::new(at.as_u64()?));
    let path = |key| field(&value, key, |path| AbsolutePath::new(path.as_str()?));
    let body = match (t, v) {
        ("commit", 1) => Body::Commit(Commit {
            at: at()?,
            commit: field(&value, "commit", to_commit)?,
            worktree: path("worktree")?,
            markers: field(&value, "markers", to_markers)?,
        }),
        ("rewrite", 1) => Body::Rewrite(Rewrite {
            at: at()?,
            worktree: path("worktree")?,
            how: field(&value, "how", |how| match how.as_str()? {
                "amend" => Some(record::Rewrite::Amend),
                "rebase" => Some(record::Rewrite::Rebase),
                _ => None,
            })?,
            pairs: field(&value, "pairs", to_pairs)?,
        }),
        ("session" | "child-end", 1) | ("session", 2) => {
            let provider = field(&value, "provider", |provider| {
                provider.as_str().filter(|name| names::is_provider(name))
            })?;
            Body::Session(Session {
                at: at()?,
                session: field(&value, "native", |native| {
                    SessionKey::new(&[provider, ":", native.as_str()?].concat())
                })?,
                phase: field(&value, "phase", |phase| match (t, phase.as_str()?) {
                    ("child-end", "end") => Some(Phase::ChildEnd),
                    ("child-end", _) => None,
                    (_, word) => Phase::new(word),
                })?,
                transcript: path("transcript")?,
                cwd: path("cwd")?,
                also: if v == 1 {
                    Vec::new()
                } else {
                    field(&value, "also", |value| {
                        let paths = value.as_array()?;
                        if !(1..MAX_WORKSPACES).contains(&paths.len()) {
                            return None;
                        }
                        paths
                            .iter()
                            .map(|p| AbsolutePath::new(p.as_str()?))
                            .collect()
                    })?
                },
                is_outside: flag(&value, "outside").ok_or(EventError::BadField("outside"))?,
            })
        }
        ("pushed", 1 | 2) => Body::Pushed(Pushed {
            updates: if v == 1 {
                None
            } else {
                Some(field(&value, "updates", |value| {
                    let ids = value
                        .as_array()?
                        .iter()
                        .map(|item| Some(item.as_str()?.to_string()));
                    Updates::new(ids.collect::<Option<_>>()?)
                })?)
            },
            at: at()?,
            remote: field(&value, "remote", |name| RemoteName::new(name.as_str()?))?,
            pusher: value
                .get("pusher")
                .map(|_| {
                    field(&value, "pusher", |id| {
                        std::num::NonZeroU32::new(u32::try_from(id.as_u64()?).ok()?)
                    })
                })
                .transpose()?,
        }),
        _ => return Ok(Parsed::Newer),
    };
    let event = Event::new(body)?;
    // A value has one encoding, so whatever the event does not hold shows here: an unknown key at any level, and
    // markers in another order or twice.
    if event.bytes != bytes {
        return Err(EventError::NotExact);
    }
    Ok(Parsed::Known(event))
}

/// What `read` makes of the value at `key`.
fn field<'a, T>(
    value: &'a Value,
    key: &'static str,
    read: impl Fn(&'a Value) -> Option<T>,
) -> Result<T, EventError> {
    let field = value.get(key).and_then(read);
    field.ok_or(EventError::BadField(key))
}

/// Whether a value has this key, which is only ever `true`. None when it is there and is anything else.
pub(crate) fn flag(value: &Value, key: &str) -> Option<bool> {
    match value.get(key) {
        None => Some(false),
        Some(flag) => flag.as_bool().filter(|flag| *flag),
    }
}

fn to_commit(id: &Value) -> Option<CommitId> {
    CommitId::new(id.as_str()?)
}

fn to_pairs(pairs: &Value) -> Option<Pairs> {
    let pair = |pair: &Value| match pair.as_array()? {
        [old, new] => Some((to_commit(old)?, to_commit(new)?)),
        _ => None,
    };
    let pairs: Option<Vec<_>> = pairs.as_array()?.iter().map(pair).collect();
    Pairs::new(pairs?)
}

fn to_markers(markers: &Value) -> Option<Markers> {
    let marker = |marker: &Value| {
        let provider = marker.get("provider")?.as_str()?.to_string();
        let session = match marker.get("session") {
            Some(session) => Some(session.as_str()?.to_string()),
            None => None,
        };
        Some((provider, session))
    };
    let markers: Option<BTreeMap<_, _>> = markers.as_array()?.iter().map(marker).collect();
    Markers::new(markers?)
}

/// The canonical value of the file.
fn to_value(body: &Body) -> Value {
    let (t, at, fields) = match body {
        Body::Commit(commit) => (
            "commit",
            commit.at,
            vec![
                ("commit", text(commit.commit.as_str())),
                ("worktree", text(commit.worktree.as_str())),
                ("markers", from_markers(&commit.markers)),
            ],
        ),
        Body::Rewrite(rewrite) => {
            let how = match rewrite.how {
                record::Rewrite::Amend => "amend",
                record::Rewrite::Rebase => "rebase",
            };
            let pairs = rewrite.pairs.as_slice().iter();
            let pairs =
                pairs.map(|(old, new)| Value::Array(vec![text(old.as_str()), text(new.as_str())]));
            let fields = vec![
                ("worktree", text(rewrite.worktree.as_str())),
                ("how", text(how)),
                ("pairs", Value::Array(pairs.collect())),
            ];
            ("rewrite", rewrite.at, fields)
        }
        Body::Session(session) => {
            let mut fields = vec![
                ("provider", text(session.session.provider())),
                ("native", text(session.session.native())),
                ("phase", text(session.phase.as_str())),
                ("transcript", text(session.transcript.as_str())),
                ("cwd", text(session.cwd.as_str())),
            ];
            if !session.also.is_empty() {
                let more = session.also.iter().map(|p| text(p.as_str()));
                fields.push(("also", Value::Array(more.collect())));
            }
            if session.is_outside {
                fields.push(("outside", Value::Bool(true)));
            }
            let kind = if session.phase == Phase::ChildEnd {
                "child-end"
            } else {
                "session"
            };
            (kind, session.at, fields)
        }
        Body::Pushed(pushed) => {
            let remote = text(pushed.remote.as_str());
            let mut fields = vec![("remote", remote)];
            if let Some(id) = pushed.pusher {
                fields.push(("pusher", Value::Int(u64::from(id.get()))));
            }
            if let Some(updates) = &pushed.updates {
                let ids = updates.as_slice().iter().map(|id| text(id));
                fields.push(("updates", Value::Array(ids.collect())));
            }
            ("pushed", pushed.at, fields)
        }
    };
    let version = match body {
        Body::Session(session) if !session.also.is_empty() => 2,
        Body::Pushed(push) if push.updates.is_some() => 2,
        _ => 1,
    };
    let envelope = [
        ("t", text(t)),
        ("v", Value::Int(version)),
        ("at", Value::Int(at.seconds())),
    ];
    object(envelope.into_iter().chain(fields))
}

fn from_markers(markers: &Markers) -> Value {
    let markers = markers.as_map().iter().map(|(provider, session)| {
        let session = session.as_deref().map(|session| ("session", text(session)));
        object([("provider", text(provider))].into_iter().chain(session))
    });
    Value::Array(markers.collect())
}

fn text(text: &str) -> Value {
    Value::Str(text.to_string())
}

fn object(entries: impl Iterator<Item = (&'static str, Value)>) -> Value {
    Value::Object(
        entries
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

impl fmt::Display for EventError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EventError::NotCanonical(error) => write!(f, "{error}"),
            EventError::BadField(key) => write!(
                f,
                "invalid event: `{key}` is missing or has a value that the format does not allow"
            ),
            EventError::NotExact => write!(
                f,
                "invalid event: it has an unknown key, or its markers are not sorted by provider without repeats"
            ),
            EventError::TooLarge => write!(
                f,
                "the event does not fit into the {MAX_CANONICAL_BYTES} bytes of an event file; a path in it is too long"
            ),
        }
    }
}

impl std::error::Error for EventError {}
