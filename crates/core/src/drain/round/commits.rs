//! The steps of a round that say which commits are decided.

use std::collections::{BTreeMap, BTreeSet};

use super::candidates::Matched;
use super::{About, Fate, Round, Unlisted};
use crate::drain::{
    Before, Candidates, Family, Fault, Kind, Operation, Queued, SessionState, Standing, candidates,
    is_due,
};
use crate::event::{self, EventName, Phase};
use crate::ids::{CommitId, SessionKey};
use crate::ledger::Ledger;

/// A commit event with its candidates.
#[derive(Debug, Clone)]
pub(super) struct Case {
    pub name: EventName,
    pub event: event::Commit,
    pub candidates: Candidates,
}

impl Case {
    pub fn failure(&self, kind: Kind) -> super::Failure {
        let about = About::Commit(self.event.commit.clone());
        (Operation::Link, kind, Some(about))
    }
}

/// A round that has looked at the sessions to capture.
#[derive(Debug, Clone)]
pub struct Captured {
    pub(super) round: Round,
}

impl Captured {
    /// The commits of which the shell reads the links and voids that the ledger has: those of the events, and both of each
    /// pair of a rewrite.
    pub fn commits(&self) -> BTreeSet<&CommitId> {
        let commits = self.round.batch.commits.iter();
        let commits = commits.map(|queued| &queued.event.commit);
        commits.chain(self.round.replaced()).collect()
    }

    /// Takes the ledger, or as much of it as was asked for.
    pub fn answer(self, ledger: &Ledger) -> Sorted<'_> {
        let mut round = self.round;
        round.hold_commits();
        // The next round captures what had no room in this one, and a decision needs all of it.
        let has_no_room = round.families.values().any(Family::has_no_room);
        let ended = round.batch.sessions.iter();
        let ended = ended.filter(|queued| queued.event.phase == Phase::End);
        let ended: BTreeSet<SessionKey> =
            ended.map(|queued| queued.event.session.clone()).collect();
        let mut cases = Vec::new();
        for Queued { name, event } in std::mem::take(&mut round.batch.commits) {
            let mut candidates = candidates(&event, &round.states, &round.worktrees);
            // The state file of such a session says something that this version cannot read.
            let barred = &round.barred;
            candidates.search.retain(|key| !barred.contains(key.id()));
            let has_news = |session: &SessionKey| {
                let family = round.families.get(session);
                ended.contains(session)
                    || family.is_some_and(Family::is_new)
                    || round.news.contains(session)
            };
            let is_open = |session: &SessionKey| {
                let state = round.states.get(session);
                state.is_some_and(SessionState::is_open)
            };
            let is_waiting = round.carried.waiting.contains(&name);
            let tried = round.tried.as_ref();
            let before = Before {
                is_decided: is_waiting || tried.is_some_and(|tried| tried.is_decided(&name)),
                has_news: candidates.sessions.iter().any(has_news)
                    || candidates.search.iter().any(has_news),
                // Also when the states that say so could not be written: without news a drain decides once.
                is_awaited: is_waiting
                    || candidates.sessions.iter().any(is_open)
                    || !candidates.search.is_empty(),
            };
            if !is_due(event.at, round.now, before) {
                round.fates.insert(name, Fate::Waiting);
            } else if has_no_room {
                round.fates.insert(name, Fate::Postponed);
            } else {
                cases.push(Case {
                    name,
                    event,
                    candidates,
                });
            }
        }
        round.rest_rewrites(cases.iter().map(|case| &case.event.commit));
        Sorted {
            round,
            ledger,
            cases,
        }
    }
}

impl Round {
    /// Keeps every commit when not all sessions are known that can have made it: decided without them it would lose its
    /// links for good. Nothing is wrong with the events, so no try is counted.
    fn hold_commits(&mut self) {
        let kind = self.unlisted.map(|why| match why {
            Unlisted::Failed => Kind::State,
            Unlisted::TooMany => Kind::Limit,
        });
        if let Some(kind) = kind {
            self.lines.note(Operation::Link, kind, None);
        } else if !self.holds_commits {
            return;
        }
        for commit in std::mem::take(&mut self.batch.commits) {
            self.fates.insert(commit.name, Fate::Kept);
        }
    }
}

/// A round that knows which commits to decide.
#[derive(Debug, Clone)]
pub struct Sorted<'l> {
    round: Round,
    ledger: &'l Ledger,
    cases: Vec<Case>,
}

impl<'l> Sorted<'l> {
    /// The commits of which the shell asks Git how they stand.
    pub fn commits(&self) -> impl Iterator<Item = (EventName, &event::Commit)> {
        self.cases.iter().map(|case| (case.name, &case.event))
    }

    /// The rewrites of which the shell asks Git the same, and which of the new commits are there.
    pub fn rewrites(&self) -> impl Iterator<Item = (EventName, &event::Rewrite)> {
        let rewrites = self.round.batch.rewrites.iter();
        rewrites.map(|queued| (queued.name, &queued.event))
    }

    /// Takes how each commit stands, by event. A rewrite is `Here` or `Gone` when Git could be asked, and `here` has
    /// those of its new commits that a ref or a `HEAD` reaches.
    pub fn answer(
        self,
        standing: &BTreeMap<EventName, Standing>,
        here: BTreeSet<CommitId>,
    ) -> Matched<'l> {
        let mut round = self.round;
        round.here = here;
        round.sort_rewrites(standing);
        let mut cases = self.cases;
        cases.retain(|case| {
            let standing = standing.get(&case.name);
            match standing.unwrap_or(&Standing::Failed(Fault::Git)) {
                Standing::Here => return true,
                Standing::Busy => round.fates.insert(case.name, Fate::Kept),
                // What it would be linked to belongs to the commit that took its place.
                Standing::Unreached if round.was_replaced(&case.event.commit) => return true,
                Standing::Gone | Standing::Unreached => {
                    round.fates.insert(case.name, Fate::Settled)
                }
                Standing::Failed(fault) => {
                    round.fail(case.name, case.failure(Kind::from(*fault)));
                    None
                }
            };
            false
        });
        Matched {
            round,
            ledger: self.ledger,
            cases,
        }
    }
}
