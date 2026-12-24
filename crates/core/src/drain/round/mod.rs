//! One round of the drain, as a value that goes from step to step.
//!
//! Each step is a type. Its methods say what the shell has to find out, and `answer` takes what it found and gives the
//! next step, so the questions cannot be asked in another order:
//!
//! | Step | The shell |
//! |---|---|
//! | [`begin`] | has the lock, and gives the files of the queue |
//! | [`Begun`] | reads state files of sessions |
//! | [`Folded`] | looks at the transcripts of the sessions to capture |
//! | [`Captured`] | reads what the ledger has of the commits |
//! | [`Sorted`] | asks Git how the commits stand |
//! | [`Matched`] | looks at the transcripts of the other candidates, and for the files of sessions that a marker names |
//! | [`Weighed`] | asks Git which of the edited paths the commits changed |
//! | [`Drafted`] | gives what the store plan needs: the redacted transcripts, and the refs as they are |
//! | [`Planned`] | applies the store plan |
//! | [`Applied`] | writes state files |
//! | [`Ended`] | deletes and moves events, writes `tried` and the log, and begins another round if there is more |
//!
//! A step without a question takes an empty answer. A question that gets no answer counts as one that failed, and the
//! events that needed it are tried again.

mod candidates;
mod commits;
mod decision;
mod finish;
mod sessions;

use std::collections::{BTreeMap, BTreeSet};

use super::log::Lines;
use super::queue::{Batch, Carried, File, batch};
use super::{About, Family, Fault, Kind, Operation, Parsed, SessionState, StateError, Tried};
use crate::event::{AbsolutePath, EventName};
use crate::ids::{SessionId, SessionKey, Time};

pub use candidates::{Matched, SearchFor, Searched};
pub use commits::{Captured, Sorted};
pub use decision::{Ask, Drafted, Weighed};
pub use finish::{Applied, Directory, Ended, Planned, StateFile, Stock, Written};
pub use sessions::{Begun, Folded};

/// What the shell knows when it begins a round.
#[derive(Debug, Clone)]
pub struct Opening {
    /// The entries of `events/`.
    pub files: Vec<File>,
    /// What the round before this one gave in [`Ended::carried`], or nothing in the first round of a drain.
    pub carried: Carried,
    /// What `state/tried` says, or in a later round what the round before gave.
    pub tried: Result<Parsed<Tried>, StateError>,
    /// The clock.
    pub now: Time,
    /// Whether `state/paused` exists. Then every event of a session stays, and nothing is captured.
    pub is_paused: bool,
    /// The top directories of all worktrees of the repository.
    pub worktrees: Vec<AbsolutePath>,
}

/// The state file of a session, as the shell found it. One that is not there is not named in the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// What `SessionState::parse` made of its bytes.
    Bytes(Result<Parsed<SessionState>, StateError>),
    /// It could not be read.
    Unreadable,
}

/// Which state files a round needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum States {
    /// Those of these sessions.
    Of(BTreeSet<SessionId>),
    /// Every one that there is: any session can be a candidate for a commit.
    All,
}

/// A transcript to look at: the shell captures it as far as `capture::decide`, with those of its sub-sessions, reads the
/// facts that `facts/` does not have, and holds on to what it prepared. While capture is paused it reads no transcript.
///
/// The scope of the session is in the manifest that `capture::decide` makes, and nothing here looks at it. So
/// `Prepared::decide_scope`, with the names that the shell has resolved and the places that say nothing
/// (`capture::Neutral`), comes between `capture::prepare` and `capture::decide`.
///
/// The shell looks at a file once in a round: a session that comes up again, as a sub-session of another one, has the same
/// answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookAt<'r> {
    pub session: &'r SessionKey,
    pub transcript: &'r AbsolutePath,
    /// The time of its last event: the end of a session whose transcript has no time (FORMATS section 3.3).
    pub last: Time,
    /// Whether the shell has to take it in this round (`Looked::NoRoom`). Something always is, so every round gets on.
    pub is_required: bool,
}

/// Begins a round.
pub fn begin(opening: Opening) -> Begun {
    let tried = match opening.tried {
        Ok(Parsed::Known(tried)) => Some(tried),
        Ok(Parsed::Newer) => None,
        // It is made again.
        Err(_) => Some(Tried::new()),
    };
    let batch = batch(opening.files, &opening.carried);
    let mut round = Round {
        batch,
        carried: opening.carried,
        tried,
        now: opening.now,
        is_paused: opening.is_paused,
        worktrees: opening.worktrees,
        states: BTreeMap::new(),
        changed: BTreeSet::new(),
        barred: BTreeSet::new(),
        has_unread_state: false,
        families: BTreeMap::new(),
        to_store: BTreeSet::new(),
        fates: BTreeMap::new(),
        failures: BTreeMap::new(),
        lines: Lines::default(),
    };
    for _ in &round.batch.damaged {
        let lines = &mut round.lines;
        lines.event(Operation::Queue, Kind::Damaged, None, 0);
    }
    // The packet that copies links to rewritten commits handles these.
    let rewrites = round.batch.rewrites.iter().map(|rewrite| rewrite.name);
    round.fates = rewrites.map(|name| (name, Fate::Kept)).collect();
    Begun { round }
}

/// What becomes of an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// What it asked for is true of the store. It is deleted.
    Settled,
    /// It stays, and this drain does not look at it again.
    Kept,
    /// It is a commit that waits for a transcript.
    Waiting,
    /// It stays for the next round.
    Postponed,
    /// It stays, and the failure is counted.
    Failed,
}

/// Why the handling of an event failed.
type Failure = (Operation, Kind, Option<About>);

/// What every step knows.
#[derive(Debug, Clone)]
struct Round {
    batch: Batch,
    carried: Carried,
    /// None when the file is of a newer version. Then nothing is counted.
    tried: Option<Tried>,
    now: Time,
    is_paused: bool,
    worktrees: Vec<AbsolutePath>,
    states: BTreeMap<SessionKey, SessionState>,
    /// The sessions whose state is to be written.
    changed: BTreeSet<SessionKey>,
    /// The sessions whose state file is there and cannot be used. It is not written over.
    barred: BTreeSet<SessionId>,
    /// Whether the state file of a session that has an event could not be read, so that nobody knows where it works.
    has_unread_state: bool,
    families: BTreeMap<SessionKey, Family>,
    /// The families whose captures are written.
    to_store: BTreeSet<SessionKey>,
    /// Of the events for which it is known.
    fates: BTreeMap<EventName, Fate>,
    failures: BTreeMap<EventName, Failure>,
    lines: Lines,
}

impl Round {
    fn fail(&mut self, event: EventName, failure: Failure) {
        self.fates.insert(event, Fate::Failed);
        self.failures.insert(event, failure);
    }

    /// The question about the transcript of a session with a state.
    fn look_at<'r>(&'r self, session: &SessionKey, is_required: bool) -> Option<LookAt<'r>> {
        let state = self.states.get(session)?;
        Some(LookAt {
            session: state.session(),
            transcript: state.transcript(),
            last: state.last(),
            is_required,
        })
    }

    /// Takes the answer about a session. None is one that failed.
    fn admit(&mut self, session: &SessionKey, family: Option<Family>) {
        let unread = || Family::alone(super::Looked::Failed(Fault::Unreadable));
        let family = family.unwrap_or_else(unread).within_limits();
        if family.subs.left_out() > 0 {
            let count = family.subs.left_out();
            self.lines.left_out(session.id().clone(), count);
        }
        self.families.insert(session.clone(), family);
    }
}
