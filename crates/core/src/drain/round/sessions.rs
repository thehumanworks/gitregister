//! The first steps of a round: what the sessions said, and which of them are captured.

use std::collections::{BTreeMap, BTreeSet};

use super::commits::Case;
use super::{About, Captured, Fate, Found, LookAt, Round, States, Unlisted};
use crate::drain::commits::{CANDIDATE_FOR, MAX_CANDIDATES};
use crate::drain::{Family, Kind, Operation, Parsed, SessionFacts, SessionState};
use crate::event::{AbsolutePath, EventName, Phase};
use crate::ids::{SessionId, SessionKey};
use crate::link::Place;

/// A round that knows its events.
#[derive(Debug, Clone)]
pub struct Begun {
    pub(super) round: Round,
}

impl Begun {
    /// Only a reason to reconsider these waiting commits. The ordinary rules still choose all sessions and links.
    pub fn changed_files(mut self, events: BTreeSet<EventName>) -> Self {
        self.round.changed_files = events;
        self
    }

    /// The state files that the shell reads.
    pub fn states(&self) -> States {
        let batch = &self.round.batch;
        if !batch.commits.is_empty() {
            return States::All;
        }
        States::Of(self.sessions())
    }

    /// The sessions that have an event in this round. Their state files are read also when the others cannot be listed.
    pub fn sessions(&self) -> BTreeSet<SessionId> {
        let sessions = self.round.batch.sessions.iter();
        let ids = sessions.map(|queued| queued.event.session.id().clone());
        ids.collect()
    }

    /// Says that the files are not all that there are, so that a session is not known that can have made a commit.
    pub fn unlisted(mut self, why: Unlisted) -> Begun {
        self.round.unlisted = Some(why);
        self
    }

    /// Takes the state files, by the names that they have.
    pub fn answer(self, files: BTreeMap<SessionId, Found>) -> Folded {
        let mut round = self.round;
        let mut unreadable = BTreeSet::new();
        for (id, found) in files {
            match found {
                Found::Bytes(Ok(Parsed::Known(state))) if *state.session().id() == id => {
                    round.states.insert(state.session().clone(), state);
                }
                Found::Bytes(Ok(Parsed::Known(_)) | Err(_)) => {
                    round.damaged.insert(id);
                }
                Found::Bytes(Ok(Parsed::Newer)) => {
                    round.barred.insert(id);
                }
                Found::Unreadable => {
                    unreadable.insert(id.clone());
                    round.barred.insert(id);
                }
            }
        }
        round.filed = round.states.keys().cloned().collect();
        // What this turn could not write takes the place of what the file says, and the write is tried again.
        for (session, state) in &round.carried.unwritten {
            round.states.insert(session.clone(), state.clone());
            if !round.barred.contains(session.id()) {
                round.changed.insert(session.clone());
            }
        }
        let taken = round.batch.sessions.iter();
        let taken = taken.map(|queued| (queued.name, queued.event.session.id()));
        let stayed = round.batch.stayed.iter();
        let stayed = stayed.map(|(event, session)| (*event, session));
        let unread = taken.chain(stayed);
        let unread = unread.filter(|(_, session)| unreadable.contains(*session));
        let unread = unread.map(|(event, _)| event);
        round.carried.unread_states.extend(unread);
        let mut to_capture = BTreeSet::new();
        for queued in std::mem::take(&mut round.batch.sessions) {
            let session = &queued.event.session;
            if round.barred.contains(session.id()) {
                if unreadable.contains(session.id()) && !round.is_paused {
                    let about = Some(About::Session(session.id().clone()));
                    let failure = (Operation::Capture, Kind::State, about);
                    round.fail_session(queued.name, session, failure);
                } else {
                    round.fates.insert(queued.name, Fate::Kept);
                }
                continue;
            }
            if queued.event.phase == Phase::ChildEnd
                && !(round.filed.contains(session)
                    && round
                        .states
                        .get(session)
                        .is_some_and(|state| state.accepts_end(&queued.event)))
            {
                // This is neither permission to capture nor a first event after an import.
                round.fates.insert(queued.name, Fate::Settled);
                continue;
            }
            // One of which something is known can have been captured as one that stayed in the repository.
            let is_known =
                round.states.contains_key(session) || round.damaged.contains(session.id());
            round.fold(&queued.event);
            let state = round.states.get(session);
            let is_outside = is_known && state.is_some_and(SessionState::is_outside);
            if queued.event.phase != Phase::Start || is_outside {
                if round.is_paused {
                    round.carried.paused_work.insert(session.clone());
                } else {
                    to_capture.insert(session.clone());
                }
            }
            round.batch.sessions.push(queued);
        }
        round.to_store.clone_from(&to_capture);
        Folded { round }
    }
}

/// A round that knows the states of the sessions.
#[derive(Debug, Clone)]
pub struct Folded {
    round: Round,
}

impl Round {
    /// The same bounded set for direct evidence and for work a pause leaves unknown.
    fn work_targets(&self) -> BTreeSet<&AbsolutePath> {
        let targets: BTreeSet<_> = self
            .batch
            .commits
            .iter()
            .map(|queued| &queued.event.worktree)
            .collect();
        targets
            .into_iter()
            .take(MAX_CANDIDATES)
            .filter(|tree| self.worktrees.contains(tree))
            .collect()
    }

    /// A queued capture or a marker search can first disclose work in another checkout
    /// (D104, D106). Keep the decision, never infer a candidate from the pause itself.
    pub(super) fn awaiting_work(
        &self,
        cases: &[Case],
        unsearched: impl Fn(&Case) -> bool,
    ) -> BTreeSet<EventName> {
        if self.worktrees.len() < 2 {
            return BTreeSet::new();
        }
        let last = self
            .carried
            .paused_work
            .iter()
            .filter_map(|session| self.states.get(session))
            .filter(|state| !state.has_more_directories())
            .map(SessionState::last);
        // A successful search folds a start at the time of the naming commit.
        let searches = cases
            .iter()
            .filter(|case| self.is_paused && unsearched(case));
        let Some(latest) = last.chain(searches.map(|case| case.event.at)).max() else {
            return BTreeSet::new();
        };
        let targets = self.work_targets();
        let until = latest.seconds().saturating_add(CANDIDATE_FOR);
        cases
            .iter()
            .filter(|case| {
                case.event.at.seconds() <= until && targets.contains(&case.event.worktree)
            })
            .map(|case| case.name)
            .collect()
    }

    /// Only worktrees with commits this round matter. A path with no absolute, unambiguous location
    /// names none. Neither this lookup nor the paths it examines are written to a state file.
    pub(super) fn infer_work(&mut self, session: &SessionKey, facts: &SessionFacts) {
        if self.worktrees.len() < 2 || self.batch.commits.is_empty() {
            return;
        }
        let trees: Vec<_> = self.worktrees.iter().map(AbsolutePath::as_str).collect();
        let found = self.work_targets().into_iter().filter(|tree| {
            let place = Place::new(tree.as_str(), &trees);
            facts.work_paths().any(|path| place.below(path).is_some())
        });
        let found = found.cloned().collect();
        self.inferred.insert(session.clone(), found);
    }
}

impl Folded {
    /// The newest sessions which could have worked in a second worktree. Only these local
    /// redacted facts may be consulted in addition to the ordinary capture work.
    pub fn elsewhere(&self) -> Vec<(SessionKey, AbsolutePath)> {
        let round = &self.round;
        if round.worktrees.len() < 2 || round.is_paused {
            return Vec::new();
        }
        let Some(first) = round
            .batch
            .commits
            .iter()
            .map(|queued| queued.event.at)
            .min()
        else {
            return Vec::new();
        };
        let mut sessions: Vec<_> = round
            .states
            .values()
            .filter(|state| {
                !round.to_store.contains(state.session())
                    && !state.has_more_directories()
                    && state.last().seconds().saturating_add(CANDIDATE_FOR) >= first.seconds()
            })
            .collect();
        sessions.sort_by_key(|state| std::cmp::Reverse(state.last()));
        sessions
            .into_iter()
            .take(MAX_CANDIDATES)
            .map(|state| (state.session().clone(), state.transcript().clone()))
            .collect()
    }

    /// The shell has checked the snapshot against the current capture for this session.
    pub fn saw_work(&mut self, session: &SessionKey, facts: &SessionFacts) {
        self.round.infer_work(session, facts);
    }

    /// The transcripts of the sessions to capture: those that stopped or ended, and those that began again and were outside.
    pub fn sessions(&self) -> Vec<LookAt<'_>> {
        let sessions = self.round.to_store.iter();
        sessions
            .filter_map(|session| self.round.look_at(session, false))
            .collect()
    }

    /// The sessions whose transcripts an earlier round of this drain had room for. When a round has not room for all, the shell looks
    /// first at those that are not among them, of whichever family they are, so that an agent that writes on between two rounds
    /// does not take the room from the others again and again (DECISIONS D92).
    pub fn had_room(&self) -> &BTreeSet<SessionKey> {
        self.round.carried.settled.looked()
    }

    /// Whether commits are in the queue, so that the shell says which sessions are above the main ones ([`Family::above`]). What the
    /// store has of them is not asked here: while the commits only wait, nobody needs it ([`Matched::asks_store`](super::Matched::asks_store)).
    pub fn has_commits(&self) -> bool {
        !self.round.batch.commits.is_empty()
    }

    /// Takes what the shell found, by session.
    pub fn answer(self, mut families: BTreeMap<SessionKey, Family>) -> Captured {
        let mut round = self.round;
        for session in round.to_store.clone() {
            let family = families.remove(&session);
            let family = family.map(Family::for_capture);
            round.admit(&session, family);
        }
        round.end_children();
        let above = BTreeMap::new();
        Captured { round, above }
    }
}
