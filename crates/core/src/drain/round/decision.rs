//! The step of a round that decides the commits, and what it records.

use std::collections::{BTreeMap, BTreeSet};

use super::commits::Case;
use super::{Fate, Round};
use crate::drain::{
    Candidates, Decided, Family, Fault, History, Kind, Looked, Member, Presence, Refused,
    SessionState, decide, paths, to_add,
};
use crate::event::EventName;
use crate::ids::{CommitId, SessionKey};
use crate::ledger::Ledger;
use crate::record::{Link, Record};

impl Round {
    /// The sessions of a decision: the candidates and those that they started.
    fn members<'r>(&'r self, candidates: &'r Candidates) -> BTreeMap<SessionKey, Member<'r>> {
        let mut members = BTreeMap::new();
        let families = candidates.sessions.iter();
        let families = families.filter_map(|main| Some((main, self.families.get(main)?)));
        for (main, family) in families.clone() {
            for (session, looked) in family.members(main) {
                let facts = family.facts_of(session, looked);
                // The last capture says how far the session had come.
                let is_unread = facts.is_none()
                    && (*looked == Looked::Refused(Refused::Begun) || looked.failed().is_some());
                let member = Member {
                    facts,
                    presence: match (self.is_open(session), is_unread) {
                        (false, _) => Presence::Closed,
                        (true, false) => Presence::Open,
                        (true, true) => Presence::Unread,
                    },
                };
                members.entry(session.clone()).or_insert(member);
            }
        }
        // One that is gone for one family can have been found by another, which knows what its file says.
        for (main, family) in families {
            for (session, facts) in family.gone(main) {
                let member = Member {
                    facts: Some(facts),
                    presence: match self.is_open(session) {
                        false => Presence::Closed,
                        true => Presence::Open,
                    },
                };
                members.entry(session.clone()).or_insert(member);
            }
        }
        members
    }

    /// Only an event says that a session is open, and most sub-sessions have none.
    fn is_open(&self, session: &SessionKey) -> bool {
        let state = self.states.get(session);
        state.is_some_and(SessionState::is_open)
    }

    /// Whether the user wants no record of the session. The decision knows it all the same: a marker that names it must not
    /// count for another session.
    fn is_excluded(&self, candidates: &Candidates, session: &SessionKey) -> bool {
        let families = candidates.sessions.iter();
        let families = families.filter_map(|main| Some((main, self.families.get(main)?)));
        let mut members = families.flat_map(|(main, family)| family.members(main));
        members.any(|(member, looked)| {
            member == session && matches!(looked, Looked::Excluded | Looked::Withheld(_))
        })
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
        let mut draft = Draft {
            ledger: self.ledger,
            added: Ledger::new(),
            records: Vec::new(),
            asked: BTreeMap::new(),
        };
        let mut temporary = Vec::new();
        // Before the links bring more sessions to capture.
        let asked = round.asked();
        for case in self.cases {
            let failed = Err(Fault::Git);
            let history = match histories.get(&case.name).unwrap_or(&failed) {
                Ok(history) => history,
                Err(fault) => {
                    round.fail(case.name, case.failure(Kind::from(*fault)));
                    continue;
                }
            };
            if let Some(kind) = round.missing(&case, &asked, Some(history.time)) {
                round.leave_without(&case, kind);
                continue;
            }
            let members = round.members(&case.candidates);
            let decided = decide(
                &case.event,
                &(&case.event).into(),
                history,
                &round.worktrees,
                &members,
                round.now,
            );
            let Ok(Decided {
                mut links,
                is_early,
            }) = decided
            else {
                round.fail(case.name, case.failure(Kind::Limit));
                continue;
            };
            links.retain(|link| !round.is_excluded(&case.candidates, link.session()));
            if round.lacks_transcript(&case.candidates, &links) {
                round.fates.insert(case.name, Fate::Postponed);
                continue;
            }
            let fate = match is_early {
                true => Fate::Waiting,
                false => Fate::Settled,
            };
            round.fates.insert(case.name, fate);
            match round.temporary.contains(&case.event.commit) {
                true => temporary.push((case, links)),
                false => draft.record(&mut round, &case, &links, &links),
            }
        }
        let early = round.hold_rewrites();
        // What the others bring is known now, and a temporary commit is linked only to what is missing without it.
        let needed = round.needed(&draft, &temporary);
        for (case, links) in temporary {
            let needed = needed.get(&case.event.commit);
            let mut recorded = links.clone();
            recorded.retain(|link| needed.is_some_and(|needed| needed.contains(link.session())));
            draft.record(&mut round, &case, &links, &recorded);
        }
        round.copy(&early, &mut draft);
        Drafted {
            round,
            records: draft.records,
            asked: draft.asked,
        }
    }
}

/// What a round records, as far as it is known.
pub(super) struct Draft<'l> {
    /// The ledger as it was read. It does not have what the round adds.
    pub ledger: &'l Ledger,
    /// The records alone: two events can be of one commit.
    added: Ledger,
    pub records: Vec<Record>,
    pub asked: BTreeMap<EventName, Asked>,
}

impl Draft<'_> {
    /// Adds those of the `links` of a commit that are `recorded`. The sessions of all of them are captured: one that is left out is
    /// that of a commit that another one brings it to.
    fn record(&mut self, round: &mut Round, case: &Case, links: &[Link], recorded: &[Link]) {
        let lacking = to_add(recorded, self.ledger);
        let (Ok(lacking), Ok(mut new)) = (lacking, to_add(recorded, &self.added)) else {
            round.fail(case.name, case.failure(Kind::Limit));
            return;
        };
        let linked = match round.is_paused {
            true => Vec::new(),
            false => round.linked_families(&case.candidates, links),
        };
        round.to_store.extend(linked.iter().cloned());
        new.retain(|record| lacking.contains(record) && self.added.insert(record.clone()));
        self.records.append(&mut new);
        let one = Asked {
            needs_records: !lacking.is_empty(),
            linked,
        };
        self.asked.insert(case.name, one);
    }

    /// The ledger with the records.
    pub fn whole(&self) -> Ledger {
        let mut whole = self.ledger.clone();
        for record in &self.records {
            whole.insert(record.clone());
        }
        whole
    }
}

impl Round {
    /// The candidates that a commit was linked to, themselves or by a session that they started. They are captured.
    fn linked_families(&self, candidates: &Candidates, links: &[Link]) -> Vec<SessionKey> {
        let is_linked = |main: &&SessionKey| {
            self.families.get(*main).is_some_and(|family| {
                let members = family.members(main).map(|(session, _)| session);
                let mut members = members.chain(family.gone(main).map(|(session, _)| session));
                members.any(|session| links.iter().any(|link| link.session() == session))
            })
        };
        let candidates = candidates.sessions.iter();
        candidates.filter(is_linked).cloned().collect()
    }

    /// Whether the round has no room for the transcript of a session that the links make it capture. Then the commit is
    /// decided when it is the one whose transcripts are required.
    fn lacks_transcript(&self, candidates: &Candidates, links: &[Link]) -> bool {
        let linked = self.linked_families(candidates, links);
        let mut families = linked.iter().filter_map(|main| self.families.get(main));
        !self.is_paused && families.any(Family::is_remembered)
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
