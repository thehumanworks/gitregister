//! Reading the tree of a session.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionKey, SnapshotId};
use register_core::ledger::{Content, Leaf, Ledger, MODE_FILE};
use register_core::plan::{BlobId, Snapshot, Transcript};
use register_core::record::Manifest;
use register_core::session_tree::{Judged, SessionTree, SessionTreeError, SessionTreeProblem};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{self, FORMAT_PATH, SESSION_FORMAT, SessionPath};
use register_kernel::sha256::hex_digest;

use super::ledger::{NOT_READ, is_newer, readable};
use super::objects::{MAX_CONTENT, Object, TreeFile};
use super::refs::damaged;
use super::{Damage, ObjectKind, Store, StoreError};
use crate::Host;

/// The most bytes that are read of a session commit. The format fixes its text, and that is shorter.
const MAX_COMMIT_BYTES: u64 = 1024;

/// The most bytes that are read of the file `format` of a tree, to find out whether a newer version wrote it.
const MAX_FORMAT_BYTES: u64 = 1024;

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

    /// The blob of the transcript of a snapshot, or none when the store does not have it.
    pub fn transcript(&self, snapshot: &SnapshotId) -> Option<&Object> {
        self.transcripts.get(snapshot)
    }

    /// The same, unless its size is not the one that its manifest states, which is `bytes`, or more than this version can read.
    pub fn check_size(&self, snapshot: &SnapshotId, bytes: u64) -> Result<&Object, StoreError> {
        let Some(blob) = self.transcript(snapshot) else {
            return Err(damaged(&transcript_path(snapshot), None, Damage::Missing));
        };
        if blob.size != bytes {
            Err(self.refuse(snapshot, SessionTreeProblem::Size))
        } else if blob.size > MAX_CONTENT {
            Err(self.refuse(snapshot, SessionTreeProblem::TooLarge))
        } else {
            Ok(blob)
        }
    }

    fn refuse(&self, snapshot: &SnapshotId, what: SessionTreeProblem) -> StoreError {
        StoreError::Session {
            commit: self.commit.clone(),
            error: problem(&transcript_path(snapshot), what),
        }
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

/// What a session commit has of a snapshot, as far as it is seen without reading the snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotFiles {
    /// Both of its files, in a tree that this version reads.
    Here,
    /// Less than that, or the tree does not say of which format it is.
    Absent,
    /// A newer version of the program wrote the tree.
    Newer,
}

impl<H: Host> Store<'_, H> {
    /// Whether each snapshot is in the tree of its session commit, by the names and the kinds of its two files and by what
    /// the tree says of its format. These are two questions to Git for all of them, or one when none has a format, and
    /// nothing of what the snapshots hold is read.
    pub fn have_snapshots(
        &mut self,
        snapshots: &[(CommitId, SnapshotId)],
    ) -> Result<Vec<SnapshotFiles>, StoreError> {
        let of = |(commit, snapshot): &(CommitId, SnapshotId)| {
            let (commit, snapshot) = (commit.as_str(), snapshot.as_str());
            let file = |file| format!("{commit}:snapshots/{snapshot}/{file}");
            [
                format!("{commit}:{FORMAT_PATH}"),
                file("manifest"),
                file("transcript"),
            ]
        };
        let names: Vec<String> = snapshots.iter().flat_map(of).collect();
        let is_file = |found: &Option<Object>| {
            let object = found.as_ref();
            object.is_some_and(|object| object.kind == ObjectKind::Blob)
        };
        let found = self.measure(&names)?;
        // Nearly always all trees have the same one, which is asked for once.
        let formats = found.iter().step_by(3).flatten();
        let formats = formats
            .filter(|object| object.kind == ObjectKind::Blob && object.size <= MAX_FORMAT_BYTES);
        let formats: BTreeMap<&str, Object> = formats
            .map(|object| (object.id.as_str(), object.clone()))
            .collect();
        let wanted: Vec<Object> = formats.values().cloned().collect();
        let contents: BTreeMap<&str, Vec<u8>> = match wanted.is_empty() {
            true => BTreeMap::new(),
            false => formats.into_keys().zip(self.load(&wanted)?).collect(),
        };
        let of_tree = |files: &[Option<Object>]| {
            let format = files.first().and_then(Option::as_ref);
            match format.and_then(|format| contents.get(format.id.as_str())) {
                Some(format) if is_newer(format, SESSION_FORMAT) => SnapshotFiles::Newer,
                Some(format) if format == SESSION_FORMAT && files.iter().all(is_file) => {
                    SnapshotFiles::Here
                }
                _ => SnapshotFiles::Absent,
            }
        };
        Ok(found.chunks(3).map(of_tree).collect())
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
        self.read_session_at(session, &commit).map(Some)
    }

    /// The same for the session in this commit, whatever leads to it. No transcript is read.
    pub fn read_session_at(
        &mut self,
        session: &SessionKey,
        commit: &CommitId,
    ) -> Result<SessionManifests, StoreError> {
        let (object, top) = self.commit_and_tree(commit)?;
        let files = self.files_below(commit, &top, self.limits.session_files)?;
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

        build(session, commit, &top, &files, &contents, text, Sizes::Found)
    }

    /// The transcript of a snapshot, checked against its manifest, or none when the tree does not hold that snapshot. No
    /// other transcript is read.
    pub fn read_transcript(
        &mut self,
        manifests: &SessionManifests,
        snapshot: &SnapshotId,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let Some(manifest) = manifests.manifest(snapshot) else {
            return Ok(None);
        };
        let stated = manifest.body().transcript();
        let blob = manifests.check_size(snapshot, stated.bytes())?;
        if blob.size > self.limits.transcript_bytes {
            return Err(manifests.refuse(snapshot, SessionTreeProblem::TooLarge));
        }
        let content = self.load(std::slice::from_ref(blob))?.pop();
        let content = content.ok_or(damaged(&blob.id, None, Damage::Missing))?;
        if stated.sha256() != hex_digest(&content) {
            return Err(manifests.refuse(snapshot, SessionTreeProblem::Hash));
        }
        Ok(Some(content))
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
        self.check_transcript_sizes(&manifests)?;
        self.read_content(manifests, chosen).map(Some)
    }

    /// Refuses a session with a transcript that is larger than one may be. None is read.
    pub fn check_transcript_sizes(&self, manifests: &SessionManifests) -> Result<(), StoreError> {
        let limit = self.limits.transcript_bytes;
        let mut large = manifests.transcripts.iter();
        match large.find(|(_, blob)| blob.size > limit) {
            Some((id, _)) => Err(manifests.refuse(id, SessionTreeProblem::TooLarge)),
            None => Ok(()),
        }
    }

    /// Reads every transcript of a session and compares it with its manifest. That of the snapshot `chosen` is kept.
    pub fn read_content(
        &mut self,
        manifests: SessionManifests,
        chosen: Option<&SnapshotId>,
    ) -> Result<SessionContent, StoreError> {
        let mut transcript = None;
        // One at a time, because each can be large.
        for id in manifests.snapshots() {
            let content = self.read_transcript(&manifests, id)?;
            if chosen == Some(id) {
                transcript = content;
            }
        }
        Ok(SessionContent {
            manifests,
            transcript,
        })
    }
}

/// Which size of a transcript the reader of the tree is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sizes {
    /// That of the blob.
    Found,
    /// That which the manifest states, for a caller who compares the two itself.
    Stated,
}

/// The session in the tree `top`. `contents` are those of `format` and the manifests, and `text` is that of the commit,
/// unless it is too large to be right.
pub(super) fn build(
    session: &SessionKey,
    commit: &CommitId,
    top: &Object,
    files: &[TreeFile],
    contents: &BTreeMap<&str, Vec<u8>>,
    text: Option<Vec<u8>>,
    sizes: Sizes,
) -> Result<SessionManifests, StoreError> {
    let refuse = |error| {
        let commit = commit.clone();
        StoreError::Session { commit, error }
    };
    let mut paths = Vec::with_capacity(files.len());
    for file in files {
        let path = std::str::from_utf8(&file.path).map_err(|_| {
            let path = String::from_utf8_lossy(&file.path);
            refuse(problem(&path, SessionTreeProblem::Shape))
        })?;
        paths.push((path, file));
    }
    let stated = stated(contents);
    let leaves = paths.iter().map(|(path, file)| Leaf {
        path,
        mode: file.mode,
        content: match (contents.get(path), transcript_of(path)) {
            (Some(bytes), _) => Content::Bytes(bytes),
            (None, Some(snapshot)) => {
                let (bytes, sha256) = stated
                    .get(snapshot)
                    .map_or((u64::MAX, ""), |(bytes, sha256)| (*bytes, sha256.as_str()));
                Content::Measured {
                    bytes: match sizes {
                        Sizes::Found => file.size.unwrap_or(u64::MAX),
                        Sizes::Stated => bytes,
                    },
                    sha256,
                }
            }
            (None, None) => NOT_READ,
        },
    });
    let tree = SessionTree::read(session, leaves).map_err(refuse)?;
    // A commit that is too large to be right is refused only now: that a newer version wrote the session is said before
    // anything else.
    if text.is_none() || tree.commit(&top.id) != text {
        let commit = commit.clone();
        return Err(StoreError::SessionCommit { commit });
    }
    let transcripts = paths
        .iter()
        .filter_map(|(path, file)| Some((SnapshotId::new(transcript_of(path)?)?, blob_of(file)?)));
    Ok(SessionManifests {
        commit: commit.clone(),
        transcripts: transcripts.collect(),
        tree,
    })
}

fn transcript_path(snapshot: &SnapshotId) -> String {
    let snapshot = snapshot.as_str();
    names::session_path(SessionPath::Transcript { snapshot }).unwrap_or_default()
}

/// The snapshot ID in the path of a transcript.
fn transcript_of(path: &str) -> Option<&str> {
    match names::parse_session_path(path)? {
        SessionPath::Transcript { snapshot } => Some(snapshot),
        SessionPath::Manifest { .. } => None,
    }
}

/// The size and the SHA-256 that each valid manifest states for its transcript, by the snapshot ID in the path.
fn stated<'a>(contents: &BTreeMap<&'a str, Vec<u8>>) -> BTreeMap<&'a str, (u64, String)> {
    let stated = contents.iter().filter_map(|(path, bytes)| {
        let Some(SessionPath::Manifest { snapshot }) = names::parse_session_path(path) else {
            return None;
        };
        let manifest = Manifest::parse(bytes).ok()?;
        let stated = manifest.body().transcript();
        Some((snapshot, (stated.bytes(), stated.sha256().to_string())))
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

pub(super) fn problem(path: &str, problem: SessionTreeProblem) -> SessionTreeError {
    let path = path.to_string();
    SessionTreeError { path, problem }
}
