//! What the receiving half is asked, and what it came to for a remote.

use super::cut_short::Before;
use register_core::event::RemoteName;
use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::Ledger;
use register_core::sync::Arrived;
use register_core::sync::transport::{RemoteRef, Seen};
use register_host::Limits;

/// How the receiving half ended for a remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Something came, or what came before was completed.
    Merged,
    /// The remote has the ledger that was accepted before.
    Unchanged,
    /// The remote has no ledger yet.
    NoLedger,
    /// Its ledger does not continue the accepted one, or it cannot be told which one that was.
    Replaced,
    /// The accepted ledger is gone from it.
    Missing,
    /// Its ledger breaks a rule of the format, or dropped or changed a record.
    Invalid,
    /// The store could not be given all of it, or not be written.
    Incomplete,
    /// It gave no answer.
    Unreachable,
    /// A setting makes it unsafe or impossible to ask it.
    Unfit,
    /// Another command has the lock of the store.
    Busy,
}

impl Outcome {
    /// Whether the receiving half came to its end.
    pub fn is_good(self) -> bool {
        matches!(
            self,
            Outcome::Merged | Outcome::Unchanged | Outcome::NoLedger
        )
    }

    /// The word for it in every output (FORMATS section 8, `fetch`).
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Merged => "merged",
            Outcome::Unchanged => "unchanged",
            Outcome::NoLedger => "no ledger",
            Outcome::Replaced => "replaced",
            Outcome::Missing => "missing",
            Outcome::Invalid => "invalid",
            Outcome::Incomplete => "incomplete",
            Outcome::Unreachable => "unreachable",
            Outcome::Unfit => "unfit",
            Outcome::Busy => "busy",
        }
    }
}

/// What a command asks of the receiving half.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// Whether the user takes a replaced or missing history as the new start.
    pub accept: bool,
    /// Whether the look asks for the branches and tags of the remote too.
    pub with_heads: bool,
    /// Whether it asks for the refs of the sessions too.
    pub with_sessions: bool,
    /// Whether nothing is written about the remote: no ref, no state file and no merge. What is fetched has no ref then.
    pub is_dry: bool,
    /// What a ledger may have.
    pub limits: Limits,
    /// The name that this program was called by.
    pub program: &'a str,
    /// What the command read before it went to the first remote.
    pub before: Option<&'a Before>,
}

/// What came of it for one remote.
#[derive(Debug, Clone)]
pub struct Received {
    pub remote: RemoteName,
    pub outcome: Outcome,
    /// What the last look saw. Nothing, when there was no answer.
    pub seen: Seen,
    /// What was merged. None for a remote without a ledger and for one that was not done.
    pub merge: Option<Merge>,
    /// The commit that this run made the ledger of the remote after that look.
    pub pushed: Option<CommitId>,
    /// Whether a replaced or missing history was taken as the new start.
    pub is_accepted: bool,
    /// Why it was not done, in a sentence that ends with what to do.
    pub problem: Option<String>,
    /// What the remote or Git said about that, as much as is stored of it. It comes from outside: it is escaped when it is
    /// shown.
    pub words: Option<String>,
}

/// A merge of the ledger of a remote.
#[derive(Debug, Clone)]
pub struct Merge {
    /// The ledger of the remote.
    pub theirs: Ledger,
    /// The ledger of this clone, which has all of it now.
    pub merged: Ledger,
    /// The commit that has it. In a dry run it is the one before the merge.
    pub head: Option<CommitId>,
    /// What this clone did not have.
    pub arrived: Arrived,
    /// How many snapshots here were removed for a tombstone.
    pub removed_here: usize,
    /// How many snapshots here an entry among what arrived replaced. They are kept.
    pub kept_older: usize,
    /// The snapshots for which there are entries now that disagree.
    pub conflicts: Vec<(SessionKey, SnapshotId)>,
    /// What a person should know beside that, a sentence each.
    pub notes: Vec<String>,
}

impl Merge {
    /// This merge and a later one as one. What arrived counts for both, and the rest is as the later one found it.
    pub(super) fn then(self, later: Merge) -> Merge {
        let (first, second) = (self.arrived, later.arrived);
        Merge {
            arrived: Arrived {
                links: first.links.saturating_add(second.links),
                sessions: first.sessions.saturating_add(second.sessions),
                voids: first.voids.saturating_add(second.voids),
                tombstones: first.tombstones.saturating_add(second.tombstones),
                newer: first.newer.saturating_add(second.newer),
            },
            removed_here: self.removed_here.saturating_add(later.removed_here),
            kept_older: self.kept_older.saturating_add(later.kept_older),
            conflicts: [self.conflicts, later.conflicts].concat(),
            notes: [self.notes, later.notes].concat(),
            ..later
        }
    }
}

impl Received {
    /// The commit of the ledger on the remote, as the last look found it.
    pub fn ledger(&self) -> Option<&CommitId> {
        self.seen.at(&RemoteRef::ledger())
    }

    /// The commit of the ledger that the remote has now.
    pub fn ledger_now(&self) -> Option<&CommitId> {
        self.pushed.as_ref().or(self.ledger())
    }

    /// What was done before a look, when a merge that was cut short was ended.
    pub(super) fn of_left(remote: &RemoteName, merge: Merge) -> Received {
        Received {
            remote: remote.clone(),
            outcome: Outcome::Merged,
            seen: Seen::default(),
            merge: Some(merge),
            pushed: None,
            is_accepted: false,
            problem: None,
            words: None,
        }
    }

    /// What two runs of the receiving half came to together. What arrived counts for both, and the rest is as the later one
    /// found it.
    pub(super) fn then(self, later: Received) -> Received {
        let is_merged = self.outcome == Outcome::Merged && later.outcome == Outcome::Unchanged;
        let merge = match (self.merge, later.merge) {
            (Some(first), Some(second)) => Some(first.then(second)),
            (first, None) if later.problem.is_some() => first,
            // The remote has no ledger, and what was merged is what an earlier run had fetched from it.
            (Some(first), None) => Some(Merge {
                theirs: Ledger::new(),
                ..first
            }),
            (None, second) => second,
        };
        Received {
            outcome: match is_merged {
                true => Outcome::Merged,
                false => later.outcome,
            },
            merge,
            is_accepted: self.is_accepted || later.is_accepted,
            ..later
        }
    }

    /// Adds what a deletion at this remote merged in the same command. The user is told what the command brought, whichever
    /// step of it that was, and everything else is as this run found it.
    pub(super) fn add_merged(&mut self, merge: Merge, is_first: bool) {
        if self.outcome == Outcome::Unchanged {
            self.outcome = Outcome::Merged;
        }
        self.merge = Some(match self.merge.take() {
            Some(own) if is_first => merge.then(own),
            Some(own) => own.then(merge),
            None => merge,
        });
    }

    /// Whether the remote was done.
    pub fn is_done(&self) -> bool {
        self.problem.is_none()
    }
}
