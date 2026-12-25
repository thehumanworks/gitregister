//! What a policy says, with the words of FORMATS section 8.

use crate::ids::{CommitId, SessionKey, SnapshotId};

/// A policy, in the order of the output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Linked,
    Transcripts,
    Signed,
}

impl Policy {
    pub const ALL: [Policy; 3] = [Policy::Linked, Policy::Transcripts, Policy::Signed];

    /// The name on the command line and in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            Policy::Linked => "linked",
            Policy::Transcripts => "transcripts",
            Policy::Signed => "signed",
        }
    }

    /// What the policy does not establish, also when it holds.
    pub fn does_not_establish(self) -> &'static [&'static str] {
        match self {
            Policy::Linked => &[
                "`linked` does not see an agent's commit that carries no mark.",
                "A link says that a session was recorded with a commit, not that the session wrote its changes.",
            ],
            Policy::Transcripts => {
                &["`transcripts` does not compare a transcript with what the agent did."]
            }
            Policy::Signed => &[
                "`signed` is about the signatures on the commits of the published ledger, which Git judges with the keys this user trusts; it does not say that a record is true.",
                "`signed` does not cover a link that is not published yet.",
            ],
        }
    }
}

/// A result, the better one first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Outcome {
    Holds,
    NotChecked,
    Violated,
}

impl Outcome {
    /// The words for it, in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Holds => "holds",
            Outcome::NotChecked => "not checked",
            Outcome::Violated => "violated",
        }
    }
}

/// What a policy says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub policy: Policy,
    /// How many things it looked at: marked commits, sessions, or published commits.
    pub checked: usize,
    pub failures: Vec<Item<Violation>>,
    pub not_checked: Vec<Item<Gap>>,
}

impl Verdict {
    pub(super) fn new(policy: Policy) -> Verdict {
        Verdict {
            policy,
            checked: 0,
            failures: Vec::new(),
            not_checked: Vec::new(),
        }
    }

    pub fn result(&self) -> Outcome {
        if !self.failures.is_empty() {
            Outcome::Violated
        } else if !self.not_checked.is_empty() {
            Outcome::NotChecked
        } else {
            Outcome::Holds
        }
    }

    pub(super) fn look_at_one(&mut self) {
        self.checked = self.checked.saturating_add(1);
    }

    pub(super) fn leave_open(&mut self, about: &Item<()>, gaps: &[Gap]) {
        self.not_checked
            .extend(gaps.iter().map(|gap| about.because(*gap)));
    }

    /// Something is wrong. It is a violation unless one of the gaps can put it right, or it is not certain for a reason
    /// that another item gives.
    pub(super) fn find_wrong(
        &mut self,
        about: &Item<()>,
        reason: Violation,
        is_certain: bool,
        may_supply: &[Gap],
    ) {
        self.leave_open(about, may_supply);
        if is_certain && may_supply.is_empty() {
            self.failures.push(about.because(reason));
        }
    }
}

/// The result of several policies: the worst. Without any policy nothing is checked.
pub fn outcome(verdicts: &[Verdict]) -> Outcome {
    let results = verdicts.iter().map(Verdict::result);
    results.max().unwrap_or(Outcome::NotChecked)
}

/// Something that fails or was not checked. What it is about is there as far as it is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item<R> {
    pub commit: Option<CommitId>,
    pub session: Option<SessionKey>,
    pub snapshot: Option<SnapshotId>,
    pub remote: Option<String>,
    pub ledger_commit: Option<CommitId>,
    pub mark: Option<Mark>,
    pub reason: R,
}

impl<R> Item<R> {
    /// An item about nothing in particular.
    pub(super) fn new(reason: R) -> Item<R> {
        Item {
            commit: None,
            session: None,
            snapshot: None,
            remote: None,
            ledger_commit: None,
            mark: None,
            reason,
        }
    }

    pub(super) fn of_commit(commit: &CommitId, reason: R) -> Item<R> {
        Item {
            commit: Some(commit.clone()),
            ..Item::new(reason)
        }
    }

    pub(super) fn of_session(session: &SessionKey, reason: R) -> Item<R> {
        Item {
            session: Some(session.clone()),
            ..Item::new(reason)
        }
    }
}

impl Item<()> {
    /// The same about what it is about, with a reason.
    fn because<R>(&self, reason: R) -> Item<R> {
        let Item {
            commit,
            session,
            snapshot,
            remote,
            ledger_commit,
            mark,
            reason: (),
        } = self.clone();
        Item {
            commit,
            session,
            snapshot,
            remote,
            ledger_commit,
            mark,
            reason,
        }
    }
}

/// What marks a commit as an agent's (FORMATS section 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// A line of its message names a session.
    Named,
    /// Its author, its committer or a co-author has the address of an agent.
    Address,
}

impl Mark {
    /// The word for it, in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            Mark::Named => "named",
            Mark::Address => "address",
        }
    }
}

/// Why a policy is violated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Violation {
    NoLink,
    NoLinkToTheNamedSession,
    NeverCaptured,
    Purged,
    Scrubbed,
    Damaged,
    NoRemoteHasIt,
    NotSigned,
    NotAccepted,
}

impl Violation {
    /// The words for it, in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            Violation::NoLink => "no link",
            Violation::NoLinkToTheNamedSession => "no link to the named session",
            Violation::NeverCaptured => "never captured",
            Violation::Purged => "purged",
            Violation::Scrubbed => "scrubbed",
            Violation::Damaged => "damaged",
            Violation::NoRemoteHasIt => "no remote has it",
            Violation::NotSigned => "not signed",
            Violation::NotAccepted => "not accepted",
        }
    }
}

/// Why something was not checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    RangeIsCut,
    NewerFormat,
    LinksNotRead,
    TooManyNamedSessions,
    QueueNotRead,
    NotHere,
    RemoteNotReached,
    NoRemoteLedger,
    HistoryNotRead,
    CannotVerify,
}

impl Gap {
    /// The words for it, in every output.
    pub fn as_str(self) -> &'static str {
        match self {
            Gap::RangeIsCut => "range is cut",
            Gap::NewerFormat => "newer format",
            Gap::LinksNotRead => "links not read",
            Gap::TooManyNamedSessions => "too many named sessions",
            Gap::QueueNotRead => "queue not read",
            Gap::NotHere => "not here",
            Gap::RemoteNotReached => "remote not reached",
            Gap::NoRemoteLedger => "no remote ledger",
            Gap::HistoryNotRead => "history not read",
            Gap::CannotVerify => "cannot verify",
        }
    }
}
