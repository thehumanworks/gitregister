//! The result `history`: every commit of the ledger has everything that each of its parents has (REQ-LEDGER-001).

use super::{Fault, Outcome, Problem, Problems, Reason, name_of, outcome};
use crate::ids::CommitId;

/// How a path differs between a parent and its commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Only the commit has it.
    Added,
    /// Only the parent has it.
    Removed,
    /// Both have it, with other content or another mode.
    Changed,
    /// It is a file in one of them and a link or a submodule in the other.
    TypeChanged,
}

/// The report about the commits of a ledger. A commit without parents changes nothing.
#[derive(Debug, Clone, Default)]
pub struct History {
    commits: u64,
    problems: Problems,
    without: Option<Reason>,
}

impl History {
    /// The report about a history of which nothing was looked at yet.
    pub fn new() -> History {
        History::default()
    }

    /// The report without a history to look at.
    pub fn without_ledger(reason: Reason) -> History {
        History {
            without: Some(reason),
            ..History::default()
        }
    }

    /// Counts a commit that is looked at.
    pub fn commit(&mut self) {
        self.commits = self.commits.saturating_add(1);
    }

    /// Judges a path that differs between a commit and one of its parents.
    pub fn step(&mut self, commit: &CommitId, parent: &CommitId, path: &[u8], change: Change) {
        let fault = match change {
            Change::Added => return,
            Change::Removed => Fault::Removed(parent.clone()),
            Change::Changed => Fault::Changed(parent.clone()),
            Change::TypeChanged => Fault::TypeChanged(parent.clone()),
        };
        self.problem(&String::from_utf8_lossy(path), commit, fault);
    }

    /// Notes a commit whose differences cannot be read. `name` is the ref that leads to it.
    pub fn unreadable(&mut self, name: &str, commit: &CommitId) {
        self.problem(name, commit, Fault::NoDifferences);
    }

    /// How many commits were looked at.
    pub fn commits(&self) -> u64 {
        self.commits
    }

    /// What is wrong.
    pub fn problems(&self) -> &Problems {
        &self.problems
    }

    /// The word for the result. Without a new commit it passes: those before were checked.
    pub fn outcome(&self) -> Outcome {
        outcome(&self.problems, self.without)
    }

    fn problem(&mut self, name: &str, commit: &CommitId, fault: Fault) {
        self.problems.add(Problem {
            name: name_of(name),
            commit: Some(commit.clone()),
            file: None,
            fault,
        });
    }
}
