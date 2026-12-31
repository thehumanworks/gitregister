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
        // What is found counts for every commit, so one in the worktree of the first commit is a session that can have made that one.
        let first = self.first().map(|first| &first.event.worktree);
        let is_first = |session| {
            let mut there = self.cases.iter();
            there.any(|case| {
                Some(&case.event.worktree) == first && case.candidates.search.contains(session)
            })
        };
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

    /// Fails the commits that a session can have made, also one that nobody could look for.
    fn fail(self, fault: Fault) -> Weighed<'l> {
        let mut round = self.round;
        let mut cases = self.cases;
        let unsearched = cases
            .iter()
            .filter(|case| !case.candidates.search.is_empty());
        let unsearched = unsearched.map(|case| case.event.worktree.clone());
        let unsearched: BTreeSet<AbsolutePath> = unsearched.collect();
        cases.retain(|case| {
            let is_nameless = case.is_nameless() && unsearched.contains(&case.event.worktree);
            let can_fail = case.has_candidates() || is_nameless;
            if can_fail {
                round.fail(case.name, case.failure(Kind::from(fault)));
            }
            !can_fail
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
            searched,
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
        let results = round.take_searched(wanted, searched);
        // What was found counts for every commit, so all of it is known before the first one is matched.
        for case in &self.cases {
            for session in &case.candidates.search {
                if let Some((phase, Some(transcript))) = results.found.get(session) {
                    round.add_found(session, *phase, transcript, &case.event);
                }
            }
        }
        round.end_children();
        let failed_for = |case: &Case| {
            let mut search = case.candidates.search.iter();
            let fault = search.find_map(|session| results.failed.get(session));
            fault.copied()
        };
        let cases = self.cases.iter();
        let unsearched =
            cases.filter_map(|case| Some((case.event.worktree.clone(), failed_for(case)?)));
        let unsearched: BTreeMap<AbsolutePath, Fault> = unsearched.collect();
        let asked = round.asked();
        let awaiting = round.awaiting_work(&self.cases, |case| failed_for(case).is_some());
        self.cases.retain_mut(|case| {
            // The session that nobody could look for can have made each commit there.
            let there = unsearched.get(&case.event.worktree).copied();
            let there = there.filter(|_| case.is_nameless());
            let fault = failed_for(case).or(there);
            if let Some(fault) = fault {
                // A pause also prevents the search itself. Keep every commit that
                // could depend on it, without spending a try.
                round.leave_without(case, Kind::from(fault));
                return false;
            }
            let is_awaited = round.complete(case, &results);
            if let Some(kind) = round.missing(case, &asked, None) {
                round.leave_without(case, kind);
                return false;
            }
            let fate = match round.fate_undecided(case, is_awaited) {
                Some(fate) => fate,
                None if awaiting.contains(&case.name) => Fate::Kept,
                None => return true,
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

/// What came of the searches, by session.
#[derive(Debug, Default)]
struct Results {
    /// Those of which there is something, with the phase that it shows, and the file if there is one.
    found: BTreeMap<SessionKey, (Phase, Option<AbsolutePath>)>,
    absent: BTreeSet<SessionKey>,
    failed: BTreeMap<SessionKey, Fault>,
}

impl Round {
    /// Takes the answers about the sessions that the shell looked for.
    fn take_searched(
        &mut self,
        wanted: Vec<SessionKey>,
        mut searched: BTreeMap<SessionKey, Searched>,
    ) -> Results {
        let mut results = Results::default();
        for session in wanted {
            let answer = searched.remove(&session);
            match answer.unwrap_or(Searched::Failed(Fault::Unreadable)) {
                Searched::Found { transcript, family } => {
                    if family.main == Looked::Refused(Refused::Outside) {
                        let about = Some(About::Session(session.id().clone()));
                        self.lines.note(Operation::Capture, Kind::Outside, about);
                    }
                    match family.main {
                        // The adapter decides from the content whether a file is that of the session.
                        Looked::Refused(
                            Refused::OtherSession | Refused::Begun | Refused::Outside,
                        )
                        | Looked::Failed(Fault::Missing)
                            if !family.stored.contains_key(&session) =>
                        {
                            results.absent.insert(session);
                        }
                        // The file is of use, or the store has what it said before. Or it cannot be read now, and is waited for.
                        _ => {
                            self.admit(&session, Some(*family));
                            let found = (Phase::Start, Some(transcript));
                            results.found.insert(session, found);
                        }
                    }
                }
                Searched::Stored { transcript, family } => {
                    self.admit(&session, Some(*family));
                    results.found.insert(session, (Phase::End, transcript));
                }
                Searched::NotFound => {
                    results.absent.insert(session);
                }
                Searched::Failed(fault) => {
                    results.failed.insert(session, fault);
                }
            }
        }
        results
    }

    /// Adds what the searches gave to the candidates of a commit, and notes whom it knows by now. Says whether the marker names a
    /// session of which there is nothing.
    fn complete(&mut self, case: &mut Case, results: &Results) -> bool {
        case.candidates = self.candidates(&case.event);
        let search = std::mem::take(&mut case.candidates.search);
        let is_awaited = search.iter().any(|one| results.absent.contains(one));
        // Of the others only the store has something, and no state says where they work.
        let stored = search.into_iter();
        let stored = stored.filter(|session| results.found.contains_key(session));
        case.candidates.sessions.extend(stored);
        // Of a sub-session whose file is gone the round has only what the store has.
        let families = case.candidates.sessions.iter();
        let families = families.filter_map(|main| Some((main, self.families.get(main)?)));
        let members = families.flat_map(|(main, family)| family.members(main));
        let members = members.map(|(session, _)| session.clone());
        self.known.insert(case.name, members.collect());
        is_awaited
    }

    /// What becomes of a commit that this round does not decide, although nothing failed.
    fn fate_undecided(&self, case: &Case, is_awaited: bool) -> Option<Fate> {
        let sessions = case.candidates.sessions.iter();
        let families = sessions.clone();
        let families = families.filter_map(|session| self.families.get(session));
        let families: Vec<&Family> = families.collect();
        if families.len() < sessions.len() {
            // The round has not looked at one of them. The next one does.
            Some(Fate::Postponed)
        } else if is_awaited && !is_over(case.event.at, self.now) {
            // The marker says that there is such a session, so it is waited for until the commit's day is over.
            Some(Fate::Waiting)
        } else if families.iter().any(|family| family.is_paused()) {
            // What the pause holds back is captured after it, and the commit is decided then.
            Some(Fate::Kept)
        } else if families.iter().any(|family| family.has_no_room()) {
            Some(Fate::Postponed)
        } else {
            None
        }
    }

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
            also: Vec::new(),
            is_outside: false,
        };
        if !self.states.contains_key(session) {
            self.found.insert(session.clone());
        }
        self.fold(&event);
    }

    /// The sessions with an event that asks for a capture and stays in the queue as long as that cannot be made: those of this round,
    /// also while capture is paused, and those that an earlier one left there.
    pub(super) fn asked(&self) -> BTreeSet<SessionKey> {
        let earlier = self.carried.asking.values();
        let told = self.batch.sessions.iter().map(|queued| &queued.event);
        let told = told.filter(|event| event.phase != Phase::Start);
        let told = told.map(|event| &event.session);
        let asked = self.to_store.iter().chain(earlier).chain(told);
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
    /// For a sub-session that cannot be read the event of the main session is tried again too. For one whose file is gone it is not, so
    /// only an event of its own counts. That one had its own look at the file.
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
        let is_past = |facts: &SessionFacts| {
            let last = facts.last();
            time.is_none_or(|time| last.is_some_and(|last| last > time))
        };
        case.candidates.sessions.iter().find_map(|main| {
            let family = self.families.get(main)?;
            let mut unread = family.members(main).find_map(|(session, looked)| {
                let fault = looked.failed().filter(|_| !is_waited_for(session))?;
                let is_asked = asked.contains(main) || asked.contains(session);
                let is_stored = family.stored.get(session).is_some_and(is_past);
                (is_asked && !is_stored).then(|| Kind::from(fault))
            });
            let is_there = |session: &SessionKey| {
                let own = self.families.get(session);
                own.is_some_and(|own| own.main.failed().is_none())
            };
            let is_lost = |(session, facts): (&SessionKey, &SessionFacts)| {
                let is_unread = asked.contains(session) && !is_there(session);
                is_unread && !is_waited_for(session) && !is_past(facts)
            };
            if unread.is_none() && family.gone(main).any(is_lost) {
                unread = Some(Kind::Missing);
            }
            unread
        })
    }
}
