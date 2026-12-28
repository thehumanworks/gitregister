//! The words for what is wrong and for what was not checked: the one table for the text and the JSON of `verify`.

use std::fmt;

use register_kernel::limits::MAX_CANONICAL_BYTES;

use super::{Fault, Lost, Reason};
use crate::ledger::TreeProblem;
use crate::session_tree::{MAX_SNAPSHOTS, SessionTreeProblem};

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Ledger(problem) => of_ledger(problem, f),
            Fault::Conflict(snapshot) => write!(
                f,
                "one of several different entries for the snapshot {}",
                snapshot.as_str()
            ),
            Fault::Lost(lost) => write!(f, "{lost}"),
            Fault::Removed(parent) => {
                write!(
                    f,
                    "removed by this commit; its parent {} has it",
                    parent.as_str()
                )
            }
            Fault::Changed(parent) => write!(
                f,
                "changed by this commit; its parent {} has it otherwise",
                parent.as_str()
            ),
            Fault::TypeChanged(parent) => write!(
                f,
                "made another type of file by this commit; it was one in its parent {}",
                parent.as_str()
            ),
            Fault::NoDifferences => write!(
                f,
                "what this commit changed cannot be read; an object of it or of a parent is missing or damaged"
            ),
            Fault::Session(problem) => of_session(problem, f),
            Fault::SessionCommit => write!(
                f,
                "not the commit that the format fixes for this tree: it has a parent, or another text"
            ),
            Fault::NoEntry => write!(f, "the ledger has no entry for this snapshot"),
            Fault::OtherEntry(record) => write!(
                f,
                "the entry {} of the ledger is not the one that this manifest gives",
                record.as_str()
            ),
        }
    }
}

impl fmt::Display for Lost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Lost::Ref => "not a readable ref",
            Lost::Missing => "missing in the store, or damaged there",
            Lost::TooLarge => "too large to be right, so it was not read",
            Lost::Kind => "an object of the wrong type",
        })
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Reason::NoBoolean(key) => {
                return write!(
                    f,
                    "whether signing is required cannot be told, because {key} is neither true nor false"
                );
            }
            Reason::NothingRecorded => "nothing is recorded",
            Reason::NoLedger => "the ledger cannot be opened",
            Reason::NotRequired => "signing is not required",
            Reason::NoTranscript => "there is no transcript here",
            Reason::Newer => "a newer gitregister wrote what is here",
            Reason::NothingNew => "nothing new since the last check",
            Reason::NothingPublished => "no ledger of a remote is here",
            Reason::NoSignatureProgram => "Git could not run the program that checks signatures",
            Reason::NoConfiguration => {
                "whether signing is required cannot be told, because Git did not give the configuration"
            }
            Reason::NotInLedger => "signedFrom of a remote names no commit of its ledger",
            Reason::NoSignedFrom => {
                "which commits need a signature cannot be told, because Git did not give the configuration"
            }
        })
    }
}

fn of_ledger(problem: &TreeProblem, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match problem {
        TreeProblem::NoFormat => "this file is missing",
        TreeProblem::BadFormat => "not ledger format 1; a newer gitregister may be able to read it",
        TreeProblem::Mode => "not a regular file with mode 100644",
        TreeProblem::Shape => "a ledger has nothing at such a path",
        TreeProblem::TooLarge => {
            return write!(f, "larger than the {MAX_CANONICAL_BYTES} bytes of a record");
        }
        TreeProblem::Record(error) => return write!(f, "{error}"),
        TreeProblem::NotAtItsPath => "the record belongs at another path",
        TreeProblem::Repeated => "the tree has this path more than once",
    })
}

fn of_session(problem: &SessionTreeProblem, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match problem {
        SessionTreeProblem::NoFormat => "this file is missing",
        SessionTreeProblem::BadFormat => "not the format of a session tree",
        SessionTreeProblem::Newer => "written by a newer gitregister",
        SessionTreeProblem::Mode => "not a regular file with mode 100644",
        SessionTreeProblem::Shape => "a session tree has nothing at such a path",
        SessionTreeProblem::TooLarge => "larger than this file can be",
        SessionTreeProblem::Manifest(error) => return write!(f, "{error}"),
        SessionTreeProblem::NotItsId => "the manifest belongs to another snapshot ID",
        SessionTreeProblem::OtherSession => "the manifest is of another session",
        SessionTreeProblem::NoManifest => "the manifest of this transcript is missing",
        SessionTreeProblem::NoTranscript => "the transcript of this snapshot is missing",
        SessionTreeProblem::Size => "the transcript has another size than its manifest says",
        SessionTreeProblem::Hash => "the transcript has another hash than its manifest says",
        SessionTreeProblem::Repeated => "the tree has this path more than once",
        SessionTreeProblem::TooManySnapshots => {
            return write!(f, "a session tree holds at most {MAX_SNAPSHOTS} snapshots");
        }
    })
}
