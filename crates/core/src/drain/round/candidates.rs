//! The step of a round that looks at the candidates of the commits, and for the sessions that only a marker names.

use std::collections::{BTreeMap, BTreeSet};

use super::commits::Case;
use super::decision::Weighed;
use super::{About, Fate, LookAt, Round};
use crate::drain::{
    Family, Fault, Kind, Looked, Operation, Refused, SessionFacts, SessionState, is_over,
};
use crate::event::{self, AbsolutePath, Phase};
use crate::ids::{SessionKey, Time};
use crate::ledger::Ledger;

/// A round that knows the candidates of the commits that are there.
#[derive(Debug, Clone)]
pub struct Matched<'l> {
    pub(super) round: Round,
    pub(super) ledger: &'l Ledger,
    pub(super) cases: Vec<Case>,
}

/// A session of which a marker says the name and nothing says where its transcript is (ARCHITECTURE section 5.3). The
/// shell looks at the places that the adapter of the provider names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchFor<'r> {
    pub session: &'r SessionKey,
    /// The worktree of the commit, and the time of its event.
    pub worktree: &'r AbsolutePath,
    pub at: Time,
    /// As in `LookAt`.
    pub is_required: bool,
}

/// What came of a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Searched {
    /// There is a file, and this is what a look at it gave.
    Found {
        transcript: AbsolutePath,
        family: Box<Family>,
    },
    /// There is none, but the store has the session, and this is what its facts gave. `transcript` is the file of the last
    /// capture, if this clone made it.
    Stored {
        transcript: Option<AbsolutePath>,
        family: Box<Family>,
    },
    NotFound,
    /// The places could not be looked at.
    Failed(Fault),
}

/// What the shell found out about the candidates, by session.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LookedAt {
    /// Those of [`Matched::sessions`].
    pub families: BTreeMap<SessionKey, Family>,
    /// What came of [`Matched::searches`].
    pub searched: BTreeMap<SessionKey, Searched>,
    /// What the store has of each family of [`Matched::known`], as in [`Family::stored`].
    pub stored: BTreeMap<SessionKey, BTreeMap<SessionKey, SessionFacts>>,
}

impl<'l> Matched<'l> {
    /// The commit whose transcripts are required, however large they are: the first that no round of this drain has judged. So
    /// every round judges one more, and none that is judged again and again takes the room of those after it.
    fn first(&self) -> Option<&Case> {
        self.first_new().or(self.cases.first())
    }

    fn first_new(&self) -> Option<&Case> {
        let settled = &self.round.carried.settled;
        let mut cases = self.cases.iter();
        cases.find(|case| !settled.has_judged(&case.name))
    }

    /// The transcripts of the candidates that were not looked at yet. Those of one commit are required, and come first.
    pub fn sessions(&self) -> Vec<LookAt<'_>> {
        let first = self.first();
        let is_first =
            |session| first.is_some_and(|case| case.candidates.sessions.contains(session));
        let sessions = self.to_look_at().into_iter();
        let mut sessions: Vec<LookAt<'_>> = sessions
            .filter_map(|session| self.round.look_at(session, is_first(session)))
            .collect();
        sessions.sort_by_key(|session| !session.is_required);
        sessions
    }

    /// Those of the first commit that no round has judged are looked at once more when their events found no room: commits wait for
    /// the room of a session only until a round of this drain had it.
    fn to_look_at(&self) -> BTreeSet<&SessionKey> {
        let families = &self.round.families;
        let candidates = self.cases.iter().flat_map(|case| &case.candidates.sessions);
        let unknown = candidates.filter(|session| !families.contains_key(*session));
        let has_no_room = |session: &&SessionKey| {
            let family = families.get(*session);
            family.is_some_and(Family::has_no_room)
        };
        let first = self.first_new().into_iter();
        let first = first.flat_map(|case| &case.candidates.sessions);
        unknown.chain(first.filter(has_no_room)).collect()
    }

    /// Whether the shell says what the store has of the sessions whose files cannot be used ([`Family::stored`]). To find those
    /// whose files are gone it asks about every session of the store, so it is asked only here: when a commit is to be decided, and
    /// there is a session that can have made it.
    pub fn asks_store(&self) -> bool {
        self.cases.iter().any(Case::has_candidates)
    }

    /// The families of these commits that the round has looked at for a capture and does not look at again. The shell says what the
    /// store has of each.
    pub fn known(&self) -> Vec<(LookAt<'_>, &Family)> {
        let again = self.to_look_at();
        let candidates = self.cases.iter().flat_map(|case| &case.candidates.sessions);
        let known: BTreeSet<&SessionKey> = candidates.filter(|one| !again.contains(one)).collect();
        let known = known.into_iter();
        known
            .filter_map(|session| {
                let ask = self.round.look_at(session, false)?;
                Some((ask, self.round.families.get(session)?))
            })
            .collect()
    }

    /// The sessions to look for, each once: for the first commit whose marker names it.
    pub fn searches(&self) -> Vec<SearchFor<'_>> {
        let mut searches: BTreeMap<&SessionKey, SearchFor<'_>> = BTreeMap::new();
        let first = self.first();
        let is_first = |session| first.is_some_and(|case| case.candidates.search.contains(session));
        for case in &self.cases {
            for session in &case.candidates.search {
                searches.entry(session).or_insert(SearchFor {
                    session,
                    worktree: &case.event.worktree,
                    at: case.event.at,
                    is_required: is_first(session),
                });
            }
        }
        let mut searches: Vec<SearchFor<'_>> = searches.into_values().collect();
        searches.sort_by_key(|search| !search.is_required);
        searches
    }

    /// Takes what the shell found. When the store could not be asked, nobody knows which sessions the answers lack. Then each commit
    /// that a session can have made fails, and is not decided without one.
    pub fn answer(self, looked: Result<LookedAt, Fault>) -> Weighed<'l> {
        let is_whole = looked.as_ref().is_ok_and(|looked| {
            let mut known = self.known().into_iter();
            known.all(|(ask, _)| looked.stored.contains_key(ask.session))
        });
        match looked {
            Ok(looked) if is_whole => self.weigh(looked),
            // A question without an answer.
            looked => self.fail(looked.err().unwrap_or(Fault::Git)),
        }
    }

    /// Fails the commits that a session can have made.
    fn fail(self, fault: Fault) -> Weighed<'l> {
        let mut round = self.round;
        let mut cases = self.cases;
        cases.retain(|case| {
            if case.has_candidates() {
                round.fail(case.name, case.failure(Kind::from(fault)));
            }
            !case.has_candidates()
        });
        Weighed {
            round,
            ledger: self.ledger,
            cases,
        }
    }

    fn weigh(mut self, looked: LookedAt) -> Weighed<'l> {
        let LookedAt {
            mut families,
            mut searched,
            stored,
        } = looked;
        let sessions: Vec<SessionKey> = self.to_look_at().into_iter().cloned().collect();
        let wanted = self.searches().into_iter();
        let wanted: Vec<SessionKey> = wanted.map(|search| search.session.clone()).collect();
        let mut round = self.round;
        for session in sessions {
            let family = families.remove(&session);
            round.admit(&session, family);
        }
        for (session, stored) in stored {
            if let Some(family) = round.families.get_mut(&session) {
                family.stored = stored;
            }
        }
        let mut found = BTreeMap::new();
        let mut absent = BTreeSet::new();
        let mut failed: BTreeMap<SessionKey, Fault> = BTreeMap::new();
        for session in wanted {
            match searched.remove(&session) {
                Some(Searched::Found { transcript, family }) => {
                    if family.main == Looked::Refused(Refused::Outside) {
                        let about = Some(About::Session(session.id().clone()));
                        round.lines.note(Operation::Capture, Kind::Outside, about);
                    }
                    match family.main {
                        // The adapter decides from the content whether a file is that of the session.
                        Looked::Refused(
                            Refused::OtherSession | Refused::Begun | Refused::Outside,
                        )
                        | Looked::Failed(Fault::Missing)
                            if !family.stored.contains_key(&session) =>
                        {
                            absent.insert(session);
                        }
                        Looked::Failed(fault) if !family.stored.contains_key(&session) => {
                            failed.insert(session, fault);
                        }
                        // The file is of use, or the store has what it said before.
                        _ => {
                            round.admit(&session, Some(*family));
                            found.insert(session, (Phase::Start, Some(transcript)));
                        }
                    }
                }
                Some(Searched::Stored { transcript, family }) => {
                    round.admit(&session, Some(*family));
                    found.insert(session, (Phase::End, transcript));
                }
                Some(Searched::NotFound) => {
                    absent.insert(session);
                }
                Some(Searched::Failed(fault)) => {
                    failed.insert(session, fault);
                }
                None => {
                    failed.insert(session, Fault::Unreadable);
                }
            }
        }
        let asked = round.asked();
        self.cases.retain_mut(|case| {
            let search = std::mem::take(&mut case.candidates.search);
            if let Some(fault) = search.iter().find_map(|session| failed.get(session)) {
                round.fail(case.name, case.failure(Kind::from(*fault)));
                return false;
            }
            // The marker says that there is such a session, so it is waited for until the commit's day is over.
            let is_awaited = search.iter().any(|session| absent.contains(session));
            for session in search {
                if let Some((phase, transcript)) = found.get(&session) {
                    if let Some(transcript) = transcript {
                        round.add_found(&session, *phase, transcript, &case.event);
                    }
                    case.candidates.sessions.push(session);
                }
            }
            // Of a sub-session whose file is gone the round has only what the store has.
            let families = case.candidates.sessions.iter();
            let families = families.filter_map(|main| Some((main, round.families.get(main)?)));
            let members = families.flat_map(|(main, family)| family.members(main));
            let members = members.map(|(session, _)| session.clone());
            round.known.insert(case.name, members.collect());
            if let Some(kind) = round.missing(case, &asked, None) {
                round.leave_without(case, kind);
                return false;
            }
            let families = case.candidates.sessions.iter();
            let families = families.filter_map(|session| round.families.get(session));
            let families: Vec<&Family> = families.collect();
            let fate = if is_awaited && !is_over(case.event.at, round.now) {
                Fate::Waiting
            } else if families.iter().any(|family| family.is_paused()) {
                // What the pause holds back is captured after it, and the commit is decided then.
                Fate::Kept
            } else if families.iter().any(|family| family.has_no_room()) {
                Fate::Postponed
            } else {
                return true;
            };
            round.fates.insert(case.name, fate);
            false
        });
        Weighed {
            round,
            ledger: self.ledger,
            cases: self.cases,
        }
    }
}

impl Round {
    /// A file that was found counts as if an event had named it. The commit shows the session at work, and nothing shows
    /// a turn or an end, so the event is a start. For one that only the store has, nothing will say more, so it is an end.
    fn add_found(
        &mut self,
        session: &SessionKey,
        phase: Phase,
        transcript: &AbsolutePath,
        by: &event::Commit,
    ) {
        let event = event::Session {
            at: by.at,
            session: session.clone(),
            phase,
            transcript: transcript.clone(),
            cwd: by.worktree.clone(),
            is_outside: false,
        };
        self.fold(&event);
    }
}

impl Round {
    /// The sessions with an event that asks for a capture and stays in the queue as long as that cannot be made: those of this round,
    /// also while capture is paused, and those that failed in an earlier one of the drain.
    pub(super) fn asked(&self) -> BTreeSet<SessionKey> {
        let failed = self.carried.failed.keys();
        let told = self.batch.sessions.iter().map(|queued| &queued.event);
        let told = told.filter(|event| event.phase != Phase::Start);
        let told = told.map(|event| &event.session);
        let asked = self.to_store.iter().chain(failed).chain(told);
        asked.cloned().collect()
    }

    /// Leaves a commit for which a session is [missing](Round::missing). While capture is paused the event of that one is not tried, so
    /// the commit waits with it, and no try is counted.
    pub(super) fn leave_without(&mut self, case: &Case, kind: Kind) {
        match self.is_paused {
            true => drop(self.fates.insert(case.name, Fate::Kept)),
            false => self.fail(case.name, case.failure(kind)),
        }
    }

    /// Why a commit cannot be decided now: a session that can have made it cannot be read in this round, and is looked at once more
    /// for an event of its own, which is among those that `asked`. Without this the link would be lost, because nobody decides again
    /// about a commit whose event is gone. An open session is waited for in any case, and one without an event may never be readable
    /// again.
    ///
    /// A session whose last capture reaches past the commit is not missing: the store has what it said of it. The time of the
    /// commit is None as long as Git was not asked for it, and then such a capture counts for the time being.
    pub(super) fn missing(
        &self,
        case: &Case,
        asked: &BTreeSet<SessionKey>,
        time: Option<Time>,
    ) -> Option<Kind> {
        if !self.carried.unread_states.is_empty() {
            return Some(Kind::State);
        }
        let is_last = is_over(case.event.at, self.now);
        let is_waited_for = |session: &SessionKey| {
            let state = self.states.get(session);
            !is_last && state.is_some_and(SessionState::is_open)
        };
        case.candidates.sessions.iter().find_map(|main| {
            let family = self.families.get(main)?;
            family.members(main).find_map(|(session, looked)| {
                let fault = looked.failed().filter(|_| !is_waited_for(session))?;
                let is_asked = asked.contains(main) || asked.contains(session);
                let is_past = |facts: &SessionFacts| {
                    let last = facts.last();
                    time.is_none_or(|time| last.is_some_and(|last| last > time))
                };
                let is_stored = family.stored.get(session).is_some_and(is_past);
                (is_asked && !is_stored).then(|| Kind::from(fault))
            })
        })
    }
}
