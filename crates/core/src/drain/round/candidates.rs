//! The step of a round that looks at the candidates of the commits, and for the sessions that only a marker names.

use std::collections::{BTreeMap, BTreeSet};

use super::commits::Case;
use super::decision::Weighed;
use super::{Fate, LookAt, Round};
use crate::drain::{Family, Fault, Kind, Looked, Refused, SessionState, is_over};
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
    NotFound,
    /// The places could not be looked at.
    Failed(Fault),
}

impl<'l> Matched<'l> {
    /// The transcripts of the candidates that were not looked at yet. Those of the first commit are required, and come
    /// first.
    pub fn sessions(&self) -> Vec<LookAt<'_>> {
        let first = self.cases.first();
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
        for (index, case) in self.cases.iter().enumerate() {
            for session in &case.candidates.search {
                searches.entry(session).or_insert(SearchFor {
                    session,
                    worktree: &case.event.worktree,
                    at: case.event.at,
                    is_required: index == 0,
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
        let mut failed: BTreeMap<SessionKey, Fault> = BTreeMap::new();
        for session in wanted {
            match searched.remove(&session) {
                Some(Searched::Found { transcript, family }) => match family.main {
                    // The adapter decides from the content whether a file is that of the session.
                    Looked::Refused(Refused::OtherSession) | Looked::Failed(Fault::Missing) => {}
                    Looked::Failed(fault) => {
                        failed.insert(session, fault);
                    }
                    _ => {
                        round.admit(&session, Some(*family));
                        found.insert(session, transcript);
                    }
                },
                Some(Searched::NotFound) => {}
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
            for session in search {
                if let Some(transcript) = found.get(&session) {
                    round.add_found(&session, transcript, &case.event);
                    case.candidates.sessions.push(session);
                }
            }
            if let Some(kind) = round.missing(case) {
                round.fail(case.name, case.failure(kind));
                return false;
            }
            let families = case.candidates.sessions.iter();
            let mut families = families.filter_map(|session| round.families.get(session));
            let is_postponed = families.any(Family::has_no_room);
            if is_postponed {
                round.fates.insert(case.name, Fate::Postponed);
            }
            !is_postponed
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
    /// a turn or an end, so the event is a start.
    fn add_found(&mut self, session: &SessionKey, transcript: &AbsolutePath, by: &event::Commit) {
        let event = event::Session {
            at: by.at,
            session: session.clone(),
            phase: Phase::Start,
            transcript: transcript.clone(),
            cwd: by.worktree.clone(),
        };
        let state = self.states.remove(session);
        if let Some(state) = SessionState::fold(state, [&event]) {
            self.states.insert(session.clone(), state);
            self.changed.insert(session.clone());
        }
    }
}

impl Round {
    /// Why a commit cannot be decided now: a session that can have made it was not read, and is looked at once more for its
    /// own event. Without this the link would be lost, because nobody decides again about a commit whose event is gone. An
    /// open session is waited for in any case, and one without an event may never be readable again.
    fn missing(&self, case: &Case) -> Option<Kind> {
        if self.has_unread_state {
            return Some(Kind::State);
        }
        let is_last = is_over(case.event.at, self.now);
        let candidates = case.candidates.sessions.iter();
        let tried_again = candidates.filter(|session| self.to_store.contains(*session));
        let families = tried_again.filter_map(|main| Some((main, self.families.get(main)?)));
        let mut members = families.flat_map(|(main, family)| family.members(main));
        members.find_map(|(session, looked)| match looked {
            Looked::Failed(fault @ (Fault::Unreadable | Fault::Git)) => {
                let is_open = self.states.get(session).is_some_and(SessionState::is_open);
                (is_last || !is_open).then(|| Kind::from(*fault))
            }
            _ => None,
        })
    }
}
