//! The part of a round that copies links from commits to those that took their place, and what one round says to the next
//! about it.
//!
//! The pairs of the queue can form chains: A became B, and B became C. The links of A come to C by both, whatever B is by
//! then, so an event is only done when that is true of all that lead on from it in the queue.

use std::collections::{BTreeMap, BTreeSet};

use super::decision::Asked;
use super::{Fate, Round};
use crate::drain::chains::{Around, Ways, is_recent, news, olds, resting};
use crate::drain::{
    Fault, Kind, Operation, Queued, Replaced, Sessions, Standing, copy_links as copied_links,
    to_add,
};
use crate::event::{self, EventName};
use crate::ids::{CommitId, Time};
use crate::ledger::Ledger;
use crate::record::{Body, Record};

/// What the rewrites of a drain say about commits, beyond the round that has them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(in crate::drain) struct Chains {
    /// The commits whose links are not all known, because an event about them stays in the queue.
    open: BTreeSet<CommitId>,
    /// The commits that a rewrite replaced.
    replaced: BTreeSet<CommitId>,
    /// The links of commits that are not there.
    passed: Sessions,
    /// The rewrites that gave links to such commits, with these commits. They are done when nobody needs them any more.
    passing: BTreeMap<EventName, BTreeSet<CommitId>>,
    /// The rewrites that no other round of the drain takes and that are not done: those that gave links to such commits, and
    /// those that failed or could not be handled.
    past: BTreeMap<EventName, Queued<event::Rewrite>>,
    /// Those of them that were set aside.
    aside: BTreeSet<EventName>,
}

impl Chains {
    pub fn has(&self, event: &EventName) -> bool {
        self.passing.contains_key(event)
    }

    /// The rewrites that gave links to commits that are not there.
    pub fn passing(&self) -> impl Iterator<Item = EventName> {
        self.passing.keys().copied()
    }

    /// Forgets those of them that are done.
    pub fn keep(&mut self, left: &BTreeSet<EventName>) {
        self.passing.retain(|event, _| left.contains(event));
    }

    /// Those of the rewrites that gave links to commits that are not there and that have to stay, now that the drain ends:
    /// Git can still tell what became of such a commit, or a rewrite that leads on from there stays. `waiting` are the
    /// rewrites that stay and that every round looks at.
    fn left(&self, waiting: &[&Queued<event::Rewrite>], now: Time) -> BTreeSet<EventName> {
        let ways = Ways::of(self.past.values().chain(waiting.iter().copied()));
        let is_missed = |(name, gone): &(&EventName, &BTreeSet<CommitId>)| {
            let past = self.past.get(*name);
            past.is_some_and(|queued| is_recent(queued.event.at, now))
                && gone.iter().any(|commit| !self.replaced.contains(commit))
        };
        let missed = self.passing.iter().filter(is_missed);
        let missed = missed.map(|(name, _)| *name);
        let others = self.past.keys().filter(|name| !self.has(name));
        let others = others.filter(|name| !self.aside.contains(name));
        let stay = missed.chain(others.copied());
        let stay = stay.chain(waiting.iter().map(|queued| queued.name));
        let mut left = ways.with_earlier(stay.collect());
        left.retain(|name| self.has(name));
        left
    }
}

impl Round {
    /// Both commits of each pair.
    pub(super) fn replaced(&self) -> impl Iterator<Item = &CommitId> {
        let rewrites = self.batch.rewrites.iter();
        let pairs = rewrites.flat_map(|queued| queued.event.pairs.as_slice());
        pairs.flat_map(|(old, new)| [old, new])
    }

    /// Whether a rewrite of the queue names the commit as one that was replaced.
    pub(super) fn was_replaced(&self, commit: &CommitId) -> bool {
        self.batch.replaced.contains(commit) || self.carried.chains.replaced.contains(commit)
    }

    /// Leaves the rewrites alone that were handled and for which there is no news. `due` are the commits that are decided.
    pub(super) fn rest_rewrites<'c>(&mut self, due: impl Iterator<Item = &'c CommitId>) {
        let names = self.batch.rewrites.iter().map(|queued| queued.name);
        let is_handled = |event: &EventName| {
            let tried = self.tried.as_ref();
            self.carried.is_waiting(event) || tried.is_some_and(|tried| tried.is_decided(event))
        };
        let commits = self.commits.iter();
        let commits = commits.filter(|(event, _)| self.fates.contains_key(event));
        let around = Around {
            handled: names.filter(is_handled).collect(),
            busy: BTreeSet::new(),
            kept: commits
                .map(|(_, commit)| commit)
                .chain(&self.carried.chains.open)
                .collect(),
            due: due.collect(),
        };
        let resting = resting(&self.batch.rewrites, &around, self.now);
        for queued in std::mem::take(&mut self.batch.rewrites) {
            if resting.contains(&queued.name) {
                self.fates.insert(queued.name, Fate::Waiting);
                self.resting.push(queued);
            } else {
                self.batch.rewrites.push(queued);
            }
        }
    }

    /// Takes what Git said of the rewrites, by event.
    pub(super) fn sort_rewrites(&mut self, standing: &BTreeMap<EventName, Standing>) {
        let rewrites = self.batch.rewrites.iter();
        let names: Vec<EventName> = rewrites.map(|queued| queued.name).collect();
        for name in names {
            match standing.get(&name).unwrap_or(&Standing::Failed(Fault::Git)) {
                // Each new commit is looked at by itself.
                Standing::Here | Standing::Unreached | Standing::Gone => {}
                Standing::Busy => {
                    self.fates.insert(name, Fate::Kept);
                }
                Standing::Failed(fault) => {
                    self.fail(name, (Operation::Link, Kind::from(*fault), None));
                }
            }
        }
    }

    /// Copies the links, after the commits of the round were decided. `records` has what these decisions add.
    pub(super) fn copy(
        &mut self,
        ledger: &Ledger,
        records: &mut Vec<Record>,
        asked: &mut BTreeMap<EventName, Asked>,
    ) {
        let early = self.hold_rewrites();
        let rewrites = self.batch.rewrites.iter();
        let rewrites = rewrites.filter(|queued| !self.fates.contains_key(&queued.name));
        let rewrites: Vec<_> = rewrites.cloned().collect();
        if rewrites.is_empty() {
            return;
        }
        let replaced = rewrites.iter().flat_map(|queued| pairs(&queued.event));
        let mut all = ledger.clone();
        for record in records.iter() {
            all.insert(record.clone());
        }
        let passed = &self.carried.chains.passed;
        let copied = copied_links(replaced, &all, passed, &self.here);
        let copied = copied.and_then(|copied| Ok((to_add(&copied.links, &all)?, copied.passed)));
        let Ok((new, passed)) = copied else {
            for queued in &rewrites {
                self.fail(queued.name, (Operation::Link, Kind::Limit, None));
            }
            return;
        };
        let new_pairs = new.iter().filter_map(|record| match record.body() {
            Body::Link(link) => Some((link.origin()?, link.commit())),
            _ => None,
        });
        let new_pairs: BTreeSet<(&CommitId, &CommitId)> = new_pairs.collect();
        for queued in &rewrites {
            let pairs = queued.event.pairs.as_slice();
            let gone = pairs
                .iter()
                .filter(|(old, new)| old != new && passed.contains_key(new));
            let gone: BTreeSet<CommitId> = gone.map(|(_, new)| new.clone()).collect();
            let fate = match gone.is_empty() {
                // It is handled again when the commit that waits is decided.
                _ if early.contains(&queued.name) => Fate::Waiting,
                true => Fate::Settled,
                false => Fate::Passed,
            };
            self.fates.insert(queued.name, fate);
            if fate == Fate::Passed {
                self.carried.chains.passing.insert(queued.name, gone);
            }
            let one = Asked {
                needs_records: pairs
                    .iter()
                    .any(|(old, new)| new_pairs.contains(&(old, new))),
                linked: Vec::new(),
            };
            asked.insert(queued.name, one);
        }
        for (commit, sessions) in passed {
            let before = self.carried.chains.passed.entry(commit).or_default();
            before.extend(sessions);
        }
        records.extend(new);
    }

    /// Keeps the rewrites of commits whose links are not all known, and those that lead on from them: they would be done, and
    /// what comes later would be copied nowhere. The result are those of which something is known already.
    fn hold_rewrites(&mut self) -> BTreeSet<EventName> {
        let ways = Ways::of(&self.batch.rewrites);
        let has = |event: &EventName, wanted: Fate| self.fates.get(event) == Some(&wanted);
        // Those that lead on from the commits of events with this fate.
        let held_by = |wanted: Fate| -> BTreeSet<EventName> {
            let commits = self.commits.iter();
            let commits = commits.filter(|(event, _)| has(event, wanted));
            let mut held = ways.from(commits.map(|(_, commit)| commit));
            let rewrites = self.batch.rewrites.iter();
            let rewrites = rewrites.filter(|queued| has(&queued.name, wanted));
            held.extend(rewrites.map(|queued| queued.name));
            ways.with_later(held)
        };
        let mut failed = held_by(Fate::Failed);
        failed.extend(ways.with_later(ways.from(&self.carried.chains.open)));
        let early = held_by(Fate::Waiting);
        // One that has to wait for another drain cannot be handled in the next round. After a failure the next drain tries
        // again, and while Git is at work somewhere there is nothing to try.
        let held = [
            (failed, Fate::Kept),
            (held_by(Fate::Kept), Fate::Waiting),
            (held_by(Fate::Postponed), Fate::Postponed),
        ];
        for (events, fate) in held {
            for event in events {
                self.fates.entry(event).or_insert(fate);
            }
        }
        early
    }

    /// Notes for the later rounds what this one leaves open.
    pub(super) fn note_chains(&mut self) {
        let stays =
            |event: &EventName| matches!(self.fates.get(event), Some(Fate::Kept | Fate::Failed));
        let chains = &mut self.carried.chains;
        let commits = self.commits.iter().filter(|(event, _)| stays(event));
        chains
            .open
            .extend(commits.map(|(_, commit)| commit.clone()));
        for queued in &self.batch.rewrites {
            if stays(&queued.name) {
                chains.open.extend(news(&queued.event).cloned());
                // What it gave to commits that are not there is given again with it.
                chains.passing.remove(&queued.name);
            }
            if stays(&queued.name) || chains.has(&queued.name) {
                chains.past.insert(queued.name, queued.clone());
            }
            chains.replaced.extend(olds(&queued.event).cloned());
        }
    }

    /// Sets the rewrites aside that hang together with one of `failed`, which failed for the last time, and are not done:
    /// one of them alone would have nothing to pass on when it is tried again.
    pub(super) fn set_chains_aside(&mut self, failed: &BTreeSet<EventName>) -> BTreeSet<EventName> {
        let is_done = |event: &EventName| self.fates.get(event) == Some(&Fate::Settled);
        let rewrites = self.batch.rewrites.iter().chain(&self.resting);
        let rewrites = rewrites.filter(|queued| !is_done(&queued.name));
        let chains = &mut self.carried.chains;
        let ways = Ways::of(chains.past.values().chain(rewrites));
        let mut aside = ways.with_chains(failed.iter().chain(&chains.aside).copied().collect());
        aside.retain(|event| !chains.aside.contains(event));
        for event in &aside {
            chains.passing.remove(event);
            self.fates.insert(*event, Fate::SetAside);
        }
        chains.aside.extend(&aside);
        aside
    }

    /// The rewrites that give links to commits that are not there and stay when the drain ends after this round.
    pub(super) fn left_rewrites(&self) -> BTreeSet<EventName> {
        let rewrites = self.batch.rewrites.iter().chain(&self.resting);
        let is_waiting =
            |queued: &&Queued<event::Rewrite>| self.fates.get(&queued.name) == Some(&Fate::Waiting);
        let waiting: Vec<_> = rewrites.filter(is_waiting).collect();
        self.carried.chains.left(&waiting, self.now)
    }
}

fn pairs(event: &event::Rewrite) -> impl Iterator<Item = Replaced<'_>> {
    let pairs = event.pairs.as_slice().iter();
    pairs.map(|(old, new)| Replaced {
        old,
        new,
        how: event.how,
        at: event.at,
    })
}
