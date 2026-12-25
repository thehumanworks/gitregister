//! Whether the ledger that a remote has is merged (ARCHITECTURE section 5.5, step 3; REQ-LEDGER-005). Whoever may push to
//! a remote can put any history there, so only what continues the accepted one gets in by itself.

use super::{FileError, Parsed, Trusted};
use crate::ids::CommitId;

/// The ledger commit that was last accepted from a remote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Last {
    /// Nothing was accepted yet.
    Nothing,
    Commit(CommitId),
    /// Something was accepted, and the note about it cannot be read: it is damaged, or of a newer version.
    Unreadable,
}

impl Last {
    /// Finds it in the state file `trusted`, and in the ref for the ledger of this remote in the store, which outlives a
    /// file that got lost.
    pub fn find(file: Option<Result<Parsed<Trusted>, FileError>>, kept: Option<&CommitId>) -> Last {
        match file {
            Some(Ok(Parsed::Known(trusted))) => Last::Commit(trusted.commit),
            Some(Ok(Parsed::Newer) | Err(_)) => Last::Unreadable,
            None => kept.cloned().map_or(Last::Nothing, Last::Commit),
        }
    }

    /// The commit, when it is known.
    pub fn commit(&self) -> Option<&CommitId> {
        match self {
            Last::Commit(commit) => Some(commit),
            Last::Nothing | Last::Unreadable => None,
        }
    }
}

/// What is known when the decision is made.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub last: &'a Last,
    /// The ledger commit that the remote has now.
    pub seen: Option<&'a CommitId>,
    /// Whether that commit is the accepted one or has it in its history.
    pub continues: bool,
    /// Whether its new commits only add records, each valid or of an unknown format and at the path of its hash, within the
    /// limits.
    pub is_valid: bool,
    /// Whether the user takes a replaced or missing history as the new start.
    pub accept: bool,
}

/// What to do with the ledger that a remote has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// It is merged, and is the accepted one from then on.
    Merge,
    /// It is the accepted one.
    Unchanged,
    /// The remote has none, and none was accepted, or the user gives it up.
    NoLedger,
    /// It does not continue the accepted one. Nothing is merged.
    Replaced,
    /// The remote has none although one was accepted. Nothing is changed.
    Missing,
    /// It has something that no ledger has, or lost something. Nothing is merged, whatever the user accepts.
    Invalid,
}

/// Decides what to do with the ledger that a remote has.
pub fn decide(facts: &Facts<'_>) -> Decision {
    let Some(seen) = facts.seen else {
        return match facts.last {
            Last::Nothing => Decision::NoLedger,
            _ if facts.accept => Decision::NoLedger,
            Last::Commit(_) | Last::Unreadable => Decision::Missing,
        };
    };
    let is_expected = match facts.last {
        Last::Nothing => true,
        Last::Commit(last) => last == seen || facts.continues,
        Last::Unreadable => false,
    };
    if !is_expected && !facts.accept {
        Decision::Replaced
    } else if !facts.is_valid {
        Decision::Invalid
    } else if facts.last.commit() == Some(seen) {
        Decision::Unchanged
    } else {
        Decision::Merge
    }
}
