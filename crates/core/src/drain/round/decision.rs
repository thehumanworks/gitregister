//! The step of a round that decides the commits, and what it records.

use std::collections::{BTreeMap, BTreeSet};

use super::commits::Case;
use super::{Fate, Round};
use crate::drain::{
    Candidates, Fault, History, Kind, Looked, Member, Presence, SessionState, decide, paths, to_add,
};
use crate::event::EventName;
use crate::ids::{CommitId, SessionKey};
use crate::ledger::Ledger;
use crate::record::{Link, Record};

impl Round {
    /// The sessions of a decision: the candidates and those that they started.
    fn members<'r>(&'r self, candidates: &'r Candidates) -> BTreeMap<SessionKey, Member<'r>> {
        let mut members = BTreeMap::new();
        for main in &candidates.sessions {
            let Some(family) = self.families.get(main) else {
                continue;
            };
            for (session, looked) in family.members(main) {
                // Only an event says that a session is open, and most sub-sessions have none.
                let state = self.states.get(session);
                let is_open = state.is_some_and(SessionState::is_open);
                let is_unread =
                    looked.failed().is_some() || self.carried.failed.contains_key(session);
                let member = Member {
                    facts: looked.facts(),
                    presence: match (is_open, is_unread) {
                        (false, _) => Presence::Closed,
                        (true, false) => Presence::Open,
                        (true, true) => Presence::Unread,
                    },
                };
                members.entry(session.clone()).or_insert(member);
            }
        }
        members
    }

    /// Whether the user wants no record of the session. The decision knows it all the same: a marker that names it must not
    /// count for another session.
    fn is_excluded(&self, candidates: &Candidates, session: &SessionKey) -> bool {
        let families = candidates.sessions.iter();
        let families = families.filter_map(|main| Some((main, self.families.get(main)?)));
        let mut members = families.flat_map(|(main, family)| family.members(main));
        members.any(|(member, looked)| member == session && *looked == Looked::Excluded)
    }
}

/// A round that knows the sessions of each decision.
#[derive(Debug, Clone)]
pub struct Weighed<'l> {
    pub(super) round: Round,
    pub(super) ledger: &'l Ledger,
    pub(super) cases: Vec<Case>,
}

/// A question to Git about a commit: its committer time, which of `paths` it changed against its first parent, and for
/// each of these the time of the previous commit that changed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask<'r> {
    pub event: EventName,
    pub commit: &'r CommitId,
    /// The paths that a session edited, from the top of the worktree.
    pub paths: BTreeSet<String>,
}

impl Weighed<'_> {
    /// What the shell asks Git.
    pub fn commits(&self) -> Vec<Ask<'_>> {
        let ask = |case: &'_ Case| {
            let members = self.round.members(&case.candidates);
            paths(&case.event, &self.round.worktrees, &members)
        };
        let cases = self.cases.iter();
        cases
            .map(|case| Ask {
                event: case.name,
                commit: &case.event.commit,
                paths: ask(case),
            })
            .collect()
    }

    /// Takes what Git said, by event, and decides.
    pub fn answer(self, histories: &BTreeMap<EventName, Result<History, Fault>>) -> Drafted {
        let mut round = self.round;
        // The ledger does not have what this round adds, two events can be of one commit, and one can have been replaced.
        let mut added = Ledger::new();
        let mut records = Vec::new();
        let mut asked = BTreeMap::new();
        for case in self.cases {
            let failed = Err(Fault::Git);
            let history = match histories.get(&case.name).unwrap_or(&failed) {
                Ok(history) => history,
                Err(fault) => {
                    round.fail(case.name, case.failure(Kind::from(*fault)));
                    continue;
                }
            };
            let members = round.members(&case.candidates);
            let decided = decide(&case.event, history, &round.worktrees, &members, round.now);
            let decided = decided.and_then(|mut decided| {
                let links = &mut decided.links;
                links.retain(|link| !round.is_excluded(&case.candidates, link.session()));
                let lacking = to_add(&decided.links, self.ledger)?;
                let new = to_add(&decided.links, &added)?;
                Ok((decided, lacking, new))
            });
            let Ok((decided, lacking, mut new)) = decided else {
                round.fail(case.name, case.failure(Kind::Limit));
                continue;
            };
            let fate = match decided.is_early {
                true => Fate::Waiting,
                false => Fate::Settled,
            };
            round.fates.insert(case.name, fate);
            let linked = match round.is_paused {
                true => Vec::new(),
                false => round.linked_families(&case.candidates, &decided.links),
            };
            round.to_store.extend(linked.iter().cloned());
            let needs_records = !lacking.is_empty();
            new.retain(|record| lacking.contains(record) && added.insert(record.clone()));
            records.append(&mut new);
            let one = Asked {
                needs_records,
                linked,
            };
            asked.insert(case.name, one);
        }
        round.copy(self.ledger, &mut records, &mut asked);
        Drafted {
            round,
            records,
            asked,
        }
    }
}

impl Round {
    /// The candidates that a commit was linked to, themselves or by a session that they started. They are captured.
    fn linked_families(&self, candidates: &Candidates, links: &[Link]) -> Vec<SessionKey> {
        let is_linked = |main: &&SessionKey| {
            self.families.get(*main).is_some_and(|family| {
                let mut members = family.members(main);
                members.any(|(session, _)| links.iter().any(|link| link.session() == session))
            })
        };
        let candidates = candidates.sessions.iter();
        candidates.filter(is_linked).cloned().collect()
    }
}

/// A round that knows what it records.
#[derive(Debug, Clone)]
pub struct Drafted {
    pub(super) round: Round,
    /// The link records to add.
    pub(super) records: Vec<Record>,
    /// By commit event, of those that were decided.
    pub(super) asked: BTreeMap<EventName, Asked>,
}

/// What the store has to have before a commit event goes.
#[derive(Debug, Clone)]
pub(super) struct Asked {
    /// Whether it lacks a link record now. The plan has that record, for this event or another one.
    pub needs_records: bool,
    /// The candidates that are captured for the links.
    pub linked: Vec<SessionKey>,
}
