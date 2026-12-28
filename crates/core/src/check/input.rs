//! What a policy is asked about: values that a shell can collect.

use std::collections::BTreeMap;

use crate::ids::{CommitId, SessionKey, SnapshotId};
use crate::ledger::Pair;
use crate::message::Said;
use crate::query::SessionFacts;

/// The commits of a range, with what was read of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    pub commits: Vec<RangeCommit>,
    /// Whether the history ends here before the range does.
    pub is_cut: bool,
    /// Whether events wait that no record tells of yet.
    pub queue_not_read: bool,
}

/// A commit of the range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeCommit {
    pub id: CommitId,
    pub said: Said,
    /// The address of the author.
    pub author: String,
    /// The address of the committer.
    pub committer: String,
    /// What the ledger says of the commit and each session.
    pub pairs: Vec<Pair>,
    /// Whether a record of a newer format is about the commit.
    pub newer_format: bool,
    /// Whether there are links or withdrawals of the commit that were not read.
    pub links_not_read: bool,
}

impl RangeCommit {
    /// The sessions with a link that counts.
    pub(super) fn linked(&self) -> impl Iterator<Item = &SessionKey> {
        let pairs = self.pairs.iter().filter(|pair| !pair.links().is_empty());
        pairs.map(Pair::session)
    }
}

/// A linked session, with what was found of its transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    pub facts: SessionFacts,
    /// The state of each current snapshot. One that is not here counts as `NotHere`.
    pub snapshots: BTreeMap<SnapshotId, SnapshotState>,
}

/// What was found of a current snapshot, after a fetch if one was asked for. What a fetch brought is looked at as if it
/// had been here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotState {
    /// It is here and passes the content check.
    Here,
    /// It does not pass.
    Damaged,
    /// It is here, and only a newer version can read it.
    NewerFormat,
    /// It is not here, and no fetch was asked for.
    NotHere,
    /// Every remote that could have it answered, and none has it.
    NoRemoteHasIt,
    /// None of those that answered has it, and one did not answer.
    RemoteNotReached,
}

/// The published ledger of a remote. A remote whose ledger the store has no copy of has none of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteLedger {
    pub remote: String,
    pub history: History,
}

/// The commits of a published ledger. There is no value for a part of them, because a part establishes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum History {
    /// Every commit, the first included.
    Whole(Vec<(CommitId, Signature)>),
    /// Git did not list all of them.
    NotRead,
}

/// What Git says of the signature of a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signature {
    /// Git was not asked: the user says that this remote's ledger needs no signature up to here (REQ-LEDGER-006).
    LeftOut,
    Accepted,
    NotSigned,
    /// It is bad, or by a signer that Git does not accept.
    NotAccepted,
    /// The signature program could not run.
    CannotVerify,
}
