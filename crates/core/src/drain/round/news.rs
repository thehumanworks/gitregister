//! The part of a round that says for which of the commits that wait it has news.
//!
//! A commit waits for sessions, and is decided again when there is a new snapshot of one of them. Which sessions a round
//! captures is known only when its commits are decided, so what one commit made the round capture is for the others news of
//! the next round (ARCHITECTURE sections 5.1 and 5.2).

use std::collections::BTreeSet;

use super::finish::Applied;
use super::{Fate, Round};
use crate::drain::Looked;
use crate::ids::SessionKey;

impl Applied {
    /// Leaves the commits to the next round for which a snapshot of this one is news. `tried` does not call them decided any
    /// more, and it is written before `captured/` says that the session is unchanged. So when this drain ends in between, the
    /// next one either decides them or finds the same snapshot again.
    pub(super) fn tell_commits(&self, round: &mut Round) {
        // Each with those above it. A commit waits for the whole family of a session that can have made it, and knows only that one.
        let mut new: Vec<(&SessionKey, BTreeSet<&SessionKey>)> = Vec::new();
        for (main, family) in &self.round.families {
            for (session, looked) in family.members(main) {
                // A marker can have found a session captured before its first event. An import
                // need not have written facts, in which case the unchanged file was read again.
                let found = self.round.found.contains(session);
                let snapshot = match looked {
                    Looked::AsCaptured(facts) if found => facts.snapshot(),
                    Looked::Read {
                        facts,
                        before: Some(previous),
                        ..
                    } if found && previous == facts.snapshot() => previous,
                    _ if looked.is_new() => {
                        let Some((Some(captured), _)) = self.cached(session, looked) else {
                            continue;
                        };
                        &captured.snapshot
                    }
                    _ => continue,
                };
                if round
                    .carried
                    .told
                    .insert((session.clone(), snapshot.clone()))
                {
                    new.push((session, family.line(main, session)));
                }
            }
        }
        if new.is_empty() {
            return;
        }
        let nobody = BTreeSet::new();
        for queued in &self.round.batch.commits {
            if round.fates.get(&queued.name) != Some(&Fate::Waiting) {
                continue;
            }
            let candidates = round.candidates(&queued.event);
            let candidates = candidates.sessions.iter().chain(&candidates.search);
            let candidates: BTreeSet<&SessionKey> = candidates.collect();
            let known = round.known.get(&queued.name).unwrap_or(&nobody);
            let is_news = |(session, line): &(&SessionKey, BTreeSet<&SessionKey>)| {
                !line.is_disjoint(&candidates) && !known.contains(*session)
            };
            if new.iter().any(is_news) {
                round.fates.insert(queued.name, Fate::Postponed);
            }
        }
    }
}
