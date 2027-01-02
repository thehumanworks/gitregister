//! The result about the signatures of the commits that were published (ARCHITECTURE section 5.8).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use super::{MAX_PROBLEMS, Outcome, Reason};
use crate::check::{History, RemoteLedger, Signature};
use crate::ids::CommitId;

/// A commit of a published ledger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub commit: CommitId,
    pub parents: Vec<CommitId>,
    /// Whether it has a signature, good or bad.
    pub is_signed: bool,
}

/// The published ledgers, each with all of its history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub ledgers: Vec<RemoteLedger>,
    /// The commits that an earlier check accepted. Git was not asked about them again, and they stand as accepted.
    pub accepted_earlier: BTreeSet<CommitId>,
    /// How the unsigned commits lie in the ledger of each remote that does not leave out all of them.
    pub unsigned: Vec<(String, Unsigned)>,
}

/// How the commits without a signature lie in a ledger, without those that are left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unsigned {
    /// They end with this commit, and every commit that has a signature comes after it.
    Beginning(CommitId),
    /// Not every commit that has a signature comes after this one: one is before it or beside it.
    AmongSigned(CommitId),
    /// The user names a commit up to which this ledger needs no signature. This one is neither that commit nor before it, and no
    /// commit before it has a signature.
    NotLeftOut(CommitId),
}

/// The remote whose `signedFrom` names no commit of its ledger, so that nothing was judged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotInLedger(pub String);

impl Published {
    /// Judges every commit of the ledgers, of which one that was not listed whole has no commits here. `from` has for a remote
    /// the commit that its `signedFrom` names: this one and all before it need no signature in the ledger of that remote.
    ///
    /// `ask` asks Git, once for each commit that has a signature, that some remote does not leave out and that is not in
    /// `accepted_earlier`.
    pub fn judge<E>(
        listed: &[(String, Option<Vec<Listed>>)],
        from: &BTreeMap<String, CommitId>,
        accepted_earlier: BTreeSet<CommitId>,
        mut ask: impl FnMut(&CommitId) -> Result<Signature, E>,
    ) -> Result<Result<Published, NotInLedger>, E> {
        // Before anything is judged.
        let mut histories = Vec::with_capacity(listed.len());
        for (remote, commits) in listed {
            let left_out = match (commits, from.get(remote)) {
                (Some(commits), Some(from)) => match up_to(commits, from) {
                    Some(left_out) => left_out,
                    None => return Ok(Err(NotInLedger(remote.clone()))),
                },
                _ => BTreeSet::new(),
            };
            histories.push((remote, commits, left_out));
        }
        let mut known: BTreeMap<&CommitId, Signature> = BTreeMap::new();
        let mut ledgers = Vec::with_capacity(listed.len());
        let mut unsigned = Vec::new();
        for (remote, commits, left_out) in histories {
            let mut history = History::NotRead;
            if let Some(commits) = commits {
                let mut judged = Vec::with_capacity(commits.len());
                for Listed {
                    commit, is_signed, ..
                } in commits
                {
                    let signature = match known.get(commit) {
                        _ if left_out.contains(commit) => Signature::LeftOut,
                        _ if accepted_earlier.contains(commit) => Signature::Accepted,
                        Some(signature) => *signature,
                        None if *is_signed => ask(commit)?,
                        None => Signature::NotSigned,
                    };
                    // Another remote may not leave it out.
                    if signature != Signature::LeftOut {
                        known.insert(commit, signature);
                    }
                    judged.push((commit.clone(), signature));
                }
                history = History::Whole(judged);
                let how = Unsigned::of(commits, &left_out);
                unsigned.extend(how.map(|how| (remote.clone(), how)));
            }
            ledgers.push(RemoteLedger {
                remote: remote.clone(),
                history,
            });
        }
        Ok(Ok(Published {
            ledgers,
            accepted_earlier,
            unsigned,
        }))
    }
}

impl Unsigned {
    /// None when no commit is without a signature, and when no one commit ends those that are.
    fn of(commits: &[Listed], left_out: &BTreeSet<&CommitId>) -> Option<Unsigned> {
        let unsigned: Vec<&CommitId> = commits
            .iter()
            .filter(|one| !one.is_signed && !left_out.contains(&one.commit))
            .map(|one| &one.commit)
            .collect();
        if unsigned.is_empty() {
            return None;
        }
        let mut children: Lines<'_> = BTreeMap::new();
        for one in commits {
            for parent in &one.parents {
                children.entry(parent).or_default().push(&one.commit);
            }
        }
        let signed = commits.iter().filter(|one| one.is_signed);
        let after = reached(&children, signed.map(|one| &one.commit).collect());
        if let Some(found) = unsigned.iter().find(|commit| after.contains(*commit)) {
            return Some(Unsigned::AmongSigned((*found).clone()));
        }
        // The commit that is named is left out itself, so without one the user has named none.
        if !left_out.is_empty() {
            return unsigned
                .first()
                .map(|first| Unsigned::NotLeftOut((*first).clone()));
        }
        // No signature came before any of them, so all of these are unsigned.
        let all = reached(&parents_of(commits), unsigned.clone());
        let is_last = |commit: &&&CommitId| {
            let mut children = children.get(**commit).into_iter().flatten();
            !children.any(|child| all.contains(child))
        };
        let last: Vec<&CommitId> = unsigned.iter().filter(is_last).copied().collect();
        if let Some(beside) = beside_signed(commits, &children, &last) {
            return Some(Unsigned::AmongSigned(beside.clone()));
        }
        let mut last = last.iter();
        match (last.next(), last.next()) {
            (Some(last), None) => Some(Unsigned::Beginning((*last).clone())),
            _ => None,
        }
    }
}

/// The first of these commits that some signed commit does not come after. They are the last unsigned ones of a history in which
/// no signature came before an unsigned commit.
///
/// It is enough to look at the signed commits without a signed parent, because every other one comes after one of those. All
/// before such a commit is unsigned, and after a last unsigned commit there are signed ones only, so it comes after that one
/// only as its child.
fn beside_signed<'l>(
    commits: &[Listed],
    children: &Lines<'_>,
    last: &[&'l CommitId],
) -> Option<&'l CommitId> {
    let signed = commits.iter().filter(|one| one.is_signed);
    let signed: BTreeSet<&CommitId> = signed.map(|one| &one.commit).collect();
    let first = commits.iter().filter(|one| {
        let mut parents = one.parents.iter();
        one.is_signed && !parents.any(|parent| signed.contains(parent))
    });
    let first: BTreeSet<&CommitId> = first.map(|one| &one.commit).collect();
    let is_before_all = |commit: &CommitId| {
        let children = children.get(commit).into_iter().flatten().copied();
        first.is_subset(&children.collect())
    };
    last.iter().copied().find(|commit| !is_before_all(commit))
}

/// The parents of each commit, or its children.
type Lines<'l> = BTreeMap<&'l CommitId, Vec<&'l CommitId>>;

fn parents_of(commits: &[Listed]) -> Lines<'_> {
    let commits = commits.iter();
    commits
        .map(|one| (&one.commit, one.parents.iter().collect()))
        .collect()
}

/// These commits and all to which the lines lead from them.
fn reached<'l>(lines: &Lines<'l>, mut open: Vec<&'l CommitId>) -> BTreeSet<&'l CommitId> {
    let mut reached = BTreeSet::new();
    // Each commit adds its lines once.
    while let Some(commit) = open.pop() {
        if reached.insert(commit) {
            open.extend(lines.get(commit).into_iter().flatten().copied());
        }
    }
    reached
}

/// This commit of a history and all before it, or none when the history does not have it.
fn up_to<'l>(commits: &'l [Listed], last: &CommitId) -> Option<BTreeSet<&'l CommitId>> {
    let last = commits.iter().find(|one| one.commit == *last)?;
    Some(reached(&parents_of(commits), vec![&last.commit]))
}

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
    /// The remotes whose ledger has it and does not leave it out. The names can be any text.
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
    left_out: u64,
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
        // With a remote that leaves it out. Another one may not.
        let mut left_out: BTreeMap<&CommitId, &str> = BTreeMap::new();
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
                if *signature == Signature::LeftOut {
                    left_out.insert(commit, &ledger.remote);
                    continue;
                }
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
        for (commit, remote) in left_out {
            if !seen.contains_key(commit) {
                report.add(commit, Signature::LeftOut, earlier, remote);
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
            Signature::LeftOut => (&mut self.left_out, None),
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

    /// How many commits need no signature, because every remote whose ledger has them leaves them out.
    pub fn left_out(&self) -> u64 {
        self.left_out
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
