//! What `verify` says about a register (ARCHITECTURE section 5.8): four results, each with every problem that was found.
//!
//! The readers of the ledger and of session trees stop at the first problem, because a command must not act on a damaged
//! store. The reports here go on, and judge by the same rules: each file goes through those readers.
//!
//! A report is built from facts that are given one at a time, so that a ledger of any size can be judged. It names paths,
//! refs, commits and IDs, and never holds content (REQ-NFR-006).

mod content;
mod history;
mod signatures;
mod state;
mod structure;
mod words;

pub use content::{Contents, Transcript};
pub use history::{Change, History};
pub use signatures::{Failing, Listed, NotInLedger, Published, Signatures, Unproven, Unsigned};
pub use state::{StateFile, Verified, captured};
pub use structure::{Known, Structure};

use crate::ids::{CommitId, RecordId, SnapshotId};
use crate::ledger::TreeProblem;
use crate::session_tree::SessionTreeProblem;

/// The most problems of a result that are kept. More are counted.
pub const MAX_PROBLEMS: usize = 10_000;

/// With this many problems in a result nobody looks for more. A few objects can make a tree of any number of files, but
/// each of those files has a path of its own, so nearly all of them are problems.
const HOPELESS: u64 = 1_000_000;

/// The most bytes of a path that are kept. No valid path is nearly as long.
const MAX_NAME_BYTES: usize = 1_000;

/// Something that is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// The path in the ledger, or the ref. It can be any text.
    pub name: String,
    /// The commit that it is about, unless that is the head of the ledger.
    pub commit: Option<CommitId>,
    /// The path in the tree of a session.
    pub file: Option<String>,
    /// What is wrong.
    pub fault: Fault,
}

/// What is wrong. Its words are its `Display`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// A file of the ledger breaks a rule by itself.
    Ledger(TreeProblem),
    /// The ledger has more than one entry for this snapshot.
    Conflict(SnapshotId),
    /// An object cannot be read.
    Lost(Lost),
    /// The commit does not have a path that this parent of it has.
    Removed(CommitId),
    /// The path has other content than in this parent.
    Changed(CommitId),
    /// The path is of another type than in this parent.
    TypeChanged(CommitId),
    /// What the commit changed cannot be read.
    NoDifferences,
    /// The tree is not one of the session, or a transcript is not the one that its manifest describes.
    Session(SessionTreeProblem),
    /// The tree is good, and the commit is not the one that the format fixes for it.
    SessionCommit,
    /// The ledger has no entry for the snapshot.
    NoEntry,
    /// This entry of the ledger says something else than the manifest of its snapshot.
    OtherEntry(RecordId),
}

/// Why an object cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lost {
    /// The ref holds no object ID.
    Ref,
    /// It is not in the store, or its bytes there are damaged.
    Missing,
    /// It is larger than anything that can be right.
    TooLarge,
    /// It is of another kind than its place asks for.
    Kind,
}

/// The problems of one result.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Problems {
    first: Vec<Problem>,
    count: u64,
}

impl Problems {
    /// The first of them, at most [`MAX_PROBLEMS`], in the order in which they were found.
    pub fn first(&self) -> &[Problem] {
        &self.first
    }

    /// How many there are.
    pub fn count(&self) -> u64 {
        self.count
    }

    /// Whether there are so many that the rest is not worth a look.
    pub fn is_hopeless(&self) -> bool {
        self.count >= HOPELESS
    }

    fn add(&mut self, problem: Problem) {
        self.count = self.count.saturating_add(1);
        if self.first.len() < MAX_PROBLEMS {
            self.first.push(problem);
        }
    }
}

/// The word for a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Something was checked, and nothing is wrong.
    Pass,
    /// Something is wrong.
    Fail,
    /// Nothing was checked, and why.
    NotChecked(Reason),
}

/// Why nothing was checked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// There is no ledger yet.
    NothingRecorded,
    /// The ledger cannot be opened.
    NoLedger,
    /// Nobody asks for signatures.
    NotRequired,
    /// No session has a transcript in this store.
    NoTranscript,
    /// Those that are here were written by a newer version.
    Newer,
    /// The ledger names no session that it did not name at the last check.
    NothingNew,
    /// The store has no copy of a remote's ledger.
    NothingPublished,
    /// Git could not run the program that checks a signature.
    NoSignatureProgram,
    /// The value of this key is no boolean, so it cannot be told whether signing is required.
    NoBoolean(&'static str),
    /// Git did not give the configuration, so it cannot be told whether signing is required.
    NoConfiguration,
    /// `signedFrom` of a remote names no commit of its ledger, so it cannot be told which commits need a signature.
    NotInLedger,
    /// Git did not give the configuration, so it cannot be told which commits need a signature.
    NoSignedFrom,
}

/// The one rule for the word of a result: a problem is a failure, whatever else was not checked, and a result without a
/// problem passes only when something was checked.
pub fn outcome(problems: &Problems, not_checked: Option<Reason>) -> Outcome {
    match not_checked {
        _ if problems.count > 0 => Outcome::Fail,
        Some(reason) => Outcome::NotChecked(reason),
        None => Outcome::Pass,
    }
}

/// Whether the commit that was looked at can be noted as good, so that the next check begins after it. That no transcript
/// is here is no reason against it: a register can have none for ever, and then every check would be a full one. A
/// transcript that this version cannot read is one, because a later version can.
pub fn is_verified(structure: Outcome, history: Outcome, content: Outcome) -> bool {
    let is_good = matches!(
        content,
        Outcome::Pass | Outcome::NotChecked(Reason::NoTranscript | Reason::NothingNew)
    );
    structure == Outcome::Pass && history == Outcome::Pass && is_good
}

/// The start of a path, which is all of it unless somebody made one to fill the memory.
fn name_of(path: &str) -> String {
    let mut end = path.len().min(MAX_NAME_BYTES);
    while !path.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    let start = path.get(..end).unwrap_or_default();
    let more = if end < path.len() { "…" } else { "" };
    format!("{start}{more}")
}
