//! What a list of sessions shows of each: the manifest of one snapshot, and whether its transcript is here. A list has many
//! sessions, so all of them are asked for together. No transcript is read.

use std::collections::{BTreeMap, BTreeSet};

use register_core::ids::{CommitId, SessionId, SessionKey, SnapshotId};
use register_core::ledger::{Content, Leaf, MODE_FILE};
use register_core::record::{Body, Manifest, Parsed, parse};
use register_core::session_tree::{SessionTree, SessionTreeProblem};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{FORMAT_PATH, SessionPath, session_path, session_ref};

use super::objects::{LS_TREE, Object, TreeFile, read_file, unexpected};
use super::{ObjectKind, Store, StoreError};
use crate::Host;

/// The most commits whose records one command lists. So many paths fit into the arguments of a program everywhere.
const COMMITS: usize = 1_000;

/// What the store has of one snapshot.
#[derive(Debug, Clone)]
pub enum HeldSnapshot {
    /// The manifest, and a transcript of the size that it states. The transcript was not read.
    Here(Box<Manifest>),
    /// The snapshot is not in this clone.
    NotHere,
    /// A newer version wrote the session tree, and this version cannot read it.
    Newer,
    /// What is there is not a snapshot of the session.
    Damaged,
}

impl<H: Host> Store<'_, H> {
    /// What the store has of each of these snapshots, where the ref of its session points now.
    pub fn held(
        &mut self,
        snapshots: &[(&SessionKey, &SnapshotId)],
    ) -> Result<Vec<HeldSnapshot>, StoreError> {
        // Git follows the ref of each session by itself, and a session without one has no path in it.
        let places = snapshots.iter().map(|(session, snapshot)| {
            let name = session_ref(session.id().as_str()).unwrap_or_default();
            (*session, *snapshot, name)
        });
        self.held_in(&places.collect::<Vec<_>>())
    }

    /// The same, where each of these commits is that of its session, whatever leads to it.
    pub fn held_at(
        &mut self,
        snapshots: &[(&SessionKey, &SnapshotId, &CommitId)],
    ) -> Result<Vec<HeldSnapshot>, StoreError> {
        let places = snapshots.iter();
        let places = places.map(|(session, snapshot, commit)| {
            let name = commit.as_str().to_string();
            (*session, *snapshot, name)
        });
        self.held_in(&places.collect::<Vec<_>>())
    }

    fn held_in(
        &mut self,
        snapshots: &[(&SessionKey, &SnapshotId, String)],
    ) -> Result<Vec<HeldSnapshot>, StoreError> {
        let of = |(_, snapshot, name): &(&SessionKey, &SnapshotId, String)| {
            paths(snapshot).map(|path| format!("{name}:{path}"))
        };
        let names: Vec<String> = snapshots.iter().flat_map(of).collect();
        let objects = self.measure(&names)?;
        let (files, _) = objects.as_chunks::<3>();
        // The third of each is the transcript.
        let small = files
            .iter()
            .flat_map(|[format, manifest, _]| [format, manifest]);
        let loaded = self.load_records(small.flatten())?;
        let held = snapshots.iter().zip(files);
        let held =
            held.map(|((session, snapshot, _), files)| judge(session, snapshot, files, &loaded));
        Ok(held.collect())
    }

    /// The sessions that the links and voids of these commits name, in the ledger at `head`. It judges nothing: it only
    /// tells what to ask the ledger for together with the commits.
    pub fn sessions_named_by(
        &mut self,
        head: &CommitId,
        commits: &[CommitId],
    ) -> Result<BTreeSet<SessionId>, StoreError> {
        let mut blobs = Vec::new();
        for commits in commits.chunks(COMMITS) {
            let directories = commits.iter().map(CommitId::as_str).flat_map(|id| {
                let fan_out = id.get(..2).unwrap_or_default();
                ["links", "voids"].map(|class| format!("{class}/{fan_out}/{id}/"))
            });
            let directories: Vec<String> = directories.collect();
            let mut args = vec![LS_TREE, "-l", "-z", head.as_str()];
            args.extend(directories.iter().map(String::as_str));
            let printed = self.ask(LS_TREE, &args, b"")?;
            for line in printed
                .split(|byte| *byte == 0)
                .filter(|line| !line.is_empty())
            {
                blobs.extend(blob(read_file(line).ok_or(unexpected(LS_TREE))?));
            }
        }
        let loaded = self.load_records(blobs.iter())?;
        let session = |bytes: &Vec<u8>| match parse(bytes).ok()? {
            Parsed::Known(record) => match record.body() {
                Body::Link(link) => Some(link.session().id().clone()),
                Body::Void(void) => Some(void.session().id().clone()),
                Body::Session(_) | Body::Tombstone(_) => None,
            },
            Parsed::Unknown { .. } => None,
        };
        Ok(loaded.values().filter_map(session).collect())
    }

    /// The content, by object ID, of those of these objects that can be a record or a manifest. The others are left out.
    fn load_records<'o>(
        &mut self,
        objects: impl Iterator<Item = &'o Object>,
    ) -> Result<BTreeMap<String, Vec<u8>>, StoreError> {
        let is_small = |object: &&Object| {
            object.kind == ObjectKind::Blob && object.size <= MAX_CANONICAL_BYTES as u64
        };
        // Two sessions can have one blob, such as the file `format`.
        let objects = objects.filter(is_small);
        let objects: BTreeMap<&str, &Object> =
            objects.map(|object| (object.id.as_str(), object)).collect();
        let objects: Vec<Object> = objects.into_values().cloned().collect();
        let contents = self.load(&objects)?;
        let ids = objects.into_iter().map(|object| object.id);
        Ok(ids.zip(contents).collect())
    }
}

/// The blob of a file in a listing, or none for what is no blob.
fn blob(file: TreeFile) -> Option<Object> {
    Some(Object {
        id: file.id,
        kind: ObjectKind::Blob,
        size: file.size?,
    })
}

/// Where the format of a session tree and the two files of a snapshot are.
fn paths(snapshot: &SnapshotId) -> [String; 3] {
    let snapshot = snapshot.as_str();
    [
        FORMAT_PATH.to_string(),
        session_path(SessionPath::Manifest { snapshot }).unwrap_or_default(),
        session_path(SessionPath::Transcript { snapshot }).unwrap_or_default(),
    ]
}

/// What the files of one snapshot are worth. The rules for a session tree decide, on a tree that has these files alone.
fn judge(
    session: &SessionKey,
    snapshot: &SnapshotId,
    files: &[Option<Object>; 3],
    loaded: &BTreeMap<String, Vec<u8>>,
) -> HeldSnapshot {
    let paths = paths(snapshot);
    let [format, manifest, transcript] = files;
    if format.is_none() && manifest.is_none() && transcript.is_none() {
        // The session has no ref here.
        return HeldSnapshot::NotHere;
    }
    let bytes = |object: &Object| loaded.get(&object.id).map(Vec::as_slice);
    let stated = manifest.as_ref().and_then(bytes);
    let stated = stated.and_then(|bytes| Manifest::parse(bytes).ok());
    let stated = stated.as_ref().map(|one| one.body().transcript().sha256());
    let leaves = paths.iter().zip(files).filter_map(|(path, object)| {
        let object = object.as_ref()?;
        let content = match bytes(object) {
            Some(bytes) => Content::Bytes(bytes),
            None => Content::Measured {
                // Only a blob is a file.
                bytes: match object.kind {
                    ObjectKind::Blob => object.size,
                    _ => u64::MAX,
                },
                sha256: stated.unwrap_or_default(),
            },
        };
        Some(Leaf {
            path,
            mode: MODE_FILE,
            content,
        })
    });
    match SessionTree::read(session, leaves) {
        Err(error) if error.problem == SessionTreeProblem::Newer => HeldSnapshot::Newer,
        Err(_) => HeldSnapshot::Damaged,
        Ok(tree) => match (tree.manifest(snapshot), transcript) {
            (Some(manifest), Some(_)) => HeldSnapshot::Here(Box::new(manifest.clone())),
            (Some(_), None) => HeldSnapshot::Damaged,
            (None, _) => HeldSnapshot::NotHere,
        },
    }
}
