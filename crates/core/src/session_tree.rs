//! The tree of a session ref as a value (FORMATS section 4): what it holds, which of its snapshots a reader uses
//! under a ledger, what a merge keeps, and the commit that holds the tree.

use std::collections::BTreeMap;
use std::fmt;

use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{self, FORMAT_PATH, SESSION_FORMAT, SessionPath};
use register_kernel::sha256::hex_digest;

use crate::ids::{SessionKey, SnapshotId, Time};
use crate::ledger::{Content, Leaf, Ledger, MODE_FILE};
use crate::record::{Manifest, RecordError};

/// The start of the file `format`, before the version.
const FORMAT_NAME: &[u8] = b"gitregister-session ";

/// The most snapshots that a session tree holds (FORMATS section 4).
pub const MAX_SNAPSHOTS: usize = 511;

/// The snapshots of one session in a valid tree. Each manifest describes the transcript beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTree {
    session: SessionKey,
    snapshots: BTreeMap<SnapshotId, Manifest>,
}

/// Why a tree is not one of the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTreeError {
    /// The first offending path in path order. It can be any text that the tree has as a path.
    pub path: String,
    /// What is wrong there.
    pub problem: SessionTreeProblem,
}

/// What is wrong with a file of a session tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionTreeProblem {
    /// The file `format` is missing.
    NoFormat,
    /// The file `format` is not that of a session tree.
    BadFormat,
    /// A newer version wrote this, so this version cannot judge the tree and must leave the ref as it is. It is
    /// reported in preference to every other problem.
    Newer,
    /// The entry is not a regular file without the executable bit.
    Mode,
    /// The path is not one that a session tree can have.
    Shape,
    /// The blob is larger than a manifest or `format` can be, or the host did not load it.
    TooLarge,
    /// The blob is not a valid manifest.
    Manifest(RecordError),
    /// The manifest does not hash to the name of its directory.
    NotItsId,
    /// The manifest is of another session.
    OtherSession,
    /// The transcript has no manifest.
    NoManifest,
    /// The manifest has no transcript.
    NoTranscript,
    /// The transcript does not have the size that the manifest states.
    Size,
    /// The transcript does not have the SHA-256 that the manifest states.
    Hash,
    /// The tree has the path more than once.
    Repeated,
    /// The snapshot is the first beyond [`MAX_SNAPSHOTS`].
    TooManySnapshots,
}

impl fmt::Display for SessionTreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The path comes from a tree that anybody may have written.
        let path = self.path.escape_debug();
        let text = match &self.problem {
            SessionTreeProblem::Newer => {
                return write!(
                    f,
                    "a newer gitregister wrote this session: {path}; update gitregister to read it"
                );
            }
            SessionTreeProblem::Manifest(error) => {
                return write!(f, "not a valid session tree: {path}: {error}");
            }
            SessionTreeProblem::NoFormat => "this file is missing",
            SessionTreeProblem::BadFormat => "this is not the format of a session tree",
            SessionTreeProblem::Mode => "this is not a regular file with mode 100644",
            SessionTreeProblem::Shape => "a session tree has no file at such a path",
            SessionTreeProblem::TooLarge => "larger than this file can be",
            SessionTreeProblem::NotItsId => "the manifest belongs to another snapshot ID",
            SessionTreeProblem::OtherSession => "the manifest is of another session",
            SessionTreeProblem::NoManifest => "the manifest of this transcript is missing",
            SessionTreeProblem::NoTranscript => "the transcript of this snapshot is missing",
            SessionTreeProblem::Size => "the transcript has another size than its manifest says",
            SessionTreeProblem::Hash => "the transcript has another hash than its manifest says",
            SessionTreeProblem::Repeated => "the tree has this path more than once",
            SessionTreeProblem::TooManySnapshots => {
                return write!(
                    f,
                    "not a valid session tree: {path}: a session tree holds at most {MAX_SNAPSHOTS} snapshots"
                );
            }
        };
        write!(f, "not a valid session tree: {path}: {text}")
    }
}

impl std::error::Error for SessionTreeError {}

/// What a reader does with the snapshots of a tree. Each list is sorted.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Judged {
    /// Current, and the ledger has the entry that describes the manifest.
    pub used: Vec<SnapshotId>,
    /// Current, but every entry that the ledger has says something else than the manifest.
    pub mismatched: Vec<SnapshotId>,
    /// Replaced, scrubbed, purged with the session, or without an entry.
    pub ignored: Vec<SnapshotId>,
}

impl SessionTree {
    /// The snapshots that a Git tree holds, if it is a valid tree of `session`. Otherwise what a newer version
    /// wrote, or else the first problem in path order; a missing file counts at its own path.
    ///
    /// The snapshots are counted first. Of a tree with too many, no manifest is read and no transcript is compared: only
    /// what the file `format`, the paths, the modes and the sizes show can be a problem that comes before that one.
    pub fn read<'a>(
        session: &SessionKey,
        leaves: impl IntoIterator<Item = Leaf<'a>>,
    ) -> Result<SessionTree, SessionTreeError> {
        let mut leaves: Vec<Leaf<'a>> = leaves.into_iter().collect();
        leaves.sort_by_key(|leaf| leaf.path);
        if let Some(snapshot) = one_too_many(&leaves, MAX_SNAPSHOTS) {
            let files = Files::sort(&leaves, |_, _| Ok(()))?;
            let earlier = files.first_problem(|_, _| None);
            let path = names::session_path(SessionPath::Manifest { snapshot }).unwrap_or_default();
            let too_many = error(&path, SessionTreeProblem::TooManySnapshots);
            return Err(match earlier {
                // At the same path a missing file comes first.
                Some(earlier) if earlier.path <= too_many.path => earlier,
                _ => too_many,
            });
        }
        let files = Files::sort(&leaves, |snapshot, bytes| {
            read_manifest(session, snapshot, bytes)
        })?;
        if let Some(first) = files.first_problem(compare) {
            return Err(first);
        }
        let by_id = |manifest: Manifest| (manifest.snapshot_id().clone(), manifest);
        Ok(SessionTree {
            session: session.clone(),
            snapshots: files.manifests.into_values().map(by_id).collect(),
        })
    }

    /// The session.
    pub fn session(&self) -> &SessionKey {
        &self.session
    }

    /// The snapshot IDs in the tree, sorted.
    pub fn snapshots(&self) -> Vec<&SnapshotId> {
        self.snapshots.keys().collect()
    }

    /// The manifest of a snapshot that the tree holds.
    pub fn manifest(&self, snapshot: &SnapshotId) -> Option<&Manifest> {
        self.snapshots.get(snapshot)
    }

    /// What a reader does with each snapshot of the tree, given the ledger.
    pub fn judge(&self, ledger: &Ledger) -> Judged {
        let state = ledger.session(&self.session);
        let mut judged = Judged::default();
        for (id, manifest) in &self.snapshots {
            let state = state.as_ref();
            let current = state.filter(|state| state.current().binary_search(id).is_ok());
            let list = match current {
                None => &mut judged.ignored,
                // Entries are equal exactly when their canonical bytes are.
                Some(state) if state.entries(id).contains(manifest.entry()) => &mut judged.used,
                Some(_) => &mut judged.mismatched,
            };
            list.push(id.clone());
        }
        judged
    }

    /// The snapshots to hold after merging two copies of the session under the ledger: `(snapshot, from_theirs)`,
    /// sorted by ID; `from_theirs` is false when `self` has the snapshot. Empty means the ref is deleted. Of more than
    /// [`MAX_SNAPSHOTS`] those with the smallest IDs are held, so that every order of merges ends with the same ones.
    ///
    /// A tree of another session adds nothing, because no tree can hold the snapshots of both.
    pub fn merge(&self, theirs: &SessionTree, ledger: &Ledger) -> Vec<(SnapshotId, bool)> {
        let mut kept = BTreeMap::new();
        if theirs.session == self.session {
            let used = theirs.judge(ledger).used;
            kept.extend(used.into_iter().map(|id| (id, true)));
        }
        let used = self.judge(ledger).used;
        kept.extend(used.into_iter().map(|id| (id, false)));
        kept.into_iter().take(MAX_SNAPSHOTS).collect()
    }

    /// The bytes of the commit for this tree (FORMATS section 4, "The commit"), given the object ID that Git gave
    /// the tree. `None` for an empty tree or an ID that is not 40 or 64 lowercase hex digits.
    pub fn commit(&self, tree_id: &str) -> Option<Vec<u8>> {
        if !names::is_commit_id(tree_id) {
            return None;
        }
        let ends = self.snapshots.values().map(|one| one.body().ended());
        let ended = ends.max().map(Time::seconds)?;
        let who = format!("gitregister <gitregister@localhost> {ended} +0000");
        let session = self.session.id().as_str();
        let text = format!("tree {tree_id}\nauthor {who}\ncommitter {who}\n\nsession {session}\n");
        Some(text.into_bytes())
    }
}

fn error(path: &str, problem: SessionTreeProblem) -> SessionTreeError {
    let path = path.to_string();
    SessionTreeError { path, problem }
}

/// The files of a tree by what they are, with `M` for what is known of a manifest, and what is wrong with them.
struct Files<'a, M> {
    manifests: BTreeMap<&'a str, M>,
    transcripts: BTreeMap<&'a str, Content<'a>>,
    has_format: bool,
    /// The first file that is not valid by itself.
    broken: Option<SessionTreeError>,
}

impl<'a, M> Files<'a, M> {
    /// Goes through the leaves, which are in path order. `open` is given the snapshot in the path of each manifest and
    /// its bytes. The error is a file that a newer version wrote.
    fn sort(
        leaves: &[Leaf<'a>],
        open: impl Fn(&str, &[u8]) -> Result<M, SessionTreeProblem>,
    ) -> Result<Files<'a, M>, SessionTreeError> {
        let mut files = Files {
            manifests: BTreeMap::new(),
            transcripts: BTreeMap::new(),
            has_format: false,
            broken: None,
        };
        let mut rest = leaves;
        while let [leaf, tail @ ..] = rest {
            let is_repeated = tail.first().is_some_and(|next| next.path == leaf.path);
            // A file that is there is not missing, also when it is broken.
            files.has_format |= leaf.path == FORMAT_PATH;
            if let Some(SessionPath::Transcript { snapshot }) = names::parse_session_path(leaf.path)
            {
                files.transcripts.insert(snapshot, leaf.content);
            }
            match check(leaf, is_repeated, &open) {
                Ok(Some((snapshot, manifest))) => {
                    files.manifests.insert(snapshot, manifest);
                }
                Ok(None) => {}
                Err(SessionTreeProblem::Newer) => {
                    return Err(error(leaf.path, SessionTreeProblem::Newer));
                }
                // Go on, because something newer can follow.
                Err(problem) => {
                    let broken = &mut files.broken;
                    broken.get_or_insert_with(|| error(leaf.path, problem));
                }
            }
            rest = tail;
        }
        Ok(files)
    }

    /// The first problem in path order. `compare` says how a transcript differs from its manifest.
    fn first_problem(
        &self,
        compare: impl Fn(&M, &Content<'_>) -> Option<SessionTreeProblem>,
    ) -> Option<SessionTreeError> {
        let no_format = || error(FORMAT_PATH, SessionTreeProblem::NoFormat);
        // The first of two problems at one path is taken, so a broken file is called broken before anything else.
        let problems = [
            self.broken.clone(),
            (!self.has_format).then(no_format),
            self.without_manifest(),
            self.wrong_transcript(compare),
        ];
        let by_path = |a: &SessionTreeError, b: &SessionTreeError| a.path.cmp(&b.path);
        problems.into_iter().flatten().min_by(by_path)
    }

    /// The first transcript that has no manifest.
    fn without_manifest(&self) -> Option<SessionTreeError> {
        let mut snapshots = self.transcripts.keys();
        let snapshot = snapshots.find(|id| !self.manifests.contains_key(*id))?;
        // The path parser gave the ID, so the path exists. Without one this is still a problem.
        let path = names::session_path(SessionPath::Manifest { snapshot }).unwrap_or_default();
        Some(error(&path, SessionTreeProblem::NoManifest))
    }

    /// The first manifest whose transcript is missing or is not the one that it describes.
    fn wrong_transcript(
        &self,
        compare: impl Fn(&M, &Content<'_>) -> Option<SessionTreeProblem>,
    ) -> Option<SessionTreeError> {
        self.manifests.iter().find_map(|(snapshot, manifest)| {
            let problem = match self.transcripts.get(snapshot) {
                None => SessionTreeProblem::NoTranscript,
                Some(content) => compare(manifest, content)?,
            };
            let path =
                names::session_path(SessionPath::Transcript { snapshot }).unwrap_or_default();
            Some(error(&path, problem))
        })
    }
}

/// The snapshot that the path of a manifest names, with what `open` makes of its bytes, or `None` for another file that
/// is valid by itself.
fn check<'a, M>(
    leaf: &Leaf<'a>,
    is_repeated: bool,
    open: impl Fn(&str, &[u8]) -> Result<M, SessionTreeProblem>,
) -> Result<Option<(&'a str, M)>, SessionTreeProblem> {
    let opened = manifest_bytes(leaf).and_then(|found| match found {
        Some((snapshot, bytes)) => open(snapshot, bytes).map(|manifest| Some((snapshot, manifest))),
        None => Ok(None),
    });
    match opened {
        // Whatever else is wrong with the leaf: this version cannot tell what a newer one allows.
        Err(SessionTreeProblem::Newer) => Err(SessionTreeProblem::Newer),
        _ if is_repeated => Err(SessionTreeProblem::Repeated),
        _ if leaf.mode != MODE_FILE => Err(SessionTreeProblem::Mode),
        file => file,
    }
}

/// The bytes of a manifest and the snapshot in its path, or `None` for a transcript and for the file `format`, which is
/// checked here.
fn manifest_bytes<'a>(leaf: &Leaf<'a>) -> Result<Option<(&'a str, &'a [u8])>, SessionTreeProblem> {
    if leaf.path == FORMAT_PATH {
        return match leaf.content {
            Content::Bytes(SESSION_FORMAT) => Ok(None),
            Content::Bytes(bytes) if is_newer_format(bytes) => Err(SessionTreeProblem::Newer),
            Content::Bytes(_) => Err(SessionTreeProblem::BadFormat),
            Content::Measured { .. } => Err(SessionTreeProblem::TooLarge),
        };
    }
    let snapshot = match names::parse_session_path(leaf.path) {
        Some(SessionPath::Manifest { snapshot }) => snapshot,
        Some(SessionPath::Transcript { .. }) => return Ok(None),
        None => return Err(SessionTreeProblem::Shape),
    };
    match leaf.content {
        Content::Bytes(bytes) if bytes.len() <= MAX_CANONICAL_BYTES => Ok(Some((snapshot, bytes))),
        Content::Bytes(_) | Content::Measured { .. } => Err(SessionTreeProblem::TooLarge),
    }
}

/// The manifest with these bytes, if it is the one of `snapshot` and of the session.
fn read_manifest(
    session: &SessionKey,
    snapshot: &str,
    bytes: &[u8],
) -> Result<Manifest, SessionTreeProblem> {
    let manifest = Manifest::parse(bytes).map_err(|error| match error {
        RecordError::NewerVersion => SessionTreeProblem::Newer,
        error => SessionTreeProblem::Manifest(error),
    })?;
    if manifest.snapshot_id().as_str() != snapshot {
        return Err(SessionTreeProblem::NotItsId);
    }
    if manifest.body().session() != session {
        return Err(SessionTreeProblem::OtherSession);
    }
    Ok(manifest)
}

/// True for the name of the format with a version `[1-9][0-9]*` above 1, however long the number is.
fn is_newer_format(bytes: &[u8]) -> bool {
    let version = bytes.strip_prefix(FORMAT_NAME);
    match version.and_then(|rest| rest.strip_suffix(b"\n")) {
        None | Some([] | [b'0', ..] | [b'1']) => false,
        Some(digits) => digits.iter().all(u8::is_ascii_digit),
    }
}

/// The first snapshot beyond `limit`, whatever its directory holds. The leaves are in path order, and so the files of
/// one snapshot are beside each other.
fn one_too_many<'a>(leaves: &[Leaf<'a>], limit: usize) -> Option<&'a str> {
    let snapshots = leaves
        .iter()
        .filter_map(|leaf| match names::parse_session_path(leaf.path)? {
            SessionPath::Manifest { snapshot } | SessionPath::Transcript { snapshot } => {
                Some(snapshot)
            }
        });
    let mut snapshots: Vec<&str> = snapshots.collect();
    snapshots.dedup();
    snapshots.get(limit).copied()
}

/// How a transcript differs from what its manifest states, if it does.
fn compare(manifest: &Manifest, content: &Content<'_>) -> Option<SessionTreeProblem> {
    let stated = manifest.body().transcript();
    let (has_size, has_hash) = match content {
        Content::Bytes(bytes) => {
            let has_size = u64::try_from(bytes.len()) == Ok(stated.bytes());
            // Hashing is the slow part, and a wrong size decides already.
            (has_size, has_size && hex_digest(bytes) == stated.sha256())
        }
        Content::Measured { bytes, sha256 } => {
            (*bytes == stated.bytes(), *sha256 == stated.sha256())
        }
    };
    if !has_size {
        Some(SessionTreeProblem::Size)
    } else if !has_hash {
        Some(SessionTreeProblem::Hash)
    } else {
        None
    }
}
