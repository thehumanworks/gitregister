//! Why nothing came of a call to a remote.

use std::fmt;

use register_core::ids::CommitId;
use register_core::sync::transport::{Refusal, RemoteRef};

use crate::{HostError, Output, StoreError};

/// Why a remote gave no answer. This is for advice alone: what is done next is the same for all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAnswer {
    /// There is no repository at the address.
    NoRepository,
    /// The remote wants a user name or a password, and nobody is there to be asked.
    PasswordWanted,
    /// Something else. Git's words say what.
    Other,
}

impl NoAnswer {
    /// What Git's words about its own failure say. They are the same in every version that is supported, and they are not
    /// the answer of a remote to a push, which nothing here reads. They are read as Git wrote them: of the words that may be
    /// shown, a user name can have taken a part away.
    pub(super) fn of(output: &Output) -> NoAnswer {
        let words = String::from_utf8_lossy(&output.stderr);
        if words.contains("terminal prompts disabled") {
            NoAnswer::PasswordWanted
        } else if words.contains("does not appear to be a git repository") {
            NoAnswer::NoRepository
        } else {
            NoAnswer::Other
        }
    }
}

/// What Git and a remote said, for a person. It has no `Debug` of its own, because it comes from outside.
#[derive(Clone, PartialEq, Eq)]
pub enum Words {
    /// This, as [`shown_words`](register_core::sync::transport::shown_words) has it. It can hold anything, so it is escaped
    /// before it is shown, and never logged.
    Passed(String),
    /// Nothing of it is passed on, because a URL of the remote may hold a password. Git ended with this status.
    HeldBack { status: i32 },
}

impl Words {
    /// Adds what a later command for the same remote said. Of two that are held back the first one counts.
    pub(super) fn append(&mut self, more: Words) {
        if let (Words::Passed(words), Words::Passed(more)) = (self, more) {
            words.push_str(&more);
        }
    }
}

/// Why a transport call has no result.
#[derive(Clone, PartialEq, Eq)]
pub enum TransportError {
    /// The machine gave no answer.
    Host(HostError),
    /// The store cannot be read or written, or a ledger is larger than one read accepts.
    Store(StoreError),
    /// Nothing is done with this remote, because of the configuration. No Git that could write was started.
    Refused(Refusal),
    /// The remote gave no answer. The words are Git's.
    Unreachable { why: NoAnswer, words: Words },
    /// The remote has the commit, and Git could not fetch it. The words are Git's.
    NotFetched { commit: CommitId, words: Words },
    /// Git could not finish a fetch, and nothing can be written to this directory of the store. That is no fault of the
    /// remote.
    StoreNotWritten { directory: String },
    /// Something that the commit needs is neither on the remote nor here. The object is the first one that is missing,
    /// when Git can name it.
    Incomplete {
        commit: CommitId,
        missing: Option<String>,
    },
    /// The new ledger commit does not have the expected one as a parent. To push it would drop records from the remote, so
    /// nothing was pushed.
    NotAfter { expected: CommitId },
    /// What the remote has at a ref, or what a ref was to get, is an object of another kind. It is not used, and nothing was
    /// pushed.
    NotCommit { name: RemoteRef, id: CommitId },
    /// The store does not have all of a commit that was to be pushed by itself. What the remote has already, by the expected
    /// value, does not count. The object is one that is missing, when Git can name it. Nothing was pushed.
    NotWhole {
        name: RemoteRef,
        commit: CommitId,
        missing: Option<String>,
    },
    /// The store does not have the commit that this ref is to be moved from. The caller fetches it first. Nothing was pushed.
    NotInStore { name: RemoteRef, expected: CommitId },
}

impl From<HostError> for TransportError {
    fn from(error: HostError) -> TransportError {
        TransportError::Host(error)
    }
}

impl From<StoreError> for TransportError {
    fn from(error: StoreError) -> TransportError {
        match error {
            StoreError::Host(error) => TransportError::Host(error),
            error => TransportError::Store(error),
        }
    }
}

impl From<Refusal> for TransportError {
    fn from(refusal: Refusal) -> TransportError {
        TransportError::Refused(refusal)
    }
}

impl std::error::Error for TransportError {}

/// Without the words, which come from outside.
impl fmt::Debug for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransportError::Host(error) => f.debug_tuple("Host").field(error).finish(),
            TransportError::Store(error) => f.debug_tuple("Store").field(error).finish(),
            TransportError::Refused(refusal) => f.debug_tuple("Refused").field(refusal).finish(),
            TransportError::Unreachable { why, .. } => f
                .debug_struct("Unreachable")
                .field("why", why)
                .finish_non_exhaustive(),
            TransportError::NotFetched { commit, .. } => f
                .debug_struct("NotFetched")
                .field("commit", commit)
                .finish_non_exhaustive(),
            TransportError::StoreNotWritten { directory } => f
                .debug_struct("StoreNotWritten")
                .field("directory", directory)
                .finish(),
            TransportError::Incomplete { commit, missing } => f
                .debug_struct("Incomplete")
                .field("commit", commit)
                .field("missing", missing)
                .finish(),
            TransportError::NotAfter { expected } => f
                .debug_struct("NotAfter")
                .field("expected", expected)
                .finish(),
            TransportError::NotCommit { name, id } => f
                .debug_struct("NotCommit")
                .field("name", name)
                .field("id", id)
                .finish(),
            TransportError::NotWhole {
                name,
                commit,
                missing,
            } => f
                .debug_struct("NotWhole")
                .field("name", name)
                .field("commit", commit)
                .field("missing", missing)
                .finish(),
            TransportError::NotInStore { name, expected } => f
                .debug_struct("NotInStore")
                .field("name", name)
                .field("expected", expected)
                .finish(),
        }
    }
}

// The words of Git are not in these texts: whoever shows them escapes them first.
impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.describe(f, "git register")
    }
}

impl TransportError {
    /// Format only the suggested commands with the name the caller used. A path may contain those same words.
    pub fn for_program<'a>(&'a self, invoked: &'a str) -> impl fmt::Display + 'a {
        fmt::from_fn(move |f| self.describe(f, invoked))
    }

    fn describe(&self, f: &mut fmt::Formatter<'_>, invoked: &str) -> fmt::Result {
        match self {
            TransportError::Host(error) => write!(f, "{}", error.for_program(invoked)),
            TransportError::Store(error) => write!(f, "{}", error.for_program(invoked)),
            TransportError::Refused(refusal) => write!(f, "{refusal}."),
            TransportError::Unreachable { why, words } => f.write_str(match why {
                NoAnswer::NoRepository => {
                    "There is no Git repository at the address of the remote. Check it with `git remote -v`."
                }
                NoAnswer::PasswordWanted => {
                    return write!(f, "The remote asks for a user name or a password, which a command in the background cannot give. Run `{invoked} sync` yourself, or set up a credential helper.");
                }
                // Whoever says that words are held back says what shows them.
                NoAnswer::Other if matches!(words, Words::HeldBack { .. }) => {
                    "The remote gave no answer."
                }
                NoAnswer::Other => {
                    "The remote gave no answer. Try `git ls-remote` with its name."
                }
            }),
            TransportError::NotFetched { commit, .. } => write!(
                f,
                "Git could not fetch {} from the remote, although it is there. Run the command again.",
                commit.as_str()
            ),
            TransportError::StoreNotWritten { directory } => write!(
                f,
                "The store of this clone cannot be written, so nothing was fetched: no file can be made in {directory:?}. Check that the directory is there, its permissions and the free space on its disk, then run the command again."
            ),
            TransportError::Incomplete { commit, missing } => {
                write!(f, "The remote did not send all of {}", commit.as_str())?;
                if let Some(missing) = missing {
                    write!(f, ": the object {} is missing", missing.escape_debug())?;
                }
                write!(
                    f,
                    ". Nothing of it is used. Somebody who has all of it can publish it again with `{invoked} sync --restore <remote>`."
                )
            }
            TransportError::NotAfter { expected } => write!(
                f,
                "The new ledger does not continue {}, which is on the remote, so it was not pushed. This is a bug of gitregister; please report it.",
                expected.as_str()
            ),
            TransportError::NotCommit { name, id } => write!(
                f,
                "The object {} for {} is not a commit, so nothing was done with it.",
                id.as_str(),
                name.as_str()
            ),
            TransportError::NotWhole {
                name,
                commit,
                missing,
            } => {
                write!(
                    f,
                    "The store does not have all of {}, which was to be pushed to {}",
                    commit.as_str(),
                    name.as_str()
                )?;
                if let Some(missing) = missing {
                    write!(f, ": the object {} is missing", missing.escape_debug())?;
                }
                write!(f, ". This push was not made. Run `{invoked} repair`.")
            }
            TransportError::NotInStore { name, expected } => write!(
                f,
                "{} is at {} on the remote, which is not here yet, so this push was not made. Run `{invoked} fetch` first.",
                name.as_str(),
                expected.as_str()
            ),
        }
    }
}
