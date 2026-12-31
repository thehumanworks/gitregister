//! The part of a round that copies links from commits to those that took their place, and what one round says to the next
//! about it.
//!
//! The pairs of the queue can form chains: A became B, and B became C. The links of A come to C by both, whatever B is by
//! then, so an event is only done when that is true of all that lead on from it in the queue.

use std::collections::{BTreeMap, BTreeSet};

use super::commits::Case;
use super::decision::{Asked, Draft};
use super::{Fate, Round};
use crate::drain::chains::{Around, Ways, is_recent, news, olds, resting};
use crate::drain::queue::Failed;
use crate::drain::{
    Fault, Kind, Operation, Queued, Replaced, Replacements, Sessions, Standing,
    copy_links as copied_links, rewrites::needed, to_add,
};
use crate::event::{self, EventName};
use crate::ids::{CommitId, Time};
use crate::record::{Body, Link, Rewrite as How};

/// What the rewrites of a drain say about commits, beyond the round that has them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(in crate::drain) struct Chains {
    /// The commits whose links are not all known, because an event about them stays in the queue.
    open: BTreeSet<CommitId>,
    /// What the rewrites replaced.
    replaced: Replacements,
    /// The links of commits that are not there.
    passed: Sessions,
    /// The rewrites that gave links to such commits, with these commits. They are done when nobody needs them any more.
    passing: BTreeMap<EventName, BTreeSet<CommitId>>,
    /// The rewrites that no other round of the drain takes and that are not done: those that gave links to such commits, and
    /// those that failed or could not be handled.
    past: BTreeMap<EventName, Queued<event::Rewrite>>,
    /// Those of them that were set aside.
    aside: BTreeSet<EventName>,
    /// What these replaced. `repair` can put them back.
    replaced_aside: Replacements,
}

impl Chains {
    pub fn has(&self, event: &EventName) -> bool {
        self.passing.contains_key(event)
    }

    /// The rewrites that gave links to commits that are not there.
    pub fn passing(&self) -> impl Iterator<Item = EventName> {
        self.passing.keys().copied()
    }

    /// Notes a commit whose links are not all known.
    pub fn open_at(&mut self, commit: &CommitId) {
        self.open.insert(commit.clone());
    }

    /// Notes a rewrite that failed or could not be handled, and that no other round of the drain takes.
    pub fn hold(&mut self, queued: &Queued<event::Rewrite>) {
        self.open.extend(news(&queued.event).cloned());
        self.past.insert(queued.name, queued.clone());
    }

    /// Forgets those of them that are done.
    pub fn keep(&mut self, left: &BTreeSet<EventName>) {
        self.passing.retain(|event, _| left.contains(event));
    }

    /// Those of the rewrites that gave links to commits that are not there and that have to stay, now that the drain ends:
    /// Git can still tell what became of such a commit, or a rewrite that leads on from there stays. `waiting` are the
    /// rewrites that stay and that every round looks at, and `noted` the commits that stay because nothing reaches them.
    fn left(
        &self,
        waiting: &[&Queued<event::Rewrite>],
        noted: &BTreeSet<&CommitId>,
        now: Time,
    ) -> BTreeSet<EventName> {
        let ways = Ways::of(self.past.values().chain(waiting.iter().copied()));
        let is_missed = |(name, gone): &(&EventName, &BTreeSet<CommitId>)| {
            let past = self.past.get(*name);
            let is_recent = past.is_some_and(|queued| is_recent(queued.event.at, now));
            let mut gone = gone.iter();
            // No rewrite names a commit with a note, but the pair of the note's minute can be much older than that.
            gone.any(|commit| noted.contains(commit) || (is_recent && !self.replaced.has(commit)))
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

    /// What the rewrites replaced that are or were in the queue during this drain.
    pub(super) fn replacements(&self) -> Replacements {
        let mut replaced = self.batch.replaced.clone();
        replaced.extend(self.carried.chains.replaced.clone());
        replaced
    }

    /// Leaves the rewrites alone that were handled and for which there is no news. `due` are the commits that are decided.
    pub(super) fn rest_rewrites<'c>(&mut self, due: impl Iterator<Item = &'c CommitId>) {
        let names = self.batch.rewrites.iter().map(|queued| queued.name);
        let is_handled = |event: &EventName| self.carried.is_handled(event, self.tried.as_ref());
        let commits = self.commits.iter();
        let commits = commits.filter(|(event, _)| self.fates.contains_key(event));
        let around = Around {
            handled: names.filter(is_handled).collect(),
            busy: BTreeSet::new(),
            // The round asks how each of these commits stands, and the answer can be news for what leads to it.
            noted: BTreeSet::new(),
            kept: commits
                .map(|(_, commit)| commit)
                .chain(&self.carried.chains.open)
                .collect(),
            due: due.collect(),
        };
        let resting = resting(&self.batch.rewrites, &around, self.now);
        // A mixed rebase can itself fail three times, or a neighbor can take
        // the chain aside. Wait before asking Git, so both sides can be tried
        // together. A waiter gives up its place in the next round. The shell
        // remembers past overflow, so ignore it once all the files fit.
        let split = if self.batch.more && !self.batch.rewrites.is_empty() {
            self.batch.elsewhere.across_cut(&self.batch.rewrites)
        } else {
            BTreeSet::new()
        };
        for queued in std::mem::take(&mut self.batch.rewrites) {
            let needs_pair = split.contains(&queued.name);
            if needs_pair {
                // An unhandled pair can still need a temporary commit's links.
                self.batch.elsewhere.add(&queued.event);
            }
            if needs_pair || resting.contains(&queued.name) {
                self.fates.insert(queued.name, Fate::Waiting);
                self.idle.insert(queued.name);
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

    /// Those of the links of temporary commits that have to be recorded, because a commit that is none would lack the session
    /// without them. `draft` has what the others add. A temporary one counts too where a rewrite leads on from it that is not
    /// handled now: a later round or drain knows nothing of the links that are left out here.
    pub(super) fn needed(&self, draft: &Draft<'_>, temporary: &[(Case, Vec<Link>)]) -> Sessions {
        if temporary.is_empty() {
            return Sessions::new();
        }
        let mut found = Sessions::new();
        for (case, links) in temporary {
            let sessions = found.entry(case.event.commit.clone()).or_default();
            sessions.extend(links.iter().map(|link| link.session().clone()));
        }
        let rewrites = self.batch.rewrites.iter();
        let (held, taken): (Vec<_>, Vec<_>) =
            rewrites.partition(|queued| self.fates.contains_key(&queued.name));
        let mut left = self.batch.elsewhere.clone();
        left.extend(self.carried.chains.replaced_aside.clone());
        for queued in held {
            left.add(&queued.event);
        }
        let replaced = taken.iter().flat_map(|queued| pairs(&queued.event));
        let passed = &self.carried.chains.passed;
        needed(replaced, &draft.whole(), passed, &found, |commit| {
            !self.temporary.contains(commit) || left.has(commit)
        })
    }

    /// Copies the links, after the commits of the round were decided. `early` is what [`Round::hold_rewrites`] gave.
    pub(super) fn copy(&mut self, early: &BTreeSet<EventName>, draft: &mut Draft<'_>) {
        let rewrites = self.batch.rewrites.iter();
        let rewrites = rewrites.filter(|queued| !self.fates.contains_key(&queued.name));
        let rewrites: Vec<_> = rewrites.cloned().collect();
        if rewrites.is_empty() {
            return;
        }
        let replaced = rewrites.iter().flat_map(|queued| pairs(&queued.event));
        let all = draft.whole();
        let passed = &self.carried.chains.passed;
        let unseen = self.replacements();
        let unseen = unseen.on_the_way(|(commit, _)| !self.here.contains(commit));
        let unseen = unseen.into_iter().map(|(commit, _)| commit.clone());
        let copied = copied_links(replaced, &all, passed, &self.here, &unseen.collect());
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
            draft.asked.insert(queued.name, one);
        }
        for (commit, sessions) in passed {
            let before = self.carried.chains.passed.entry(commit).or_default();
            before.extend(sessions);
        }
        draft.records.extend(new);
    }

    /// Keeps the rewrites of commits whose links are not all known, and those that lead on from them: they would be done, and
    /// what comes later would be copied nowhere. The result are those of which something is known already, with the others of
    /// their squashes: these say which commits are temporary, and stay for that when they are handled.
    pub(super) fn hold_rewrites(&mut self) -> BTreeSet<EventName> {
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
        let waiting = held_by(Fate::Waiting);
        // One that has to wait for another drain cannot be handled in the next round. After a failure the next drain tries
        // again, and while Git is at work somewhere there is nothing to try.
        let held = [
            (failed, Fate::Kept),
            (held_by(Fate::Kept), Fate::Waiting),
            (held_by(Fate::Postponed), Fate::Postponed),
        ];
        let all = held.iter().flat_map(|(events, _)| events);
        let early = ways.with_squashes(all.chain(&waiting).copied().collect());
        for (events, fate) in held {
            for event in events {
                self.fates.entry(event).or_insert(fate);
            }
        }
        early
    }

    /// Keep the evidence for a real input of an amend through a restart (D105).
    /// Do this after the write and any late holds. In particular T → T copies no
    /// links and can succeed even when recording the amend T → N failed.
    pub(super) fn keep_sources(&mut self) {
        let mut waiting = BTreeSet::new();
        let mut passing = BTreeSet::new();
        let past = self
            .carried
            .chains
            .past
            .values()
            .filter(|queued| !self.carried.chains.aside.contains(&queued.name));
        let amendments = self.batch.rewrites.iter().chain(&self.resting).chain(past);
        for queued in amendments.filter(|one| one.event.how == How::Amend) {
            match self.fates.get(&queued.name) {
                Some(Fate::Settled) => {}
                Some(Fate::Passed) => passing.extend(olds(&queued.event)),
                None if self.carried.chains.has(&queued.name) => {
                    passing.extend(olds(&queued.event))
                }
                _ => waiting.extend(olds(&queued.event)),
            }
        }
        if waiting.is_empty() && passing.is_empty() {
            return;
        }
        for queued in &self.batch.rewrites {
            if queued.event.how != How::Rebase
                || self.fates.get(&queued.name) != Some(&Fate::Settled)
            {
                continue;
            }
            let pairs = queued.event.pairs.as_slice();
            if pairs.iter().any(|(old, _)| waiting.contains(old)) {
                self.fates.insert(queued.name, Fate::Waiting);
            } else if pairs.iter().any(|(old, _)| passing.contains(old)) {
                // Which of these amends must stay is known only at the end of
                // the drain. Chains::left follows the evidence as well as links.
                self.fates.insert(queued.name, Fate::Passed);
                self.carried.chains.passing.entry(queued.name).or_default();
            }
        }
    }

    /// Notes for the later rounds what this one leaves open.
    pub(super) fn note_chains(&mut self) {
        let stays =
            |event: &EventName| matches!(self.fates.get(event), Some(Fate::Kept | Fate::Failed));
        let has_failed = |event: &EventName| self.fates.get(event) == Some(&Fate::Failed);
        let (chains, failures) = (&mut self.carried.chains, &mut self.carried.failures);
        for (event, commit) in self.commits.iter().filter(|(event, _)| stays(event)) {
            chains.open_at(commit);
            if has_failed(event) {
                failures.insert(*event, Failed::Commit(commit.clone()));
            }
        }
        for queued in &self.batch.rewrites {
            if stays(&queued.name) {
                // What it gave to commits that are not there is given again with it.
                chains.passing.remove(&queued.name);
                chains.hold(queued);
            } else if chains.has(&queued.name) {
                chains.past.insert(queued.name, queued.clone());
            }
            if has_failed(&queued.name) {
                failures.insert(queued.name, Failed::Rewrite(queued.event.clone()));
            }
            chains.replaced.add(&queued.event);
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
        let rewrites = self.batch.rewrites.iter().chain(&self.resting);
        for queued in chains.past.values().chain(rewrites) {
            if aside.contains(&queued.name) {
                chains.replaced_aside.add(&queued.event);
            }
        }
        for event in &aside {
            chains.passing.remove(event);
            self.fates.insert(*event, Fate::SetAside);
        }
        chains.aside.extend(&aside);
        aside
    }

    /// The rewrites that give links to commits that are not there and stay when the drain ends after this round. `noted` are
    /// the events that stay with a note that nothing reaches their commit.
    pub(super) fn left_rewrites(&self, noted: &BTreeMap<EventName, Time>) -> BTreeSet<EventName> {
        let rewrites = self.batch.rewrites.iter().chain(&self.resting);
        let is_waiting =
            |queued: &&Queued<event::Rewrite>| self.fates.get(&queued.name) == Some(&Fate::Waiting);
        let waiting: Vec<_> = rewrites.filter(is_waiting).collect();
        let noted = noted.keys().filter_map(|event| self.commits.get(event));
        let chains = &self.carried.chains;
        chains.left(&waiting, &noted.collect(), self.now)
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
