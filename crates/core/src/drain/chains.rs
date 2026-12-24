//! How the rewrites of a queue hang together: A became B, and B became C. And which of them wait for something, so that no
//! round has to look at them (ARCHITECTURE section 5.1).

use std::collections::{BTreeMap, BTreeSet};

use super::Queued;
use crate::event::{EventName, Rewrite};
use crate::ids::{CommitId, Time};

/// How long a commit that is not there any more, and that no rewrite of the queue replaced, is taken for one that Git has
/// just replaced, in seconds. Git moves the branch first and names the pair to the hook afterwards.
const REPLACED_WITHIN: u64 = 60;

/// Whether Git can still tell what became of the new commits of a rewrite of the time `at`.
pub(super) fn is_recent(at: Time, now: Time) -> bool {
    now.seconds().abs_diff(at.seconds()) <= REPLACED_WITHIN
}

/// The commits that a rewrite replaced. A rebase also names commits that it left as they were, which says nothing.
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
}

/// The rewrites of a queue, by the commits that they lead from and to.
pub(super) struct Ways<'a> {
    rewrites: BTreeMap<EventName, &'a Rewrite>,
    by_old: BTreeMap<&'a CommitId, Vec<EventName>>,
    by_new: BTreeMap<&'a CommitId, Vec<EventName>>,
}

impl<'a> Ways<'a> {
    pub fn of(rewrites: impl IntoIterator<Item = &'a Queued<Rewrite>>) -> Ways<'a> {
        let mut ways = Ways {
            rewrites: BTreeMap::new(),
            by_old: BTreeMap::new(),
            by_new: BTreeMap::new(),
        };
        for Queued { name, event } in rewrites {
            ways.rewrites.insert(*name, event);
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

    /// These and all that lead to them.
    pub fn with_earlier(&self, events: Vec<EventName>) -> BTreeSet<EventName> {
        self.spread(events, &[Way::Earlier])
    }

    /// These and the whole chains that they are in.
    pub fn with_chains(&self, events: Vec<EventName>) -> BTreeSet<EventName> {
        self.spread(events, &[Way::Later, Way::Earlier])
    }

    fn spread(&self, mut open: Vec<EventName>, ways: &[Way]) -> BTreeSet<EventName> {
        let mut found = BTreeSet::new();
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
}

/// Those of the handled rewrites for which there is no news, so that nothing is asked for them. Such a rewrite waits for the
/// event of its old commit, or for a minute in which Git may still tell what became of its new one, or it leads to one that
/// waits. When something new hangs together with it, it is needed again.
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
    let mut waiting: Vec<EventName> = ways.with_later(holding).into_iter().collect();
    let recent = rewrites
        .iter()
        .filter(|queued| is_recent(queued.event.at, now));
    waiting.extend(recent.map(|queued| queued.name));
    let waiting = ways.with_earlier(waiting);

    let is_new = |event: &EventName| match around.handled.contains(event) {
        true => !waiting.contains(event),
        false => !around.busy.contains(event),
    };
    let mut new = ways.from(around.due.iter().copied());
    new.extend(ways.rewrites.keys().copied().filter(is_new));
    let new = ways.spread(new, &[Way::Later, Way::Earlier, Way::Beside]);
    let names = ways.rewrites.into_keys();
    names
        .filter(|event| around.handled.contains(event) && !new.contains(event))
        .collect()
}
