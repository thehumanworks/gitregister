//! Reading the tree of a session.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::plan::{BlobId, Snapshot, Transcript};
use register_core::record::Manifest;
use register_core::session_tree::{Judged, SessionTree, SessionTreeError, SessionTreeProblem};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{self, SessionPath};
use register_kernel::sha256::hex_digest;

use super::ledger::{NOT_READ, readable};
use super::objects::{Object, TreeFile};
use super::refs::damaged;
use super::{Damage, ObjectKind, Store, StoreError};
use crate::Host;

/// The most bytes that are read of a session commit. The format fixes its text, and that is shorter.
const MAX_COMMIT_BYTES: u64 = 1024;

/// What a session holds by its manifests. The transcripts were not read: each is a file of the size that its manifest
/// states, and whether it has the stated SHA-256 is not known.
#[derive(Clone)]
pub struct SessionManifests {
    commit: CommitId,
    tree: SessionTree,
    transcripts: BTreeMap<SnapshotId, Object>,
}

impl SessionManifests {
    /// The commit that all of this was read from.
    pub fn commit(&self) -> &CommitId {
        &self.commit
    }

    /// The snapshot IDs in the tree, sorted.
    pub fn snapshots(&self) -> Vec<&SnapshotId> {
        self.tree.snapshots()
    }

    /// The manifest of a snapshot that the tree holds.
    pub fn manifest(&self, snapshot: &SnapshotId) -> Option<&Manifest> {
        self.tree.manifest(snapshot)
    }

    /// What a reader does with each snapshot, given the ledger.
    pub fn judge(&self, ledger: &Ledger) -> Judged {
        self.tree.judge(ledger)
    }

    /// The snapshot as a plan takes it to keep it in the session.
    pub fn kept(&self, snapshot: &SnapshotId) -> Option<Snapshot<'static>> {
        let blob = BlobId::new(&self.transcripts.get(snapshot)?.id)?;
        Some(Snapshot {
            manifest: self.manifest(snapshot)?.clone(),
            transcript: Transcript::Kept(blob),
        })
    }
}

/// What a session holds. Every transcript was read and is the one that its manifest describes.
#[derive(Clone)]
pub struct SessionContent {
    manifests: SessionManifests,
    transcript: Option<Vec<u8>>,
}

impl SessionContent {
    /// The commit that all of this was read from.
    pub fn commit(&self) -> &CommitId {
        self.manifests.commit()
    }

    /// The snapshots.
    pub fn tree(&self) -> &SessionTree {
        &self.manifests.tree
    }

    /// The snapshot as a plan takes it to keep it in the session.
    pub fn kept(&self, snapshot: &SnapshotId) -> Option<Snapshot<'static>> {
        self.manifests.kept(snapshot)
    }

    /// The transcript that was asked for, or none when the tree does not hold that snapshot.
    pub fn transcript(&self) -> Option<&[u8]> {
        self.transcript.as_deref()
    }
}

impl<H: Host> Store<'_, H> {
    /// Whether each snapshot is in the tree of its session commit, by the names and the kinds of its two files. It is one
    /// question to Git for all of them, and nothing of what they hold is read.
    pub fn have_snapshots(
        &mut self,
        snapshots: &[(CommitId, SnapshotId)],
    ) -> Result<Vec<bool>, StoreError> {
        let of = |(commit, snapshot): &(CommitId, SnapshotId)| {
            let (commit, snapshot) = (commit.as_str(), snapshot.as_str());
            ["manifest", "transcript"].map(|file| format!("{commit}:snapshots/{snapshot}/{file}"))
        };
        let names: Vec<String> = snapshots.iter().flat_map(of).collect();
        let is_file = |found: &Option<Object>| {
            let object = found.as_ref();
            object.is_some_and(|object| object.kind == ObjectKind::Blob)
        };
        let found = self.measure(&names)?;
        let pairs = found.chunks(2);
        Ok(pairs.map(|files| files.iter().all(is_file)).collect())
    }

    /// The manifests of a session, or none when the session has no ref. No transcript is read.
    pub fn read_session(
        &mut self,
        session: &SessionKey,
    ) -> Result<Option<SessionManifests>, StoreError> {
        let id = session.id().as_str();
        let Some(name) = names::session_ref(id) else {
            return Ok(None);
        };
        let Some(commit) = self.resolve(&name)? else {
            return Ok(None);
        };
        let (object, top) = self.commit_and_tree(&commit)?;
        let files = self.files_below(&commit, &top, self.limits.session_files)?;
        let refuse = |error| {
            let commit = commit.clone();
            StoreError::Session { commit, error }
        };

        let mut paths = Vec::with_capacity(files.len());
        let mut wanted = Vec::new();
        for file in &files {
            let path = std::str::from_utf8(&file.path).map_err(|_| {
                let path = String::from_utf8_lossy(&file.path);
                refuse(problem(&path, SessionTreeProblem::Shape))
            })?;
            let is_transcript = transcript_of(path).is_some();
            let limit = if is_transcript {
                0
            } else {
                MAX_CANONICAL_BYTES as u64
            };
            let blob = readable(path, file, limit)?.filter(|_| !is_transcript);
            paths.push((path, file, blob.is_some()));
            wanted.extend(blob);
        }
        // A commit that is too large to be right is not read, and refused below, after the tree: that a newer version
        // wrote the session is said before anything else.
        let is_read = object.size <= MAX_COMMIT_BYTES;
        wanted.extend(is_read.then(|| object.clone()));
        let mut contents = self.load(&wanted)?;
        let text = if is_read { contents.pop() } else { None };
        let mut contents = contents.into_iter();
        let contents: BTreeMap<&str, Vec<u8>> = paths
            .iter()
            .filter(|(_, _, is_read)| *is_read)
            .filter_map(|(path, ..)| Some((*path, contents.next()?)))
            .collect();

        let stated = stated_hashes(&contents);
        let leaves = paths.iter().map(|(path, file, _)| Leaf {
            path,
            mode: file.mode,
            content: match (contents.get(path), transcript_of(path)) {
                (Some(bytes), _) => Content::Bytes(bytes),
                (None, Some(snapshot)) => Content::Measured {
                    bytes: file.size.unwrap_or(u64::MAX),
                    sha256: stated.get(snapshot).map_or("", String::as_str),
                },
                (None, None) => NOT_READ,
            },
        });
        let tree = SessionTree::read(session, leaves).map_err(refuse)?;
        if text.is_none() || tree.commit(&top.id) != text {
            return Err(StoreError::SessionCommit { commit });
        }
        let transcripts = paths.iter().filter_map(|(path, file, _)| {
            Some((SnapshotId::new(transcript_of(path)?)?, blob_of(file)?))
        });
        let transcripts = transcripts.collect();
        Ok(Some(SessionManifests {
            commit,
            tree,
            transcripts,
        }))
    }

    /// The whole session, with the transcript of the snapshot `chosen`, or none when the session has no ref. Every
    /// transcript is read and compared with its manifest.
    pub fn read_session_content(
        &mut self,
        session: &SessionKey,
        chosen: Option<&SnapshotId>,
    ) -> Result<Option<SessionContent>, StoreError> {
        let Some(manifests) = self.read_session(session)? else {
            return Ok(None);
        };
        let refuse = |snapshot: &SnapshotId, what| {
            let snapshot = snapshot.as_str();
            let path = names::session_path(SessionPath::Transcript { snapshot });
            StoreError::Session {
                commit: manifests.commit.clone(),
                error: problem(&path.unwrap_or_default(), what),
            }
        };
        let limit = self.limits.transcript_bytes;
        let mut large = manifests.transcripts.iter();
        if let Some((id, _)) = large.find(|(_, blob)| blob.size > limit) {
            return Err(refuse(id, SessionTreeProblem::TooLarge));
        }
        let mut transcript = None;
        // One at a time, because each can be large.
        for (id, blob) in &manifests.transcripts {
            let content = self.load(std::slice::from_ref(blob))?.pop();
            let content = content.ok_or(damaged(&blob.id, None, Damage::Missing))?;
            let stated = manifests.manifest(id).map(|one| one.body().transcript());
            if stated.is_none_or(|stated| stated.sha256() != hex_digest(&content)) {
                return Err(refuse(id, SessionTreeProblem::Hash));
            }
            if chosen == Some(id) {
                transcript = Some(content);
            }
        }
        Ok(Some(SessionContent {
            manifests,
            transcript,
        }))
    }
}

/// The snapshot ID in the path of a transcript.
fn transcript_of(path: &str) -> Option<&str> {
    match names::parse_session_path(path)? {
        SessionPath::Transcript { snapshot } => Some(snapshot),
        SessionPath::Manifest { .. } => None,
    }
}

/// The SHA-256 that each valid manifest states for its transcript, by the snapshot ID in the path.
fn stated_hashes<'a>(contents: &BTreeMap<&'a str, Vec<u8>>) -> BTreeMap<&'a str, String> {
    let stated = contents.iter().filter_map(|(path, bytes)| {
        let Some(SessionPath::Manifest { snapshot }) = names::parse_session_path(path) else {
            return None;
        };
        let manifest = Manifest::parse(bytes).ok()?;
        let sha256 = manifest.body().transcript().sha256().to_string();
        Some((snapshot, sha256))
    });
    stated.collect()
}

fn blob_of(file: &TreeFile) -> Option<Object> {
    let size = file.size.filter(|_| file.mode == MODE_FILE)?;
    Some(Object {
        id: file.id.clone(),
        kind: ObjectKind::Blob,
        size,
    })
}

fn problem(path: &str, problem: SessionTreeProblem) -> SessionTreeError {
    let path = path.to_string();
    SessionTreeError { path, problem }
}
