//! Why the store gave no answer or did not take a plan.

use std::fmt;

use register_core::ids::CommitId;
use register_core::ledger::TreeError;
use register_core::session_tree::SessionTreeError;

use crate::HostError;

/// What kind of object an ID names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    Commit,
    Tree,
    Blob,
    Tag,
}

impl ObjectKind {
    pub(super) fn parse(word: &str) -> Option<ObjectKind> {
        match word {
            "commit" => Some(ObjectKind::Commit),
            "tree" => Some(ObjectKind::Tree),
            "blob" => Some(ObjectKind::Blob),
            "tag" => Some(ObjectKind::Tag),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            ObjectKind::Commit => "commit",
            ObjectKind::Tree => "tree",
            ObjectKind::Blob => "blob",
            ObjectKind::Tag => "tag",
        }
    }
}

/// What is wrong with an object that has to be there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    /// The ref has no object ID in it.
    Unreadable,
    /// The object is not in the store.
    Missing,
    /// The object is there and is of another kind than its place asks for.
    Kind {
        found: ObjectKind,
        expected: ObjectKind,
    },
}

/// Why the store cannot be read or written. It names operations, refs, paths and object IDs, and never holds content
/// of a blob or words of Git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The machine gave no answer, or Git failed.
    Host(HostError),
    /// Git printed something that this program does not understand.
    Unexpected { operation: &'static str },
    /// The store lacks an object or has a wrong one. This is what a repair has to know.
    Damaged {
        /// The ref, the commit or the path in a tree that leads to the object.
        name: String,
        /// The ID that is there, when there is one.
        id: Option<String>,
        /// What is wrong.
        damage: Damage,
    },
    /// The tree of `commit` has more files, or more bytes, than one read accepts.
    TooLarge { commit: CommitId, limit: u64 },
    /// The tree of `commit` is not a ledger.
    Ledger { commit: CommitId, error: TreeError },
    /// The tree of `commit`, where the ref of a session points, is not a tree of that session. A writer that has a
    /// tree to write replaces the commit, unless the tree is newer.
    Session {
        commit: CommitId,
        error: SessionTreeError,
    },
    /// The session tree is good, and `commit` is not the commit that the format fixes for it: it has a parent, or other
    /// text.
    SessionCommit { commit: CommitId },
    /// The ledger has other content than the plan at a path that both have.
    Conflict { path: String },
    /// The new ledger commit would not keep everything of `parent`, or not add what was planned. Nothing was moved.
    NotAnAddition { parent: CommitId },
    /// A file with which Git locks a ref, or all of them, is in the way. Nothing was moved. A writer without the lock of
    /// the store never removes it, however old it is.
    LockedByGit { path: String },
    /// A pack has no index and Git did not make one, so the packs were left as they are. The path starts in the store.
    PackWithoutIndex { path: String },
    /// Somebody else holds the lock of the store.
    Busy,
}

impl StoreError {
    /// Whether it says that a session is not what its ref promises. Another place can still have it whole. Every other error is
    /// about the store or the machine.
    pub fn is_about_content(&self) -> bool {
        matches!(
            self,
            StoreError::Session { .. }
                | StoreError::SessionCommit { .. }
                | StoreError::TooLarge { .. }
                | StoreError::Damaged { .. }
        )
    }
}

impl From<HostError> for StoreError {
    fn from(error: HostError) -> StoreError {
        StoreError::Host(error)
    }
}

impl std::error::Error for StoreError {}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Host(error) => write!(f, "{error}"),
            StoreError::Unexpected { operation } => write!(
                f,
                "`git {operation}` gave an answer that gitregister does not understand. Check that `git version` is a released version."
            ),
            StoreError::Damaged { name, id, damage } => {
                // The name can be a path of a tree that anybody may have written.
                write!(f, "The register is damaged: {}", name.escape_debug())?;
                if let Some(id) = id {
                    write!(f, " ({id})")?;
                }
                match damage {
                    Damage::Unreadable => write!(f, " is not a readable ref.")?,
                    Damage::Missing => write!(f, " is missing.")?,
                    Damage::Kind { found, expected } => {
                        let (found, expected) = (found.as_str(), expected.as_str());
                        write!(f, " is a {found} and not a {expected}.")?;
                    }
                }
                write!(f, " Run `git register repair`.")
            }
            StoreError::TooLarge { commit, limit } => write!(
                f,
                "The tree of {} is larger than the limit of {limit}, so it was not read.",
                commit.as_str()
            ),
            StoreError::Ledger { commit, error } => write!(f, "{}: {error}", commit.as_str()),
            StoreError::Session { commit, error } => write!(f, "{}: {error}", commit.as_str()),
            StoreError::SessionCommit { commit } => write!(
                f,
                "{}: not a valid session commit: it has a parent, or text that the format does not allow",
                commit.as_str()
            ),
            StoreError::Conflict { path } => write!(
                f,
                "The ledger has other content at {}, so one of the two is damaged. Run `git register verify`.",
                path.escape_debug()
            ),
            StoreError::NotAnAddition { parent } => write!(
                f,
                "The new ledger would not keep all of {}, so nothing was written. Run `git register verify`.",
                parent.as_str()
            ),
            StoreError::LockedByGit { path } => write!(
                f,
                "A Git lock is in the way of the write: {}. If no other Git or gitregister is running here, a write that was interrupted left it, and `git register repair --nothing-running` removes it.",
                path.escape_debug()
            ),
            StoreError::PackWithoutIndex { path } => write!(
                f,
                "A pack in the store has no index and Git cannot make one, so nobody can read it or empty it: {}. If no other Git or gitregister is running here, `git register repair --nothing-running` removes it.",
                path.escape_debug()
            ),
            StoreError::Busy => write!(
                f,
                "Another gitregister is writing to the register. Run the command again."
            ),
        }
    }
}
