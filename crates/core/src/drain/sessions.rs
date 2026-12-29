//! The state file `sessions/<session id>`: what the events of one session said.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use register_kernel::canonical::Value;
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names;

use super::state::{self, Parsed, State, StateError, field, text};
use crate::event::{self, AbsolutePath, Phase, flag};
use crate::ids::{SessionKey, Time};
use crate::install::agent::Agent;

/// The most directories that a state lists.
const MAX_DIRECTORIES: usize = 64;

/// Whether the hook of this provider can say that a session was outside: it names every directory of a conversation. The
/// others name the one that the session is in.
pub(super) fn can_be_outside(provider: &str) -> bool {
    provider == Agent::Antigravity.name()
}

/// What the `session` events of one session said, folded so that neither their order nor a repeat matters: each part is
/// the least or the greatest of what the events have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionState {
    session: SessionKey,
    first: Time,
    last: Time,
    /// Of the events at `last` the one that comes last in a session.
    phase: Phase,
    /// Of the events at `last` the smallest one.
    transcript: AbsolutePath,
    /// The smallest ones.
    directories: BTreeSet<AbsolutePath>,
    has_more: bool,
    /// Whether any of the events said so.
    is_outside: bool,
}

impl SessionState {
    /// The state after the events, in any order. Those of another session than `state` or the first event are passed
    /// over. There is none without a state and an event.
    pub fn fold<'e>(
        state: Option<SessionState>,
        events: impl IntoIterator<Item = &'e event::Session>,
    ) -> Option<SessionState> {
        let mut state = state;
        for event in events {
            if event.phase == Phase::ChildEnd {
                if let Some(child) = &mut state
                    && child.accepts_end(event)
                {
                    child.end(event.at);
                }
                continue;
            }
            let state = state.get_or_insert_with(|| SessionState::of(event));
            if state.session == event.session {
                state.add(event);
            }
        }
        state
    }

    /// A hook named an existing child. The state can have changed or disappeared before the drain.
    pub(super) fn accepts_end(&self, event: &event::Session) -> bool {
        self.session == event.session
            && self.transcript == event.transcript
            && self.last <= event.at
    }

    /// An end reported by another session tells nothing about where this session worked.
    pub(super) fn end(&mut self, at: Time) {
        self.last = at;
        self.phase = Phase::End;
    }

    /// The state of a session with one event.
    fn of(event: &event::Session) -> SessionState {
        SessionState {
            session: event.session.clone(),
            first: event.at,
            last: event.at,
            phase: event.phase,
            transcript: event.transcript.clone(),
            directories: BTreeSet::from([event.cwd.clone()]),
            has_more: false,
            is_outside: event.is_outside,
        }
    }

    fn add(&mut self, event: &event::Session) {
        self.phase = (self.last, self.phase).max((event.at, event.phase)).1;
        // That of the last event, and of several in one second the smallest.
        let named = |at, path: &AbsolutePath| (at, Reverse(path.clone()));
        let transcript = named(self.last, &self.transcript).max(named(event.at, &event.transcript));
        self.transcript = transcript.1.0;
        self.first = self.first.min(event.at);
        self.last = self.last.max(event.at);
        self.is_outside |= event.is_outside;
        for directory in event.directories() {
            self.directories.insert(directory.clone());
            if self.directories.len() > MAX_DIRECTORIES {
                self.directories.pop_last();
                self.has_more = true;
            }
        }
    }

    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.session
    }

    /// The time of the first event.
    pub fn first(&self) -> Time {
        self.first
    }

    /// The time of the last event.
    pub fn last(&self) -> Time {
        self.last
    }

    /// What the last event said.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether the last event was not the end of the session.
    pub fn is_open(&self) -> bool {
        self.phase != Phase::End
    }

    /// Whether the last that was said of it is that it began. Then it is one that only markers named, which counts as one
    /// that began at each of their commits, or one whose agent has told nothing since. The state does not say which.
    pub fn is_silent(&self) -> bool {
        self.phase == Phase::Start
    }

    /// The transcript that the last event named.
    pub fn transcript(&self) -> &AbsolutePath {
        &self.transcript
    }

    /// The working directories, sorted.
    pub fn directories(&self) -> impl Iterator<Item = &AbsolutePath> {
        self.directories.iter()
    }

    /// Whether there were more directories than are listed. Then the session counts as present in every worktree.
    pub fn has_more_directories(&self) -> bool {
        self.has_more
    }

    /// When a conversation no longer fits, the state cannot say whether an edit is excluded (D107).
    pub fn workspaces_missing(&self) -> bool {
        self.has_more && can_be_outside(self.session.provider())
    }

    /// Whether the agent named, for the same conversation, a directory that is not in this repository. Then the session is
    /// `mixed`, whatever its transcript shows.
    pub fn is_outside(&self) -> bool {
        self.is_outside
    }

    /// The bytes of the file. There are none only for a state that no events of valid files make.
    pub fn encode(&self) -> Option<Vec<u8>> {
        state::encode(self)
    }

    /// What the bytes of a file say.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<SessionState>, StateError> {
        state::parse(bytes)
    }
}

impl State for SessionState {
    const TYPE: &'static str = "session-state";
    // Each path comes from an event file of its own, so it is shorter than one may be.
    const MAX_BYTES: usize = MAX_CANONICAL_BYTES.saturating_mul(MAX_DIRECTORIES.saturating_add(2));

    fn fields(&self) -> Vec<(&'static str, Value)> {
        let directories = self.directories.iter().map(|path| text(path.as_str()));
        let mut fields = vec![
            ("provider", text(self.session.provider())),
            ("native", text(self.session.native())),
            ("first", Value::Int(self.first.seconds())),
            ("last", Value::Int(self.last.seconds())),
            ("phase", text(self.phase.as_str())),
            ("transcript", text(self.transcript.as_str())),
            // The path is that of the latest event.
            ("transcript_at", Value::Int(self.last.seconds())),
            ("dirs", Value::Array(directories.collect())),
            ("more", Value::Bool(self.has_more)),
        ];
        if self.is_outside {
            fields.push(("outside", Value::Bool(true)));
        }
        fields
    }

    fn read(value: &Value) -> Result<SessionState, StateError> {
        let time = |key| field(value, key, |at| Time::new(at.as_u64()?));
        let provider = field(value, "provider", |provider| {
            provider.as_str().filter(|name| names::is_provider(name))
        })?;
        let session = field(value, "native", |native| {
            SessionKey::new(&[provider, ":", native.as_str()?].concat())
        })?;
        let last = time("last")?;
        let first = Some(time("first")?).filter(|first| *first <= last);
        let at = Some(time("transcript_at")?).filter(|at| *at == last);
        at.ok_or(StateError::BadField("transcript_at"))?;
        let path = |path: &Value| AbsolutePath::new(path.as_str()?);
        let directories = field(value, "dirs", |paths| {
            let paths = paths.as_array()?;
            // Those that are not sorted or repeat show when the state is encoded again.
            let is_list = (1..=MAX_DIRECTORIES).contains(&paths.len());
            is_list.then(|| paths.iter().map(path).collect::<Option<_>>())?
        })?;
        let is_full = BTreeSet::len(&directories) == MAX_DIRECTORIES;
        let more = |more: &Value| more.as_bool().filter(|more| is_full || !more);
        Ok(SessionState {
            session,
            first: first.ok_or(StateError::BadField("first"))?,
            last,
            phase: field(value, "phase", |phase| Phase::new(phase.as_str()?))?,
            transcript: field(value, "transcript", path)?,
            directories,
            has_more: field(value, "more", more)?,
            is_outside: flag(value, "outside").ok_or(StateError::BadField("outside"))?,
        })
    }
}
