//! What has to be known about commits before anything is selected.

use std::collections::BTreeSet;

use super::States;
use super::view::{Open, View, entries, known, pair_of};
use crate::ids::CommitId;
use crate::ledger::Ledger;

/// What Git says about a commit, for one remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// A branch or a tag that the remote advertises now reaches it.
    Published,
    /// It is not published, the code repository has it, and a local branch or the `HEAD` of a worktree reaches it.
    Local,
    /// It is not published, and it is not in the repository or nothing local reaches it.
    Other,
}

/// The commits to ask Git about: those of the links and voids that the remote lacks and may have, and those of the links
/// that could hold back a session. A session that is private, purged or of mixed scope asks nothing, because no answer
/// changes anything for it.
pub fn commits_to_ask(local: &Ledger, remote: &Ledger, states: &States) -> BTreeSet<CommitId> {
    let known = known(local, remote);
    let view = View::new(&known, remote, states);
    let mut commits = BTreeSet::new();
    for (path, stored) in known.records_under("") {
        let Some((commit, session)) = pair_of(stored) else {
            continue;
        };
        if remote.get(path).is_none() && view.open(session).is_ok() {
            commits.insert(commit.clone());
        }
    }
    // Pending work holds back nothing of a session that the user allowed, or that has no entry.
    for session in view.sessions() {
        if view.open(session) == Ok(Open::ByDefault) && entries(&known, session).next().is_some() {
            commits.extend(view.work(session).map(|link| link.commit.clone()));
        }
    }
    commits
}
