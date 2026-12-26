//! What the shell finds when it looks at the transcript of a session, and at those of the sessions that it started.

use std::collections::BTreeMap;
use std::fmt;

use super::SessionFacts;
use crate::capture::{Decision, Refusal, Writing};
use crate::ids::{SessionKey, SnapshotId};
use crate::redaction::RedactionError;
use crate::session_tree::MAX_SNAPSHOTS;

/// The most sub-sessions of one session, and the most levels of them (ARCHITECTURE section 5.3).
const MAX_SUB_SESSIONS: usize = 1000;
const MAX_LEVELS: usize = 16;

/// What went wrong, so that another try can go well.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fault {
    /// The file is not there.
    Missing,
    /// The file or its directory could not be read.
    Unreadable,
    /// Git failed.
    Git,
    /// The files of a Codex thread cannot be read as one transcript (FORMATS section 5.4). One that is only begun can be
    /// whole the next time.
    Parts,
}

/// Why a transcript is not stored, now or at any other try of the file as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// It is over the size limit, as a file or once it is redacted.
    TooLarge,
    /// It is of no known format, or of another session.
    OtherSession,
    /// Nothing in it says yet of which session it is: it is empty, or the agent has only begun to write it (ARCHITECTURE section 5.1).
    /// The event of the session is done with it, but a commit waits for the lines that an open session still writes.
    Begun,
    /// It breaks another limit of the formats, or a record cannot say what it says.
    Limit,
    /// What the store has of the session is of a newer format (FORMATS section 4), which this version does not write over.
    Newer,
    /// Its file does not lie in a folder where the agent keeps transcripts (ARCHITECTURE section 7.2). It was not read.
    Outside,
}

impl From<&Refusal> for Refused {
    fn from(refusal: &Refusal) -> Refused {
        match refusal {
            Refusal::Redaction(RedactionError::InputTooLarge | RedactionError::OutputTooLarge) => {
                Refused::TooLarge
            }
            Refusal::Redaction(_)
            | Refusal::TooManyLines { .. }
            | Refusal::NameRedacted
            | Refusal::Record(_) => Refused::Limit,
        }
    }
}

/// What one transcript gave.
#[derive(Clone, PartialEq, Eq)]
pub enum Looked {
    /// The file is as it was at the last capture (`Captured::is_of`), whose snapshot is current and in the store, and
    /// `facts/` has the facts of that snapshot. The transcript was not read.
    AsCaptured(SessionFacts),
    /// The transcript was read and redacted.
    Read {
        /// What `capture::decide` says.
        decision: Decision,
        /// The facts of the redacted transcript.
        facts: SessionFacts,
        /// The snapshot that `captured/` names, when it was read. It is written after the news of it was told.
        before: Option<SnapshotId>,
    },
    /// The session was purged. The transcript was not read.
    Purged,
    /// `register.exclude` names a file of it. No link names the session either.
    Excluded,
    /// Capture is paused, and the transcript is not as it was at the last capture. It was not read, and what the store has
    /// says too little.
    Paused,
    Refused(Refused),
    /// The shell holds as much in this round as it wants to, and the next round asks again. A shell that holds nothing yet
    /// must not say so, nor may it of a question that is required: a drain that takes too little in a round never ends.
    NoRoom,
    Failed(Fault),
}

impl Looked {
    /// What is known of the session, when its transcript could be used.
    pub(super) fn facts(&self) -> Option<&SessionFacts> {
        match self {
            Looked::AsCaptured(facts) => Some(facts),
            Looked::Read {
                decision: Decision::Purged,
                ..
            } => None,
            Looked::Read { facts, .. } => Some(facts),
            Looked::Purged
            | Looked::Excluded
            | Looked::Paused
            | Looked::Refused(_)
            | Looked::NoRoom
            | Looked::Failed(_) => None,
        }
    }

    /// Whether this is a snapshot that no earlier round told the commits of: the transcript has grown, or the state files were
    /// lost, as when a drain ends before its work is done. One that is only read again is none.
    pub(super) fn is_new(&self) -> bool {
        match self {
            Looked::Read { facts, before, .. } => before.as_ref() != Some(facts.snapshot()),
            _ => false,
        }
    }

    /// Why the event of the session is tried again, if it is. Whatever says so here also keeps a commit from being
    /// decided without the session.
    pub(super) fn failed(&self) -> Option<Fault> {
        match self {
            Looked::Failed(fault) => Some(*fault),
            _ => None,
        }
    }

    /// The same, but for a capture that would be one snapshot more than a session tree holds: it is refused (FORMATS
    /// section 4).
    fn within_limits(self) -> Looked {
        let is_full = |writing: &Writing| writing.kept.len() >= MAX_SNAPSHOTS;
        match self.writing().is_some_and(is_full) {
            true => Looked::Refused(Refused::Limit),
            false => self,
        }
    }

    /// What there is to write.
    pub(super) fn writing(&self) -> Option<&Writing> {
        match self {
            Looked::Read {
                decision: Decision::Write(writing),
                ..
            } => Some(writing),
            _ => None,
        }
    }
}

// The case is what a message needs. What was read stays out of it.
impl fmt::Debug for Looked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Looked::AsCaptured(_) => "AsCaptured",
            Looked::Read { decision, .. } => match decision {
                Decision::Purged => "Read(Purged)",
                Decision::Unchanged { .. } => "Read(Unchanged)",
                Decision::Known { .. } => "Read(Known)",
                Decision::Write(_) => "Read(Write)",
            },
            Looked::Purged => "Purged",
            Looked::Excluded => "Excluded",
            Looked::Paused => "Paused",
            Looked::Refused(refused) => return write!(f, "Refused({refused:?})"),
            Looked::NoRoom => "NoRoom",
            Looked::Failed(fault) => return write!(f, "Failed({fault:?})"),
        };
        f.write_str(name)
    }
}

/// The sub-sessions of a session: at most 1,000, on at most 16 levels. The rest is counted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubSessions {
    looked: BTreeMap<SessionKey, Looked>,
    left_out: u64,
}

impl SubSessions {
    /// None yet.
    pub fn new() -> SubSessions {
        SubSessions::default()
    }

    /// Whether one more is taken of `level`: 1 for those that the session started, 2 for those that these started, and
    /// so on. The shell asks before it reads a file, and calls [`SubSessions::leave_out`] when there is no room.
    pub fn has_room(&self, level: usize) -> bool {
        (1..=MAX_LEVELS).contains(&level) && self.looked.len() < MAX_SUB_SESSIONS
    }

    /// Adds one, or counts it when there is no room for it. A session that is there already stays as it is.
    pub fn add(&mut self, level: usize, session: SessionKey, looked: Looked) {
        if self.looked.contains_key(&session) {
            return;
        }
        match self.has_room(level) {
            true => {
                self.looked.insert(session, looked);
            }
            false => self.leave_out(),
        }
    }

    /// Counts one that was not read.
    pub fn leave_out(&mut self) {
        self.left_out = self.left_out.saturating_add(1);
    }

    /// How many were left out.
    pub fn left_out(&self) -> u64 {
        self.left_out
    }

    /// Those that were taken.
    pub fn iter(&self) -> impl Iterator<Item = (&SessionKey, &Looked)> {
        self.looked.iter()
    }
}

/// A session with those that it started, directly or not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Family {
    pub main: Looked,
    pub subs: SubSessions,
}

impl Family {
    /// A session that started no others.
    pub fn alone(main: Looked) -> Family {
        let subs = SubSessions::new();
        Family { main, subs }
    }

    /// The same, with the captures refused that the store would not take.
    pub(super) fn within_limits(self) -> Family {
        let SubSessions { looked, left_out } = self.subs;
        let looked = looked.into_iter();
        let looked = looked.map(|(session, looked)| (session, looked.within_limits()));
        Family {
            main: self.main.within_limits(),
            subs: SubSessions {
                looked: looked.collect(),
                left_out,
            },
        }
    }

    /// Each session, with the main one, `main`, first.
    pub(super) fn members<'f>(
        &'f self,
        main: &'f SessionKey,
    ) -> impl Iterator<Item = (&'f SessionKey, &'f Looked)> {
        [(main, &self.main)].into_iter().chain(self.subs.iter())
    }

    /// Whether there are facts that no earlier round had.
    pub(super) fn is_new(&self) -> bool {
        let mut all = [&self.main].into_iter().chain(self.subs.looked.values());
        all.any(Looked::is_new)
    }

    /// Whether the next round has to look at it again.
    pub(super) fn has_no_room(&self) -> bool {
        self.has(&Looked::NoRoom)
    }

    /// Whether the pause keeps something of it from being read.
    pub(super) fn is_paused(&self) -> bool {
        self.has(&Looked::Paused)
    }

    fn has(&self, wanted: &Looked) -> bool {
        let mut all = [&self.main].into_iter().chain(self.subs.looked.values());
        all.any(|looked| looked == wanted)
    }
}
