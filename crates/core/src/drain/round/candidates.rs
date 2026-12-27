//! The step of a round that looks at the candidates of the commits, and for the sessions that only a marker names.

use std::collections::{BTreeMap, BTreeSet};

use super::commits::Case;
use super::decision::Weighed;
use super::{About, Fate, LookAt, Round};
use crate::drain::{Family, Fault, Kind, Looked, Operation, Refused, SessionState, is_over};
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

impl<'l> Matched<'l> {
    /// The commit whose transcripts are required, however large they are: the first that no round of this drain has judged. So
    /// every round judges one more, and none that is judged again and again takes the room of those after it.
    fn first(&self) -> Option<&Case> {
        let settled = &self.round.carried.settled;
        let mut cases = self.cases.iter();
        let new = cases.find(|case| !settled.has_judged(&case.name));
        new.or(self.cases.first())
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

    fn to_look_at(&self) -> BTreeSet<&SessionKey> {
        let candidates = self.cases.iter().flat_map(|case| &case.candidates.sessions);
        candidates
            .filter(|session| !self.round.families.contains_key(*session))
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

    /// Takes what the shell found, by session.
    pub fn answer(
        mut self,
        mut families: BTreeMap<SessionKey, Family>,
        mut searched: BTreeMap<SessionKey, Searched>,
    ) -> Weighed<'l> {
        let sessions: Vec<SessionKey> = self.to_look_at().into_iter().cloned().collect();
        let wanted = self.searches().into_iter();
        let wanted: Vec<SessionKey> = wanted.map(|search| search.session.clone()).collect();
        let mut round = self.round;
        for session in sessions {
            let family = families.remove(&session);
            round.admit(&session, family);
        }
        let mut found = BTreeMap::new();
        let mut absent = BTreeSet::new();
        let mut failed: BTreeMap<SessionKey, Fault> = BTreeMap::new();
        for session in wanted {
            match searched.remove(&session) {
                Some(Searched::Found { transcript, family }) => match family.main {
                    // The adapter decides from the content whether a file is that of the session.
                    Looked::Refused(Refused::OtherSession | Refused::Begun)
                    | Looked::Failed(Fault::Missing) => {
                        absent.insert(session);
                    }
                    Looked::Refused(Refused::Outside) => {
                        let about = Some(About::Session(session.id().clone()));
                        round.lines.note(Operation::Capture, Kind::Outside, about);
                        absent.insert(session);
                    }
                    Looked::Failed(fault) => {
                        failed.insert(session, fault);
                    }
                    _ => {
                        round.admit(&session, Some(*family));
                        found.insert(session, (Phase::Start, Some(transcript)));
                    }
                },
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
            let sessions = case.candidates.sessions.iter().cloned();
            round.known.insert(case.name, sessions.collect());
            if let Some(kind) = round.missing(case) {
                round.fail(case.name, case.failure(kind));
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
    /// Why a commit cannot be decided now: a session that can have made it was not read, in this round or an earlier one
    /// of the drain, and is looked at once more for its own event. Without this the link would be lost, because nobody decides again about a commit whose event is gone. An
    /// open session is waited for in any case, and one without an event may never be readable again.
    fn missing(&self, case: &Case) -> Option<Kind> {
        if !self.carried.unread_states.is_empty() {
            return Some(Kind::State);
        }
        let is_last = is_over(case.event.at, self.now);
        let is_waited_for = |session: &SessionKey| {
            let state = self.states.get(session);
            !is_last && state.is_some_and(SessionState::is_open)
        };
        case.candidates.sessions.iter().find_map(|main| {
            let before = self.carried.failed.get(main).copied();
            if let Some(kind) = before.filter(|_| !is_waited_for(main)) {
                return Some(kind);
            }
            let family = self.families.get(main);
            let family = family.filter(|_| self.to_store.contains(main))?;
            family.members(main).find_map(|(session, looked)| {
                let fault = looked.failed().filter(|_| !is_waited_for(session))?;
                Some(Kind::from(fault))
            })
        })
    }
}
