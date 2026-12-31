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
//! | [`Captured`] | reads what the ledger has of the commits, and of those that Git replaced and put in their place, and says who started a session that a marker named |
//! | [`Sorted`] | asks Git how the commits stand |
//! | [`Matched`] | looks at the transcripts of the other candidates, and for the files of sessions that a marker names, and says what the store has of those whose files cannot be used |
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
mod news;
mod rewrites;
mod sessions;

use std::collections::{BTreeMap, BTreeSet};

use super::log::Lines;
use super::queue::{Batch, Carried, Failed, File, batch};
use super::{
    About, Family, Fault, Kind, Operation, Parsed, Queued, Replacements, SessionState, StateError,
    Tried,
};
use crate::drain::sessions::can_be_outside;
use crate::event::{self, AbsolutePath, EventName};
use crate::ids::{CommitId, SessionId, SessionKey, Time};

pub use candidates::{LookedAt, Matched, SearchFor, Searched};
pub use commits::{Captured, Sorted};
pub use decision::{Ask, Drafted, Weighed};
pub use finish::{Applied, Directory, Ended, Planned, StateFile, Stock, Written};
pub(super) use rewrites::Chains;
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
    /// Events of the queue that are not among `files`, at least those that `tried` names. They stay as they are.
    pub others: BTreeSet<EventName>,
    /// What rewrites of the queue replaced that are not among `files`.
    pub replaced: Replacements,
    /// Of the sessions that markers or events of the queue name, those with news beyond the event itself: this clone has
    /// captured one that has no state, as after an `import`, or one is silent ([`SessionState::is_silent`]) and its files are
    /// not as at its last capture any more ([`crate::capture::Captured::has_changed`]), or nothing says how they were then. With
    /// each of them the sessions above it, as in [`Family::above`]: a commit waits for the whole family of a session.
    pub news: BTreeSet<SessionKey>,
}

/// The state file of a session, as the shell found it. One that is not there is not named in the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// What `SessionState::parse` made of its bytes.
    Bytes(Result<Parsed<SessionState>, StateError>),
    /// It could not be read.
    Unreadable,
}

/// Why the files of `state/sessions` are not all known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlisted {
    /// The directory could not be listed.
    Failed,
    /// It has more entries than are read.
    TooMany,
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
    /// The directories of its events, sorted: `register.exclude` is tried with each of them (ARCHITECTURE section 5.3). None
    /// when no event named the session.
    pub directories: Vec<&'r AbsolutePath>,
    /// Antigravity named more directories than the state holds. Treat the conversation as excluded (D107).
    pub workspaces_missing: bool,
    /// Whether an event said that the conversation had a directory outside this repository.
    pub is_outside: bool,
    /// The time of its last event: the end of a session whose transcript has no time (FORMATS section 3.3).
    pub last: Time,
    /// Whether the shell has to take all of it in this round (`Looked::NoRoom`). Of a session that is not required it takes
    /// one transcript in any case when it holds none yet, so every round gets on.
    pub is_required: bool,
}

impl<'r> LookAt<'r> {
    /// The directory for a transcript that does not say where the session worked (FORMATS section 5.5). Of several it is
    /// the first by name, so that a directory comes before those in it.
    pub fn directory(&self) -> Option<&'r AbsolutePath> {
        self.directories.first().copied()
    }
}

/// Begins a round.
pub fn begin(opening: Opening) -> Begun {
    let tried = match opening.tried {
        Ok(Parsed::Known(tried)) => Some(tried),
        Ok(Parsed::Newer) => None,
        // It is made again.
        Err(_) => Some(Tried::new()),
    };
    let mut batch = batch(opening.files, &opening.carried);
    batch.names.extend(opening.others);
    batch.replaced.extend(opening.replaced.clone());
    batch.elsewhere.extend(opening.replaced);
    let commits = batch.commits.iter();
    let commits = commits.map(|queued| (queued.name, queued.event.commit.clone()));
    let commits = commits.collect();
    let unreached = tried.as_ref().map(|tried| tried.unreached().clone());
    let mut round = Round {
        batch,
        unreached: unreached.unwrap_or_default(),
        commits,
        resting: Vec::new(),
        idle: BTreeSet::new(),
        here: BTreeSet::new(),
        temporary: BTreeSet::new(),
        carried: opening.carried,
        tried,
        now: opening.now,
        is_paused: opening.is_paused,
        worktrees: opening.worktrees,
        states: BTreeMap::new(),
        inferred: BTreeMap::new(),
        filed: BTreeSet::new(),
        changed: BTreeSet::new(),
        barred: BTreeSet::new(),
        damaged: BTreeSet::new(),
        news: opening.news,
        changed_files: BTreeSet::new(),
        found: BTreeSet::new(),
        unlisted: None,
        families: BTreeMap::new(),
        to_store: BTreeSet::new(),
        known: BTreeMap::new(),
        fates: BTreeMap::new(),
        failures: BTreeMap::new(),
        lines: Lines::default(),
        has_settled: false,
        lacks_state: false,
    };
    for _ in &round.batch.damaged {
        let lines = &mut round.lines;
        lines.event(Operation::Queue, Kind::Damaged, None, 0);
    }
    Begun { round }
}

/// What becomes of an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// What it asked for is true of the store. It is deleted.
    Settled,
    /// It stays, and this drain does not look at it again.
    Kept,
    /// It is a commit that waits for a transcript, or a rewrite that waits for the event of its old commit. Every round looks
    /// whether there is news.
    Waiting,
    /// It is a commit that nothing reaches, and Git can still name what took its place. Every round looks at it.
    Unreached,
    /// It stays for the next round.
    Postponed,
    /// It is a rewrite whose links went to a commit that is not there. When no rewrite is left it is known whether another
    /// one leads on from there, and whether that one was handled.
    Passed,
    /// It stays, and the failure is counted.
    Failed,
    /// It is moved to `events/failed/` at once, because no other try can go better.
    SetAside,
}

/// Why the handling of an event failed.
type Failure = (Operation, Kind, Option<About>);

/// What every step knows.
#[derive(Debug, Clone)]
struct Round {
    batch: Batch,
    /// The commit of each event that has one.
    commits: BTreeMap<EventName, CommitId>,
    /// The rewrites for which there is no news.
    resting: Vec<Queued<event::Rewrite>>,
    /// These and the commits for which there is none. Nobody judged them.
    idle: BTreeSet<EventName>,
    /// Those of the commits that took the place of others that a ref reaches.
    here: BTreeSet<CommitId>,
    /// The commits that Git made on the way to a squash.
    temporary: BTreeSet<CommitId>,
    carried: Carried,
    /// The commits that nothing reaches, each with the time at which a drain first found it so.
    unreached: BTreeMap<EventName, Time>,
    /// None when the file is of a newer version. Then nothing is counted.
    tried: Option<Tried>,
    now: Time,
    is_paused: bool,
    worktrees: Vec<AbsolutePath>,
    states: BTreeMap<SessionKey, SessionState>,
    /// Candidate selection only. Never part of the directories reported by hooks or of a scope decision.
    inferred: BTreeMap<SessionKey, BTreeSet<AbsolutePath>>,
    /// Those of which a state file told that this version can use.
    filed: BTreeSet<SessionKey>,
    /// The sessions whose state is to be written.
    changed: BTreeSet<SessionKey>,
    /// The sessions whose state file is there and cannot be used. It is not written over.
    barred: BTreeSet<SessionId>,
    /// The sessions whose state file is damaged. It counts as none, and is written again.
    damaged: BTreeSet<SessionId>,
    /// As in [`Opening::news`].
    news: BTreeSet<SessionKey>,
    /// The decisions that watched files which have changed since.
    changed_files: BTreeSet<EventName>,
    /// The sessions whose first state this round obtained from a marker search.
    found: BTreeSet<SessionKey>,
    /// Why nobody knows all sessions that can have made a commit.
    unlisted: Option<Unlisted>,
    families: BTreeMap<SessionKey, Family>,
    /// The families whose captures are written.
    to_store: BTreeSet<SessionKey>,
    /// The sessions that were looked at for each commit that this round had to decide. What they said is no news for it.
    known: BTreeMap<EventName, BTreeSet<SessionKey>>,
    /// Of the events for which it is known.
    fates: BTreeMap<EventName, Fate>,
    failures: BTreeMap<EventName, Failure>,
    lines: Lines,
    /// Whether the round did something that no other round of this drain did.
    has_settled: bool,
    /// Whether an event stays because the state file of its session could not be written.
    lacks_state: bool,
}

impl Round {
    /// Counts a failure of an event of a session, which holds up the commits that the session can have made.
    fn fail_session(&mut self, event: EventName, session: &SessionKey, failure: Failure) {
        self.carried.asking.insert(event, session.clone());
        let failed = Failed::Session(session.clone());
        self.carried.failures.insert(event, failed);
        self.fail(event, failure);
    }

    /// Leaves an event of a session in the queue, with which nothing is wrong. When it asks for a capture, it is tried again for that.
    fn keep_session(&mut self, event: &Queued<event::Session>, asks: bool) {
        self.fates.insert(event.name, Fate::Kept);
        if asks {
            let session = event.event.session.clone();
            self.carried.asking.insert(event.name, session);
        }
    }

    fn fail(&mut self, event: EventName, failure: Failure) {
        self.fates.insert(event, Fate::Failed);
        self.failures.insert(event, failure);
    }

    /// Adds an event to the state of its session. What a damaged file said is not known. If it can have said that the session
    /// was outside, it did.
    fn fold(&mut self, event: &event::Session) {
        let session = &event.session;
        let is_lost = self.damaged.contains(session.id()) && can_be_outside(session.provider());
        let event = event::Session {
            is_outside: event.is_outside || is_lost,
            ..event.clone()
        };
        let old = self.states.remove(session);
        if let Some(new) = SessionState::fold(old.clone(), [&event]) {
            if old.as_ref() != Some(&new) {
                self.changed.insert(session.clone());
            }
            self.states.insert(session.clone(), new);
        }
    }

    /// The question about the transcript of a session with a state.
    fn look_at<'r>(&'r self, session: &SessionKey, is_required: bool) -> Option<LookAt<'r>> {
        let state = self.states.get(session)?;
        Some(LookAt {
            session: state.session(),
            transcript: state.transcript(),
            directories: state.directories().collect(),
            workspaces_missing: state.workspaces_missing(),
            is_outside: state.is_outside(),
            last: state.last(),
            is_required,
        })
    }

    /// A parent end closes a known child, including one just discovered by a marker. A later
    /// event of the child wins. Never infer a relation from a name or from directories.
    fn end_children(&mut self) {
        for (main, family) in &self.families {
            for (child, looked) in family.members(main) {
                let parent = family
                    .facts_of(child, looked)
                    .and_then(|facts| facts.parent());
                let Some(parent) = parent.and_then(|key| self.states.get(key)) else {
                    continue;
                };
                if parent.is_open() {
                    continue;
                }
                let at = parent.last();
                if let Some(state) = self.states.get_mut(child)
                    && state.is_open()
                    && state.last() <= at
                {
                    state.end(at);
                    self.changed.insert(child.clone());
                }
            }
        }
    }

    /// Takes the answer about a session. None is one that failed.
    fn admit(&mut self, session: &SessionKey, family: Option<Family>) {
        let unread = || Family::alone(super::Looked::Failed(Fault::Unreadable));
        let family = family.unwrap_or_else(unread).within_limits();
        if family.subs.left_out() > 0 {
            let count = family.subs.left_out();
            self.lines.left_out(session.id().clone(), count);
        }
        // A pause can begin during capture, or defer a look for another commit.
        if family.main == super::Looked::Paused {
            self.carried.paused_work.insert(session.clone());
        } else {
            self.carried.paused_work.remove(session);
        }
        if let Some(facts) = family.main.facts() {
            self.infer_work(session, facts);
        }
        self.families.insert(session.clone(), family);
    }
}
