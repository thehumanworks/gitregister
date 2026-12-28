//! The result about the signatures of the commits that were published (ARCHITECTURE section 5.8).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::{MAX_PROBLEMS, Outcome, Reason};
use crate::check::{History, RemoteLedger, Signature};
use crate::ids::CommitId;

/// Why the signature of a published commit is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unproven {
    /// It has none.
    NotSigned,
    /// It is bad, or by a signer that Git does not accept.
    NotAccepted,
    /// The program that Git starts for it could not run.
    CannotVerify,
}

/// The words are those of `check` for the policy `signed` (FORMATS section 8).
impl fmt::Display for Unproven {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Unproven::NotSigned => "not signed",
            Unproven::NotAccepted => "not accepted",
            Unproven::CannotVerify => "cannot verify",
        })
    }
}

/// A published commit whose signature is not accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failing {
    pub commit: CommitId,
    pub why: Unproven,
    /// The remotes whose ledger has it. The names can be any text.
    pub remotes: Vec<String>,
}

/// What was found about the signatures of the published ledgers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Signatures {
    /// Why nobody looked.
    without: Option<Reason>,
    accepted: u64,
    accepted_earlier: u64,
    unsigned: u64,
    refused: u64,
    unverified: u64,
    failing: Vec<Failing>,
    not_read: Vec<String>,
}

impl Signatures {
    /// The result when nobody looked at a signature.
    pub fn without(reason: Reason) -> Signatures {
        Signatures {
            without: Some(reason),
            ..Signatures::default()
        }
    }

    /// The result for the published ledgers of all remotes. The commits in `earlier` were accepted by an earlier check, and
    /// Git was not asked about them now.
    pub fn of(ledgers: &[RemoteLedger], earlier: &BTreeSet<CommitId>) -> Signatures {
        let mut report = Signatures::default();
        if ledgers.is_empty() {
            return Signatures::without(Reason::NothingPublished);
        }
        // Two remotes can have the same commit. The place of one that is not accepted, or none for the others.
        let mut seen: BTreeMap<&CommitId, Option<usize>> = BTreeMap::new();
        for ledger in ledgers {
            // The copy of a ledger has a commit at least, so an empty list is no whole one.
            let commits = match &ledger.history {
                History::Whole(commits) if !commits.is_empty() => commits,
                History::Whole(_) | History::NotRead => {
                    report.not_read.push(ledger.remote.clone());
                    continue;
                }
            };
            for (commit, signature) in commits {
                if let Some(place) = seen.get(commit) {
                    let failing = place.and_then(|place| report.failing.get_mut(place));
                    if let Some(failing) = failing {
                        failing.remotes.push(ledger.remote.clone());
                    }
                    continue;
                }
                let place = report.add(commit, *signature, earlier, &ledger.remote);
                seen.insert(commit, place);
            }
        }
        report
    }

    /// Counts a commit, and gives its place among those that are not accepted.
    fn add(
        &mut self,
        commit: &CommitId,
        signature: Signature,
        earlier: &BTreeSet<CommitId>,
        remote: &str,
    ) -> Option<usize> {
        let (count, why) = match signature {
            Signature::Accepted if earlier.contains(commit) => (&mut self.accepted_earlier, None),
            Signature::Accepted => (&mut self.accepted, None),
            Signature::NotSigned => (&mut self.unsigned, Some(Unproven::NotSigned)),
            Signature::NotAccepted => (&mut self.refused, Some(Unproven::NotAccepted)),
            Signature::CannotVerify => (&mut self.unverified, Some(Unproven::CannotVerify)),
        };
        *count = count.saturating_add(1);
        let place = self.failing.len();
        let why = why.filter(|_| place < MAX_PROBLEMS)?;
        self.failing.push(Failing {
            commit: commit.clone(),
            why,
            remotes: vec![remote.to_string()],
        });
        Some(place)
    }

    /// Why nobody looked at a signature, if nobody did.
    pub fn not_looked(&self) -> Option<Reason> {
        self.without
    }

    /// The word for the result. What is certainly wrong counts before what could not be found out.
    pub fn outcome(&self) -> Outcome {
        if self.failures() > 0 {
            return Outcome::Fail;
        }
        match self.without {
            Some(reason) => Outcome::NotChecked(reason),
            None if self.unverified > 0 => Outcome::NotChecked(Reason::NoSignatureProgram),
            None => Outcome::Pass,
        }
    }

    /// How many things are wrong: commits without a good signature, and ledgers that were not read whole.
    pub fn failures(&self) -> u64 {
        let not_read = u64::try_from(self.not_read.len()).unwrap_or(u64::MAX);
        self.unsigned
            .saturating_add(self.refused)
            .saturating_add(not_read)
    }

    /// How many commits this check looked at.
    pub fn checked(&self) -> u64 {
        self.accepted
            .saturating_add(self.unsigned)
            .saturating_add(self.refused)
            .saturating_add(self.unverified)
    }

    /// How many of those Git accepts.
    pub fn accepted(&self) -> u64 {
        self.accepted
    }

    /// How many of those have no signature.
    pub fn unsigned(&self) -> u64 {
        self.unsigned
    }

    /// How many of those have a signature that Git does not accept.
    pub fn refused(&self) -> u64 {
        self.refused
    }

    /// How many of those have a signature that Git could not look at.
    pub fn unverified(&self) -> u64 {
        self.unverified
    }

    /// How many commits an earlier check accepted, and this one did not look at.
    pub fn accepted_earlier(&self) -> u64 {
        self.accepted_earlier
    }

    /// The commits without an accepted signature, at most [`MAX_PROBLEMS`], in the order of the histories.
    pub fn failing(&self) -> &[Failing] {
        &self.failing
    }

    /// The remotes whose ledger could not be listed whole.
    pub fn not_read(&self) -> &[String] {
        &self.not_read
    }
}
