//! What to write to the store, as a value (ARCHITECTURE section 5.1): records to add to the ledger, and session refs
//! to replace or delete. The shell brings it to Git in two steps, one stream for `git fast-import` and one
//! transaction for `git update-ref --stdin`, and both texts are made here.
//!
//! A plan cannot say that something in the ledger goes away or changes, and new transcript bytes get into one
//! only as `&Redacted`, by itself or in a `Hashed`.

mod draft;
mod refs;
mod stream;

pub use draft::Draft;
pub(crate) use draft::PUBLISH;
pub use refs::{Decision, Moves, Refs, Run, TempRef, delete_temporary};
pub(crate) use stream::WRITER;
pub use stream::{Import, Written};

use std::collections::BTreeMap;
use std::fmt;

use register_kernel::names::{self, FORMAT_PATH, SESSION_FORMAT, SessionPath};
use register_kernel::redact::Redacted;

use crate::event::RemoteName;
use crate::hashed::Hashed;
use crate::ids::{CommitId, SessionId, SessionKey, Time};
use crate::ledger::{Content, Leaf, Ledger, MODE_FILE};
use crate::record::{Manifest, Record};
use crate::session_tree::{MAX_SNAPSHOTS, SessionTree, SessionTreeError};

/// Why records are added: the message of the ledger commit (FORMATS section 3, "The commit").
///
/// A merge has its own word, which follows from its second parent. `publish` is not here, because that commit is
/// made for a remote and never for the ledger of the store ([`Draft`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Word {
    /// A drain, a `link`, an `unlink` or an import.
    Records,
    /// The tombstone of a whole session.
    Purge,
    /// The tombstone of a snapshot.
    Scrub,
}

impl Word {
    /// The word in the message.
    pub fn as_str(self) -> &'static str {
        match self {
            Word::Records => "records",
            Word::Purge => "purge",
            Word::Scrub => "scrub",
        }
    }
}

/// The object ID of a blob that the store has already.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlobId(String);

impl BlobId {
    /// The ID that `text` is, if it is 40 or 64 lowercase hex digits.
    pub fn new(text: &str) -> Option<Self> {
        // Git names all objects alike.
        names::is_commit_id(text).then(|| BlobId(text.to_string()))
    }

    /// The hex digits.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where the transcript of a snapshot comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Transcript<'a> {
    /// New content.
    New(&'a Redacted),
    /// New content that was hashed when it was prepared. It is not hashed again.
    Hashed(&'a Hashed),
    /// The blob that the session's tree in the store has for this snapshot. It is not read or written again.
    Kept(BlobId),
}

/// A snapshot that a session is to hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot<'a> {
    /// What it is.
    pub manifest: Manifest,
    /// Its transcript.
    pub transcript: Transcript<'a>,
}

/// What is written to the store in one go. It has no `Debug`, because it holds texts of the user.
#[derive(Clone)]
pub struct StorePlan<'a> {
    /// The ledger that the plan was computed from, or none when there was no ledger.
    base: Option<CommitId>,
    at: Time,
    addition: Addition<'a>,
    remote: Option<RemoteChange>,
    /// What happens to the refs that keep the sessions of remotes, by the name of the ref.
    remote_sessions: BTreeMap<String, RemoteChange>,
    sessions: BTreeMap<SessionId, SessionChange<'a>>,
}

/// What the ledger gets.
#[derive(Clone)]
enum Addition<'a> {
    Records {
        /// The message of the commit.
        word: &'static str,
        records: Ledger,
        /// The second parent of a commit that joins two histories. With one there is a commit also without a new record.
        joined: Option<CommitId>,
    },
    Merge {
        parent: CommitId,
        theirs: &'a Ledger,
    },
}

/// What happens to a ref that keeps the ledger or a session of a remote.
#[derive(Clone)]
struct RemoteChange {
    /// The name of the ref.
    name: String,
    /// The commit that the change was computed from.
    old: Option<CommitId>,
    /// The commit that takes its place, or none when the ref is deleted.
    new: Option<CommitId>,
}

/// What happens to the ref of a session.
#[derive(Clone)]
struct SessionChange<'a> {
    /// The name of the ref.
    name: String,
    /// The commit that the change was computed from.
    old: Option<CommitId>,
    /// The commit that takes its place, or none when the ref is deleted.
    new: Option<SessionCommit<'a>>,
}

/// A session commit, all but the ID of its tree.
#[derive(Clone)]
struct SessionCommit<'a> {
    /// The lines `author` and `committer`.
    people: String,
    message: String,
    files: Vec<(String, File<'a>)>,
}

/// The content of a file.
#[derive(Clone)]
enum File<'a> {
    /// Text of the formats, which holds no transcript.
    Own(Vec<u8>),
    Transcript(Transcript<'a>),
}

impl<'a> StorePlan<'a> {
    /// A plan that adds `records`, if any, to the ledger `base` with a commit at `at`.
    pub fn records(
        base: Option<CommitId>,
        at: Time,
        word: Word,
        records: impl IntoIterator<Item = Record>,
    ) -> StorePlan<'a> {
        StorePlan::adding(base, at, word.as_str(), records)
    }

    fn adding(
        base: Option<CommitId>,
        at: Time,
        word: &'static str,
        records: impl IntoIterator<Item = Record>,
    ) -> StorePlan<'a> {
        let mut ledger = Ledger::new();
        for record in records {
            ledger.insert(record);
        }
        StorePlan::with_ledger(base, None, at, word, ledger)
    }

    /// A plan that adds the records of a ledger to the ledger `base` with a commit at `at`, which also has `joined` as a parent
    /// when there is one.
    fn with_ledger(
        base: Option<CommitId>,
        joined: Option<CommitId>,
        at: Time,
        word: &'static str,
        records: Ledger,
    ) -> StorePlan<'a> {
        StorePlan {
            base,
            at,
            addition: Addition::Records {
                word,
                records,
                joined,
            },
            remote: None,
            remote_sessions: BTreeMap::new(),
            sessions: BTreeMap::new(),
        }
    }

    /// A plan that adds the records of the ledger commit `parent`, which are `theirs`, to the ledger `base` with a
    /// commit at `at` that has both as parents. Where there is no ledger yet, `parent` becomes the ledger.
    pub fn merge(
        base: Option<CommitId>,
        at: Time,
        parent: CommitId,
        theirs: &'a Ledger,
    ) -> StorePlan<'a> {
        StorePlan {
            base,
            at,
            addition: Addition::Merge { parent, theirs },
            remote: None,
            remote_sessions: BTreeMap::new(),
            sessions: BTreeMap::new(),
        }
    }

    /// Adds that the store keeps `new` as the ledger of `remote`, where it had `old`. Without `new` it keeps none.
    pub fn keep_remote_ledger(
        &mut self,
        remote: &RemoteName,
        old: Option<CommitId>,
        new: Option<CommitId>,
    ) -> Result<(), PlanError> {
        let name = names::remote_ledger_ref(remote.as_str()).ok_or(PlanError::NoName)?;
        self.remote = Some(RemoteChange { name, old, new });
        Ok(())
    }

    /// Adds that the store keeps `new` as the ref of `session` on `remote`, where it had `old`. Without `new` it keeps
    /// none.
    pub fn keep_remote_session(
        &mut self,
        remote: &RemoteName,
        session: &SessionId,
        old: Option<CommitId>,
        new: Option<CommitId>,
    ) -> Result<(), PlanError> {
        let name = names::remote_session_ref(remote.as_str(), session.as_str());
        let name = name.ok_or(PlanError::NoName)?;
        if self.remote_sessions.contains_key(&name) {
            return Err(PlanError::SessionTwice);
        }
        let change = RemoteChange {
            name: name.clone(),
            old,
            new,
        };
        self.remote_sessions.insert(name, change);
        Ok(())
    }

    /// Adds that `session`, whose ref was at `old`, holds exactly `snapshots`. The error is that they are not a valid
    /// session tree: for example, a new transcript is not the one that its manifest describes, or there are more of them
    /// than a tree holds.
    pub fn replace_session(
        &mut self,
        session: &SessionKey,
        old: Option<CommitId>,
        snapshots: Vec<Snapshot<'a>>,
    ) -> Result<(), PlanError> {
        if snapshots.len() > MAX_SNAPSHOTS {
            return Err(PlanError::TooManySnapshots);
        }
        let new = Some(session_commit(session, snapshots)?);
        self.change_session(session, old, new)
    }

    /// Adds that the ref of `session`, which was at `old`, is deleted.
    pub fn delete_session(&mut self, session: &SessionKey, old: CommitId) -> Result<(), PlanError> {
        self.change_session(session, Some(old), None)
    }

    fn change_session(
        &mut self,
        session: &SessionKey,
        old: Option<CommitId>,
        new: Option<SessionCommit<'a>>,
    ) -> Result<(), PlanError> {
        let id = session.id();
        if self.sessions.contains_key(id) {
            return Err(PlanError::SessionTwice);
        }
        let name = names::session_ref(id.as_str()).ok_or(PlanError::NoName)?;
        self.sessions
            .insert(id.clone(), SessionChange { name, old, new });
        Ok(())
    }

    /// The ledger that the plan was computed from.
    pub fn base(&self) -> Option<&CommitId> {
        self.base.as_ref()
    }

    /// The second parent of the ledger commit, when the plan is a merge.
    pub fn merged(&self) -> Option<&CommitId> {
        match &self.addition {
            Addition::Records { .. } => None,
            Addition::Merge { parent, .. } => Some(parent),
        }
    }

    /// The second parent of the ledger commit, whether that merges a ledger or joins a history.
    fn second_parent(&self) -> Option<&CommitId> {
        match &self.addition {
            Addition::Records { joined, .. } => joined.as_ref(),
            Addition::Merge { parent, .. } => Some(parent),
        }
    }

    /// The records that the ledger must have afterwards, with their paths, sorted by path.
    pub fn files(&self) -> impl Iterator<Item = (&str, &[u8])> {
        let ledger = match &self.addition {
            Addition::Records { records, .. } => records,
            Addition::Merge { theirs, .. } => theirs,
        };
        ledger.files().filter(|(path, _)| *path != FORMAT_PATH)
    }

    /// The ref for the ledger of a remote, when the plan is about one.
    pub fn remote_ref(&self) -> Option<&str> {
        self.remote.as_ref().map(|remote| remote.name.as_str())
    }

    /// The refs for the sessions of remotes that the plan is about, sorted.
    pub fn remote_session_refs(&self) -> impl Iterator<Item = &str> {
        self.remote_sessions.keys().map(String::as_str)
    }

    /// The refs of the sessions that the plan changes, by session ID.
    pub fn session_refs(&self) -> impl Iterator<Item = (&SessionId, &str)> {
        let changes = self.sessions.iter();
        changes.map(|(id, change)| (id, change.name.as_str()))
    }

    /// True when there is nothing to write.
    pub fn is_empty(&self) -> bool {
        self.remote.is_none()
            && self.remote_sessions.is_empty()
            && self.sessions.is_empty()
            && self.files().next().is_none()
    }

    /// The word in the message of the ledger commit.
    fn word(&self) -> &'static str {
        match &self.addition {
            Addition::Records { word, .. } => word,
            Addition::Merge { .. } => "merge",
        }
    }
}

/// The commit of the snapshots, if they are a valid tree of `session`.
fn session_commit<'a>(
    session: &SessionKey,
    snapshots: Vec<Snapshot<'a>>,
) -> Result<SessionCommit<'a>, PlanError> {
    let mut files = vec![(FORMAT_PATH.to_string(), File::Own(SESSION_FORMAT.to_vec()))];
    let mut leaves = Vec::new();
    for one in &snapshots {
        let snapshot = one.manifest.snapshot_id().as_str();
        let path = |path| names::session_path(path).ok_or(PlanError::NoName);
        let stated = one.manifest.body().transcript();
        let content = match &one.transcript {
            Transcript::New(redacted) => Content::Bytes(redacted.as_bytes()),
            Transcript::Hashed(hashed) => Content::Measured {
                bytes: u64::try_from(hashed.as_bytes().len()).unwrap_or(u64::MAX),
                sha256: hashed.sha256(),
            },
            Transcript::Kept(_) => Content::Measured {
                bytes: stated.bytes(),
                sha256: stated.sha256(),
            },
        };
        leaves.push((
            path(SessionPath::Manifest { snapshot })?,
            Content::Bytes(one.manifest.encode()),
        ));
        leaves.push((path(SessionPath::Transcript { snapshot })?, content));
    }
    let format = (FORMAT_PATH, Content::Bytes(SESSION_FORMAT));
    let borrowed = leaves.iter().map(|(path, content)| (&**path, *content));
    let tree = SessionTree::read(
        session,
        borrowed.chain([format]).map(|(path, content)| Leaf {
            path,
            mode: MODE_FILE,
            content,
        }),
    )
    .map_err(PlanError::Session)?;
    let (people, message) = commit_text(&tree).ok_or(PlanError::NoSnapshot)?;

    let paths = leaves.into_iter().map(|(path, _)| path);
    let contents = snapshots.iter().flat_map(|one| {
        [
            File::Own(one.manifest.encode().to_vec()),
            File::Transcript(one.transcript.clone()),
        ]
    });
    files.extend(paths.zip(contents));
    Ok(SessionCommit {
        people,
        message,
        files,
    })
}

/// The lines `author` and `committer`, and the message, of the commit of a session tree. They come from the bytes
/// that the format fixes, so that this module does not say a second time what they are.
fn commit_text(tree: &SessionTree) -> Option<(String, String)> {
    const ANY_TREE: &str = "0000000000000000000000000000000000000000";
    let bytes = tree.commit(ANY_TREE)?;
    let (_, rest) = std::str::from_utf8(&bytes).ok()?.split_once('\n')?;
    let (people, message) = rest.split_once("\n\n")?;
    Some((people.to_string(), message.to_string()))
}

/// Why a change of a session cannot be planned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    /// The snapshots are not a valid tree of the session.
    Session(SessionTreeError),
    /// There is no snapshot to hold. Such a session has no commit, and its ref is deleted.
    NoSnapshot,
    /// There are more snapshots than a session tree holds.
    TooManySnapshots,
    /// The plan changes this session already.
    SessionTwice,
    /// An ID has no name in the store. It cannot happen, because the types hold only valid IDs.
    NoName,
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlanError::Session(error) => write!(f, "the session cannot be written: {error}"),
            PlanError::NoSnapshot => write!(
                f,
                "a session without snapshots cannot be written; its ref has to be deleted"
            ),
            PlanError::TooManySnapshots => write!(
                f,
                "a session holds at most {MAX_SNAPSHOTS} snapshots; remove those that are not wanted with `git register scrub`"
            ),
            PlanError::SessionTwice => {
                write!(f, "one plan cannot change a session twice")
            }
            PlanError::NoName => {
                write!(f, "an ID has no name; please report this as a bug")
            }
        }
    }
}

impl std::error::Error for PlanError {}
