//! The steps of a round that say which commits are decided.

use std::collections::{BTreeMap, BTreeSet};

use super::candidates::Matched;
use super::{About, Fate, LookAt, Round, Unlisted};
use crate::drain::chains::is_over_for_pair;
use crate::drain::{
    Before, Candidates, Fault, Kind, Looked, Operation, Queued, Reflog, SessionState, Standing,
    is_due,
};
use crate::event::{self, AbsolutePath, EventName, Phase};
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

    /// Whether its markers name no session. Then each that works in its worktree can have made it.
    pub fn is_nameless(&self) -> bool {
        self.event.markers.sessions().is_empty()
    }

    /// Whether there is a session that can have made the commit, as far as anybody knows.
    pub fn has_candidates(&self) -> bool {
        !self.candidates.sessions.is_empty() || !self.candidates.search.is_empty()
    }
}

/// A round that has looked at the sessions to capture.
#[derive(Debug, Clone)]
pub struct Captured {
    pub(super) round: Round,
    /// The answer to [`Captured::silent`].
    pub(super) above: BTreeMap<SessionKey, Vec<SessionKey>>,
}

impl Captured {
    /// The commits of which the shell reads the links and voids that the ledger has: those of the events, and both of each
    /// pair of a rewrite.
    pub fn commits(&self) -> BTreeSet<&CommitId> {
        let commits = self.round.batch.commits.iter();
        let commits = commits.map(|queued| &queued.event.commit);
        commits.chain(self.round.replaced()).collect()
    }

    /// The open sessions of which the shell says which sessions are above them, as in [`Family::above`]. A commit waits also for one
    /// that only a marker named, when a session of its worktree started it, and nothing here says who that was. It is asked when
    /// a commit is to wait and no session is known for which it does. Without an answer the commit is decided once more.
    pub fn silent(&self) -> Vec<LookAt<'_>> {
        let round = &self.round;
        if round.is_paused {
            return Vec::new();
        }
        let nothing = BTreeMap::new();
        let fresh = round.fresh().into_iter().cloned().collect();
        let mut commits = round.batch.commits.iter();
        let is_unsure = |queued: &Queued<event::Commit>| {
            let candidates = round.candidates(&queued.event);
            let before = round.before(queued.name, &candidates, &fresh, &nothing);
            before.is_decided && !before.is_awaited && !before.has_news
        };
        if !commits.any(is_unsure) {
            return Vec::new();
        }
        let states = round.states.iter();
        let silent = states.filter(|(_, state)| state.is_silent());
        silent
            .filter_map(|(session, _)| round.look_at(session, false))
            .collect()
    }

    /// Takes the sessions above each of [`Captured::silent`].
    pub fn with_above(self, above: BTreeMap<SessionKey, Vec<SessionKey>>) -> Captured {
        Captured { above, ..self }
    }

    /// Takes the ledger, or as much of it as was asked for.
    pub fn answer(self, ledger: &Ledger) -> Sorted<'_> {
        let mut round = self.round;
        round.hold_commits();
        // The next round captures what had no room in this one, and a decision needs all of it. That is so until each transcript had
        // room in a round of this drain. An agent that writes on would hold up the others for as long as it writes.
        let had_room = round.carried.settled.looked();
        let has_no_room = round.families.iter().any(|(main, family)| {
            let mut members = family.members(main);
            members
                .any(|(session, looked)| *looked == Looked::NoRoom && !had_room.contains(session))
        });
        let fresh: BTreeSet<SessionKey> = round.fresh().into_iter().cloned().collect();
        // A pause suppresses the ancestry question in silent(). An unanswered question
        // cannot establish that the last session a commit was waiting for has ended.
        let deferred = round.is_paused && round.states.values().any(SessionState::is_silent);
        let mut cases = Vec::new();
        let commits = std::mem::take(&mut round.batch.commits);
        for Queued { name, event } in &commits {
            let candidates = round.candidates(event);
            let before = round.before(*name, &candidates, &fresh, &self.above);
            if deferred && before.is_decided && !before.is_awaited && !before.has_news {
                round.fates.insert(*name, Fate::Kept);
            } else if !is_due(event.at, round.now, before) {
                round.fates.insert(*name, Fate::Waiting);
                round.idle.insert(*name);
            } else if has_no_room {
                round.fates.insert(*name, Fate::Postponed);
            } else {
                cases.push(Case {
                    name: *name,
                    event: event.clone(),
                    candidates,
                });
            }
        }
        round.batch.commits = commits;
        round.rest_rewrites(cases.iter().map(|case| &case.event.commit));
        Sorted {
            round,
            ledger,
            cases,
        }
    }
}

impl Round {
    /// The sessions of which the events of this round bring news, and all above them: those that ended, and those with a new snapshot.
    fn fresh(&self) -> BTreeSet<&SessionKey> {
        let mut fresh = BTreeSet::new();
        for queued in &self.batch.sessions {
            if matches!(queued.event.phase, Phase::End | Phase::ChildEnd) {
                fresh.insert(&queued.event.session);
            }
        }
        for (main, family) in &self.families {
            if fresh.contains(main) {
                fresh.extend(family.line(main, main));
            }
            let new = family.members(main).filter(|(_, looked)| looked.is_new());
            fresh.extend(new.flat_map(|(session, _)| family.line(main, session)));
        }
        fresh
    }

    /// What is known of the last decision of a commit. `fresh` are the sessions with news, and `above` has those above the sessions that
    /// markers named.
    fn before(
        &self,
        name: EventName,
        candidates: &Candidates,
        fresh: &BTreeSet<SessionKey>,
        above: &BTreeMap<SessionKey, Vec<SessionKey>>,
    ) -> Before {
        // What an agent writes while the drain runs reaches such a commit in the next one.
        let has_waited = self.carried.waited.contains(&name);
        let has_news = |session: &SessionKey| {
            fresh.contains(session) || (!has_waited && self.news.contains(session))
        };
        let is_open = |session: &SessionKey| {
            let state = self.states.get(session);
            state.is_some_and(SessionState::is_open)
        };
        let is_above = |session: &SessionKey| candidates.sessions.contains(session);
        let is_decided = self.carried.is_handled(&name, self.tried.as_ref());
        // Another drain took it from those that wait, when it is not decided any more.
        let is_waiting = is_decided && self.carried.has_waited(&name);
        Before {
            is_decided,
            has_news: (!has_waited && self.changed_files.contains(&name))
                || candidates.sessions.iter().any(has_news)
                || candidates.search.iter().any(has_news),
            // Also when the states that say so could not be written: without news a drain decides once.
            is_awaited: is_waiting
                || candidates.sessions.iter().any(is_open)
                || !candidates.search.is_empty()
                || above.values().any(|above| above.iter().any(is_above)),
        }
    }

    /// The sessions that can have to do with a commit, as far as the states say that are known by now.
    pub(super) fn candidates(&self, commit: &event::Commit) -> Candidates {
        let mut candidates = crate::drain::commits::candidates_with(
            commit,
            &self.states,
            &self.worktrees,
            &self.inferred,
        );
        // The state file of such a session says something that this version cannot read.
        candidates
            .search
            .retain(|key| !self.barred.contains(key.id()));
        candidates
    }

    /// Notes that nothing reaches the commit of an event, and keeps the event until its time is over. An amend can be under way:
    /// Git names the pair to a hook of its own, after that of the new commit. After `rebase --quit` no hook is called, so the
    /// commit can be old when a drain first finds it.
    fn wait_for_pair(&mut self, name: EventName) -> Option<Fate> {
        let found = self.unreached.get(&name);
        let found = found.map_or(self.now, |found| self.now.min(*found));
        if is_over_for_pair(found, self.now) {
            return self.fates.insert(name, Fate::Settled);
        }
        self.unreached.insert(name, found);
        self.fates.insert(name, Fate::Unreached)
    }

    /// Keeps every commit when not all sessions are known that can have made it: decided without them it would lose its
    /// links for good. Nothing is wrong with the events, so no try is counted.
    fn hold_commits(&mut self) {
        let kind = match self.unlisted {
            Some(Unlisted::Failed) => Kind::State,
            Some(Unlisted::TooMany) => Kind::Limit,
            None => return,
        };
        self.lines.note(Operation::Link, kind, None);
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

    /// The commits that Git can have made on the way to a squash, when a commit to decide is one of them. The shell asks whether
    /// a ref or a `HEAD` reaches them, in one question with the others.
    pub fn on_the_way(&self) -> BTreeSet<CommitId> {
        if self.cases.is_empty() {
            return BTreeSet::new();
        }
        let replaced = self.round.replacements();
        let found = replaced.on_the_way(|_| true);
        let found: BTreeSet<&CommitId> = found.into_iter().map(|(commit, _)| commit).collect();
        let mut cases = self.cases.iter();
        match cases.any(|case| found.contains(&case.event.commit)) {
            true => found.into_iter().cloned().collect(),
            false => BTreeSet::new(),
        }
    }

    /// The worktrees of which the shell reads the reflog of `HEAD`: those in which such commits were made that nothing reaches. The
    /// answers are those that [`Sorted::answer`] takes.
    pub fn worktrees(
        &self,
        standing: &BTreeMap<EventName, Standing>,
        here: &BTreeSet<CommitId>,
    ) -> BTreeSet<AbsolutePath> {
        let lost = self.cases.iter();
        let lost = lost.filter(|case| standing.get(&case.name) == Some(&Standing::Unreached));
        let lost: BTreeSet<&CommitId> = lost.map(|case| &case.event.commit).collect();
        if lost.is_empty() {
            return BTreeSet::new();
        }
        let replaced = self.round.replacements();
        let found = replaced.on_the_way(|(commit, _)| !here.contains(commit));
        match found.iter().any(|(commit, _)| lost.contains(commit)) {
            true => found.into_iter().map(|(_, path)| path.clone()).collect(),
            false => BTreeSet::new(),
        }
    }

    /// Takes how each commit stands, by event. A rewrite is `Here` or `Gone` when Git could be asked, and `here` has
    /// those of its new commits, and of [`Sorted::on_the_way`], that a ref or a `HEAD` reaches. `reflogs` has those of
    /// [`Sorted::worktrees`]. One that could not be read is not there, and then nothing is known to be Git's own.
    pub fn answer(
        self,
        standing: &BTreeMap<EventName, Standing>,
        here: BTreeSet<CommitId>,
        reflogs: &BTreeMap<AbsolutePath, Reflog>,
    ) -> Matched<'l> {
        let mut round = self.round;
        round.here = here;
        round.sort_rewrites(standing);
        let replaced = round.replacements();
        let temporary = replaced.on_the_way(|(commit, worktree)| {
            let reflog = reflogs.get(worktree);
            !round.here.contains(commit) && reflog.is_some_and(|log| log.is_of_rebase(commit))
        });
        let temporary = temporary.into_iter().map(|(commit, _)| commit.clone());
        round.temporary = temporary.collect();
        let mut cases = self.cases;
        cases.retain(|case| {
            let standing = standing.get(&case.name);
            match standing.unwrap_or(&Standing::Failed(Fault::Git)) {
                Standing::Here => {
                    round.unreached.remove(&case.name);
                    return true;
                }
                Standing::Busy => round.fates.insert(case.name, Fate::Kept),
                // What it would be linked to belongs to the commit that took its place.
                Standing::Unreached if replaced.has(&case.event.commit) => return true,
                Standing::Unreached => round.wait_for_pair(case.name),
                Standing::Gone => round.fates.insert(case.name, Fate::Settled),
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
