//! How the rewrites of a queue hang together: A became B, and B became C. And which of them wait for something, so that no
//! round has to look at them (ARCHITECTURE section 5.1).

use std::collections::{BTreeMap, BTreeSet};

use super::Queued;
use crate::event::{AbsolutePath, EventName, Rewrite};
use crate::ids::{CommitId, Time};
use crate::record::Rewrite as How;

/// How long a commit that is not there any more, and that no rewrite of the queue replaced, is taken for one that Git has
/// just replaced, in seconds. Git moves the branch first and names the pair to the hook afterwards.
const REPLACED_WITHIN: u64 = 60;

/// Whether Git can still tell what became of the new commits of a rewrite of the time `at`.
pub(super) fn is_recent(at: Time, now: Time) -> bool {
    now.seconds().abs_diff(at.seconds()) <= REPLACED_WITHIN
}

/// Whether Git had the time to name what took the place of a commit that nothing reached at the time `found`. One that is still to
/// come was noted with a wrong clock, and counts as now.
pub(super) fn is_over_for_pair(found: Time, now: Time) -> bool {
    now.seconds().saturating_sub(found.seconds()) >= REPLACED_WITHIN
}

/// A commit that somebody or Git amended, and the worktree in which that happened.
pub(super) type Amended<'r> = (&'r CommitId, &'r AbsolutePath);

/// Which commits the rewrites of a queue replaced, and how.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Replacements {
    /// The commits that another one took the place of.
    olds: BTreeSet<CommitId>,
    /// The commits that a rebase was given, also those that it left as they were.
    rebased: BTreeSet<CommitId>,
    /// What the others of these became.
    rebased_to: BTreeSet<CommitId>,
    /// What amended commits became, each with the commits that were amended and the worktrees in which that happened.
    amended_to: BTreeMap<CommitId, BTreeSet<(CommitId, AbsolutePath)>>,
}

impl Replacements {
    /// Adds those of a rewrite.
    pub(super) fn add(&mut self, rewrite: &Rewrite) {
        if rewrite.how == How::Rebase {
            let given = rewrite.pairs.as_slice().iter();
            self.rebased.extend(given.map(|(old, _)| old.clone()));
        }
        for (old, new) in replaced(rewrite) {
            self.olds.insert(old.clone());
            match rewrite.how {
                How::Amend => {
                    let from = self.amended_to.entry(new.clone()).or_default();
                    from.insert((old.clone(), rewrite.worktree.clone()));
                }
                How::Rebase => {
                    self.rebased_to.insert(new.clone());
                }
            }
        }
    }

    /// Adds others.
    pub fn extend(&mut self, others: Replacements) {
        self.olds.extend(others.olds);
        self.rebased.extend(others.rebased);
        self.rebased_to.extend(others.rebased_to);
        for (new, olds) in others.amended_to {
            self.amended_to.entry(new).or_default().extend(olds);
        }
    }

    /// A rebase and an amend of its input cannot take a last try separately.
    /// These are the chains in this batch whose counterpart is still outside.
    pub(super) fn across_cut(&self, rewrites: &[Queued<Rewrite>]) -> BTreeSet<EventName> {
        let amended = self.amended_to.values().flatten().map(|(old, _)| old);
        let amended: BTreeSet<_> = amended.collect();
        let needs_other = |queued: &&Queued<Rewrite>| {
            let event = &queued.event;
            match event.how {
                How::Rebase => event
                    .pairs
                    .as_slice()
                    .iter()
                    .any(|(old, _)| amended.contains(old)),
                How::Amend => olds(event).any(|old| self.rebased.contains(old)),
            }
        };
        let split = rewrites.iter().filter(needs_other);
        let names: Vec<_> = split.map(|queued| queued.name).collect();
        if names.is_empty() {
            return BTreeSet::new();
        }
        Ways::of(rewrites).with_chains(names)
    }

    /// Whether another commit took the place of this one.
    pub fn has(&self, commit: &CommitId) -> bool {
        self.olds.contains(commit)
    }

    /// The commits on the way to a squash that Git made and nobody ever saw (ARCHITECTURE section 5.4). It amends the first
    /// commit once for each other one, so amends lead from them to what the rebase made. The rebase names every commit that it
    /// was given, the first one as well, and there the chain ends: what somebody amended before is not of the squash. It names one
    /// that it left as it was with itself, which can be the one that it amends next (after an `exec` or a `break`). The pairs
    /// of a commit that somebody made in the middle of the rebase are the same, so `is_temporary` has to say it of each. Where it
    /// says no the chain ends as well.
    pub(super) fn on_the_way(
        &self,
        is_temporary: impl Fn(Amended<'_>) -> bool,
    ) -> BTreeSet<Amended<'_>> {
        let mut found = BTreeSet::new();
        let mut seen: BTreeSet<&CommitId> = self.rebased_to.iter().collect();
        let mut open: Vec<&CommitId> = self.rebased_to.iter().collect();
        // Each commit is opened once, so each pair is followed once.
        while let Some(new) = open.pop() {
            for (old, worktree) in self.amended_to.get(new).into_iter().flatten() {
                if self.rebased.contains(old) || !is_temporary((old, worktree)) {
                    continue;
                }
                found.insert((old, worktree));
                if seen.insert(old) {
                    open.push(old);
                }
            }
        }
        found
    }
}

/// The commits that a rewrite replaced. A rebase also names commits that it left as they were, whose place nothing took.
pub(super) fn olds(rewrite: &Rewrite) -> impl Iterator<Item = &CommitId> {
    replaced(rewrite).map(|(old, _)| old)
}

/// Those that took their place.
pub(super) fn news(rewrite: &Rewrite) -> impl Iterator<Item = &CommitId> {
    replaced(rewrite).map(|(_, new)| new)
}

fn replaced(rewrite: &Rewrite) -> impl Iterator<Item = &(CommitId, CommitId)> {
    let pairs = rewrite.pairs.as_slice().iter();
    pairs.filter(|(old, new)| old != new)
}

/// How one rewrite hangs together with another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// It leads on from a new commit of the other one.
    Later,
    /// It leads to an old commit of the other one.
    Earlier,
    /// It leads to a new commit of the other one as well, as in a squash, where the links of one can stand for those of
    /// another.
    Beside,
    /// The rebase says that an amendment's input was a real commit, even when it left that input unchanged.
    Source,
    /// An amendment needs this rebase as evidence. They wake or go aside together.
    Amendment,
}

/// The rewrites of a queue, by the commits that they lead from and to.
pub(super) struct Ways<'a> {
    rewrites: BTreeMap<EventName, &'a Rewrite>,
    by_old: BTreeMap<&'a CommitId, Vec<EventName>>,
    by_new: BTreeMap<&'a CommitId, Vec<EventName>>,
    sources: BTreeMap<&'a CommitId, Vec<EventName>>,
}

impl<'a> Ways<'a> {
    pub fn of(rewrites: impl IntoIterator<Item = &'a Queued<Rewrite>>) -> Ways<'a> {
        let mut ways = Ways {
            rewrites: BTreeMap::new(),
            by_old: BTreeMap::new(),
            by_new: BTreeMap::new(),
            sources: BTreeMap::new(),
        };
        for Queued { name, event } in rewrites {
            ways.rewrites.insert(*name, event);
            if event.how == How::Rebase {
                for (old, _) in event.pairs.as_slice() {
                    ways.sources.entry(old).or_default().push(*name);
                }
            }
            for old in olds(event) {
                ways.by_old.entry(old).or_default().push(*name);
            }
            for new in news(event) {
                ways.by_new.entry(new).or_default().push(*name);
            }
        }
        ways
    }

    /// Those that replaced one of these commits.
    pub fn from<'c>(&self, commits: impl IntoIterator<Item = &'c CommitId>) -> Vec<EventName> {
        let found = commits.into_iter().filter_map(|old| self.by_old.get(old));
        found.flatten().copied().collect()
    }

    /// Those that put one of these commits in the place of another.
    fn to<'c>(&self, commits: impl IntoIterator<Item = &'c CommitId>) -> Vec<EventName> {
        let found = commits.into_iter().filter_map(|new| self.by_new.get(new));
        found.flatten().copied().collect()
    }

    /// These and all that lead on from them.
    pub fn with_later(&self, events: Vec<EventName>) -> BTreeSet<EventName> {
        self.spread(events, &[Way::Later])
    }

    /// The same, with those that lead to the same commits. Only together they say what a squash is, and so which of its
    /// commits are temporary.
    pub fn with_squashes(&self, events: Vec<EventName>) -> BTreeSet<EventName> {
        self.spread(events, &[Way::Later, Way::Beside])
    }

    /// These and all that lead to them.
    pub fn with_earlier(&self, events: Vec<EventName>) -> BTreeSet<EventName> {
        self.spread(events, &[Way::Earlier, Way::Source])
    }

    /// These and the whole chains that they are in.
    pub fn with_chains(&self, events: Vec<EventName>) -> BTreeSet<EventName> {
        self.spread(
            events,
            &[Way::Later, Way::Earlier, Way::Source, Way::Amendment],
        )
    }

    fn spread(&self, mut open: Vec<EventName>, ways: &[Way]) -> BTreeSet<EventName> {
        let mut found = BTreeSet::new();
        let mut sources = BTreeSet::new();
        let mut amendments = BTreeSet::new();
        // Each event leads on once, so this ends.
        while let Some(event) = open.pop() {
            let Some(rewrite) = self.rewrites.get(&event).filter(|_| found.insert(event)) else {
                continue;
            };
            for way in ways {
                match way {
                    Way::Later => open.extend(self.from(news(rewrite))),
                    Way::Earlier => open.extend(self.to(olds(rewrite))),
                    Way::Beside => open.extend(self.to(news(rewrite))),
                    Way::Source if rewrite.how == How::Amend => {
                        for old in olds(rewrite).filter(|old| sources.insert(*old)) {
                            if let Some(names) = self.sources.get(old) {
                                open.extend(names);
                            }
                        }
                    }
                    Way::Amendment if rewrite.how == How::Rebase => {
                        for (old, _) in rewrite.pairs.as_slice() {
                            if amendments.insert(old)
                                && let Some(names) = self.by_old.get(old)
                            {
                                open.extend(names.iter().filter(|name| {
                                    self.rewrites
                                        .get(*name)
                                        .is_some_and(|one| one.how == How::Amend)
                                }));
                            }
                        }
                    }
                    Way::Source | Way::Amendment => {}
                }
            }
        }
        found
    }
}

/// What a look at the queue knows of its rewrites, beside themselves.
#[derive(Debug, Clone, Default)]
pub struct Around<'a> {
    /// Those that a round has handled and that stay on purpose, as [`Tried::is_decided`](super::Tried::is_decided) says.
    pub handled: BTreeSet<EventName>,
    /// Those that nobody can handle now, because Git is at work in their worktree.
    pub busy: BTreeSet<EventName>,
    /// The commits with an event in the queue that is not decided now.
    pub kept: BTreeSet<&'a CommitId>,
    /// The commits that are decided now.
    pub due: BTreeSet<&'a CommitId>,
    /// The commits that nothing reaches and that nobody looks at now, because Git can still name what took their place.
    pub noted: BTreeSet<&'a CommitId>,
}

/// Those of the handled rewrites for which there is no news, so that nothing is asked for them. Such a rewrite waits for the
/// event of its old commit, or for a minute in which Git may still tell what became of its new one, whether that minute began
/// with the rewrite or with a note, or it leads to one that waits or to the same commit as one. When something new hangs together with it, it is needed again.
pub fn resting(
    rewrites: &[Queued<Rewrite>],
    around: &Around<'_>,
    now: Time,
) -> BTreeSet<EventName> {
    if around.handled.is_empty() {
        return BTreeSet::new();
    }
    let ways = Ways::of(rewrites);
    let mut holding = ways.from(around.kept.iter().copied());
    holding.extend(&around.busy);
    let mut waiting: Vec<EventName> = ways.with_squashes(holding).into_iter().collect();
    let recent = rewrites
        .iter()
        .filter(|queued| is_recent(queued.event.at, now));
    waiting.extend(recent.map(|queued| queued.name));
    waiting.extend(ways.to(around.noted.iter().copied()));
    let waiting = ways.with_earlier(waiting);

    let is_new = |event: &EventName| match around.handled.contains(event) {
        true => !waiting.contains(event),
        false => !around.busy.contains(event),
    };
    let mut new = ways.from(around.due.iter().copied());
    new.extend(ways.rewrites.keys().copied().filter(is_new));
    let new = ways.spread(
        new,
        &[
            Way::Later,
            Way::Earlier,
            Way::Beside,
            Way::Source,
            Way::Amendment,
        ],
    );
    let names = ways.rewrites.into_keys();
    names
        .filter(|event| around.handled.contains(event) && !new.contains(event))
        .collect()
}
