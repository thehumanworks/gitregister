//! What the shell finds when it looks at the transcript of a session, and at those of the sessions that it started.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::SessionFacts;
use crate::capture::{Decision, Refusal, Writing};
use crate::ids::{SessionKey, SnapshotId};
use crate::ledger::SessionState;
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
    /// The exclusion check failed. Retry a pending capture as for `Failed`, but even a
    /// marker that names this session must not supply a link (ARCHITECTURE section 5.3).
    Withheld(Fault),
    /// Capture is paused, and the transcript is not as it was at the last capture. It was not read, and what the store has
    /// says too little.
    Paused,
    Refused(Refused),
    /// The shell has no room to hold the transcript, as with `NoRoom`, but an earlier round of the drain read these files, and
    /// these are their facts. They are enough to judge a commit, and not to store the session. A shell must not say so of a
    /// question that is required.
    Remembered(SessionFacts),
    /// The shell holds as much in this round as it wants to, and the next round asks again. A shell that holds nothing yet
    /// must not say so, nor may it of a question that is required: a drain that takes too little in a round never ends.
    NoRoom,
    Failed(Fault),
}

impl Looked {
    /// What is known of the session, when its transcript could be used.
    pub(super) fn facts(&self) -> Option<&SessionFacts> {
        match self {
            Looked::AsCaptured(facts) | Looked::Remembered(facts) => Some(facts),
            Looked::Read {
                decision: Decision::Purged,
                ..
            } => None,
            Looked::Read { facts, .. } => Some(facts),
            Looked::Purged
            | Looked::Excluded
            | Looked::Withheld(_)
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
            Looked::Failed(fault) | Looked::Withheld(fault) => Some(*fault),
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

    /// Whether the round had room for it. One that failed took none, and nobody has read it.
    pub(super) fn had_room(&self) -> bool {
        !matches!(
            self,
            Looked::NoRoom | Looked::Remembered(_) | Looked::Failed(_) | Looked::Withheld(_)
        )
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

/// What a drain keeps of a look at a transcript that it read, for its later rounds and for as long as the files are as they
/// were. Whatever the state files say of the session by then, the files are not read once more for nothing: a drain that has
/// little room would read the same ones in each round and never come to those after them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remembered {
    looked: Looked,
    /// Whether the store had the capture as one that was replaced or scrubbed before.
    is_former: bool,
}

impl Remembered {
    /// Of this look, after whose round the store has the capture that it asked for or not. None when another look can go
    /// better.
    pub fn of(looked: Looked, is_stored: bool) -> Option<Remembered> {
        let mut is_former = false;
        let looked = match looked {
            Looked::Read {
                decision: Decision::Write(_),
                facts,
                ..
            } if !is_stored => Looked::Remembered(facts),
            Looked::Read {
                decision, facts, ..
            } => {
                is_former = matches!(decision, Decision::Known { .. });
                Looked::AsCaptured(facts)
            }
            Looked::Refused(_) | Looked::Excluded | Looked::Purged => looked,
            Looked::AsCaptured(_)
            | Looked::Paused
            | Looked::Remembered(_)
            | Looked::NoRoom
            | Looked::Withheld(_)
            | Looked::Failed(_) => return None,
        };
        Some(Remembered { looked, is_former })
    }

    /// The snapshot that the store should still have.
    pub fn snapshot(&self) -> Option<&SnapshotId> {
        match &self.looked {
            Looked::AsCaptured(facts) => Some(facts.snapshot()),
            _ => None,
        }
    }

    /// The answer to a question about the same files. None when they have to be read again if there is room for them, because
    /// the store does not have what they say, or not any more: another command can have had the lock since. `state` is what
    /// the ledger says now, and `is_here` whether the files of [`Remembered::snapshot`] are in the store.
    pub fn instead_of_reading(
        &self,
        state: Option<&SessionState>,
        is_here: bool,
    ) -> Option<&Looked> {
        let is_stored = self.snapshot().is_none_or(|snapshot| {
            let is_current = state.is_some_and(|state| state.current().contains(snapshot));
            match self.is_former {
                false => is_current && is_here,
                true => {
                    let knows = |state: &SessionState| {
                        !state.entries(snapshot).is_empty() || state.scrubbed().contains(snapshot)
                    };
                    !is_current && state.is_some_and(knows)
                }
            }
        });
        Some(&self.looked).filter(|looked| is_stored && looked.had_room())
    }

    /// The answer when they have to be read again and there is no room for them. A commit can be judged by it, and is not
    /// linked before the store has the transcript.
    pub fn without_room(&self) -> Looked {
        match &self.looked {
            Looked::AsCaptured(facts) => Looked::Remembered(facts.clone()),
            looked => looked.clone(),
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
            Looked::Withheld(fault) => return write!(f, "Withheld({fault:?})"),
            Looked::Paused => "Paused",
            Looked::Refused(refused) => return write!(f, "Refused({refused:?})"),
            Looked::Remembered(_) => "Remembered",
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
    /// The facts of the last capture, by session, of those whose files cannot be used, when the store has that capture as a current
    /// one: of the members that failed or were refused, and of the sessions below the main one that are not among the members, because
    /// their files are gone. A commit is judged by them (ARCHITECTURE section 5.2). They store nothing, and the event of the session
    /// is tried again all the same. A shell gives them only of the families of commits that are to be decided
    /// ([`Matched::asks_store`](super::round::Matched::asks_store)).
    pub stored: BTreeMap<SessionKey, SessionFacts>,
    /// Who started each of the sub-sessions, as far as the ledger says. It is for those whose transcripts say nothing.
    pub parents: BTreeMap<SessionKey, SessionKey>,
    /// The sessions that started the main one: its parent, the parent of that one, and so on, as far as somebody knows. What is
    /// news of a session is news for the commits that these can have made as well.
    pub above: Vec<SessionKey>,
}

impl Family {
    /// A session that started no others.
    pub fn alone(main: Looked) -> Family {
        Family {
            main,
            subs: SubSessions::new(),
            stored: BTreeMap::new(),
            parents: BTreeMap::new(),
            above: Vec::new(),
        }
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
            ..self
        }
    }

    /// Each session, with the main one, `main`, first.
    pub(super) fn members<'f>(
        &'f self,
        main: &'f SessionKey,
    ) -> impl Iterator<Item = (&'f SessionKey, &'f Looked)> {
        [(main, &self.main)].into_iter().chain(self.subs.iter())
    }

    /// The facts of a member: those of its transcript, or of its last capture when the files say nothing.
    pub(super) fn facts_of<'f>(
        &'f self,
        session: &SessionKey,
        looked: &'f Looked,
    ) -> Option<&'f SessionFacts> {
        let of_capture = match looked {
            Looked::Failed(_) | Looked::Refused(_) => self.stored.get(session),
            _ => None,
        };
        looked.facts().or(of_capture)
    }

    /// The sessions below the main one whose files are gone, with the facts of their last capture.
    pub(super) fn gone<'f>(
        &'f self,
        main: &'f SessionKey,
    ) -> impl Iterator<Item = (&'f SessionKey, &'f SessionFacts)> {
        let is_member =
            move |session: &SessionKey| session == main || self.subs.looked.contains_key(session);
        let stored = self.stored.iter();
        stored.filter(move |(session, _)| !is_member(session))
    }

    /// The sessions for whose commits it is news what a member says: the member, and every session above it.
    pub(super) fn line<'f>(
        &'f self,
        main: &'f SessionKey,
        member: &'f SessionKey,
    ) -> BTreeSet<&'f SessionKey> {
        let mut line = BTreeSet::from([main, member]);
        line.extend(&self.above);
        let mut below = member;
        while let Some(looked) = self.subs.looked.get(below)
            && let Some(parent) = match looked.facts() {
                Some(facts) => facts.parent(),
                None => self.parents.get(below),
            }
            && line.insert(parent)
        {
            below = parent;
        }
        line
    }

    /// Whether the next round has to look at it again.
    pub(super) fn has_no_room(&self) -> bool {
        self.has(&Looked::NoRoom)
    }

    /// The same for a capture, for which the facts of a transcript are not enough.
    pub(super) fn for_capture(mut self) -> Family {
        let all = self.subs.looked.values_mut();
        for looked in all.chain([&mut self.main]) {
            if matches!(looked, Looked::Remembered(_)) {
                *looked = Looked::NoRoom;
            }
        }
        self
    }

    /// Whether there is a transcript of which only the facts are here.
    pub(super) fn is_remembered(&self) -> bool {
        let mut all = [&self.main].into_iter().chain(self.subs.looked.values());
        all.any(|looked| matches!(looked, Looked::Remembered(_)))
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
