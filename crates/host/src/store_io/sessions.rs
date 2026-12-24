//! Reading many sessions with few commands, for the check of all of them and for `repair`. A session that is not valid does
//! not stop the others.

use std::collections::BTreeMap;

use register_core::ids::{CommitId, SessionId, SessionKey};
use register_core::record::Manifest;
use register_core::session_tree::SessionTreeProblem;
use register_core::verify::{Contents, Fault, Lost, Transcript};
use register_kernel::limits::MAX_CANONICAL_BYTES;
use register_kernel::names::{self, FORMAT_PATH, SessionPath};
use register_kernel::sha256::hex_digest;

use super::check::{Heads, lost};
use super::ledger::readable;
use super::objects::{Object, TreeFile, tree_of};
use super::refs::damaged;
use super::session::{SessionManifests, Sizes, build, problem};
use super::walk::{Entry, Top, Visitor, Walk};
use super::{Damage, ObjectKind, Store, StoreError};
use crate::{Host, MAX_OUTPUT_BYTES};

/// The most sessions, and the most bytes of their manifests, that are read together.
const SESSIONS: usize = 256;
const BYTES: u64 = 64 * 1024 * 1024;

/// The most bytes of a transcript that can be read: an answer of Git, without the line before the content.
const MAX_TRANSCRIPT: u64 = MAX_OUTPUT_BYTES - 1024;

/// A session, or why it cannot be used.
pub type ReadSession = Result<SessionManifests, StoreError>;

/// What a session tree has, as far as it was read.
struct Tree {
    files: Vec<TreeFile>,
    problem: Option<StoreError>,
}

/// The trees of some sessions, by their number.
struct Trees {
    commits: Vec<CommitId>,
    trees: Vec<Tree>,
    limit: usize,
}

impl Trees {
    fn add(&mut self, file: &Entry) {
        let limit = self.limit;
        let Some((tree, commit)) = self.at(file.root) else {
            return;
        };
        if tree.files.len() >= limit {
            tree.problem.get_or_insert(StoreError::TooLarge {
                commit,
                limit: limit as u64,
            });
            return;
        }
        tree.files.push(TreeFile {
            path: file.path.clone(),
            mode: file.mode,
            id: file.id.clone(),
            size: None,
        });
    }

    fn at(&mut self, root: usize) -> Option<(&mut Tree, CommitId)> {
        Some((self.trees.get_mut(root)?, self.commits.get(root)?.clone()))
    }
}

impl Visitor for Trees {
    fn enters(&mut self, directory: &Entry) -> bool {
        let path = std::str::from_utf8(&directory.path).unwrap_or_default();
        let is_of_snapshot = || {
            let snapshot = path.strip_prefix("snapshots/");
            snapshot.is_some_and(names::is_hash_id)
        };
        let is_full = |tree: &Tree| tree.problem.is_some();
        if path == "snapshots" || is_of_snapshot() {
            return !self.trees.get(directory.root).is_some_and(is_full);
        }
        // The reader of the tree says what is wrong with something at such a path.
        self.add(directory);
        false
    }

    fn lost(&mut self, directory: &Entry, _: Lost) {
        let name = String::from_utf8_lossy(&directory.path).into_owned();
        if let Some((tree, commit)) = self.at(directory.root) {
            let name = match name.as_str() {
                "" => tree_of(&commit),
                _ => name,
            };
            let id = Some(directory.id.as_str());
            tree.problem
                .get_or_insert(damaged(&name, id, Damage::Missing));
        }
    }
}

impl<H: Host> Store<'_, H> {
    /// Reads the first of these sessions, as many as go together and at least one, each from the commit given with it. No
    /// transcript is read, and one that has another size than its manifest states is no problem here.
    pub fn read_sessions(
        &mut self,
        sessions: &[(SessionId, CommitId)],
    ) -> Result<Vec<ReadSession>, StoreError> {
        let sessions = sessions.get(..SESSIONS).unwrap_or(sessions);
        let commits: Vec<&CommitId> = sessions.iter().map(|(_, commit)| commit).collect();
        let tops = self.tops(&commits)?;

        let mut trees = Trees {
            commits: sessions.iter().map(|(_, commit)| commit.clone()).collect(),
            trees: Vec::new(),
            limit: self.limits.session_files,
        };
        trees.trees.resize_with(sessions.len(), || Tree {
            files: Vec::new(),
            problem: None,
        });
        let roots = tops.iter().enumerate();
        let roots: Vec<(usize, String)> = roots
            .filter_map(|(number, top)| Some((number, top.as_ref().ok()?.tree.id.clone())))
            .collect();
        let mut walk = Walk::new(roots.into_iter());
        while let Some(files) = walk.next(self, &mut trees)? {
            files.iter().for_each(|file| trees.add(file));
        }
        self.measure_files(&mut trees.trees)?;

        // What has to be read of each session, until that is enough for one time.
        let mut wanted: Vec<Object> = Vec::new();
        let mut plans = Vec::new();
        let mut bytes = 0u64;
        for ((top, tree), (session, commit)) in tops.into_iter().zip(trees.trees).zip(sessions) {
            let start = wanted.len();
            let plan = plan(top, tree);
            if let Ok(plan) = &plan {
                wanted.extend(plan.wanted.iter().map(|(_, object)| object.clone()));
            }
            let added = wanted.get(start..).unwrap_or_default();
            let sizes = added.iter().map(|object| object.size);
            bytes = sizes.fold(bytes, u64::saturating_add);
            if bytes > BYTES && !plans.is_empty() {
                wanted.truncate(start);
                break;
            }
            plans.push((session, commit, plan));
        }
        let mut contents: Vec<Option<Vec<u8>>> = Vec::with_capacity(wanted.len());
        self.each(&wanted, &mut |_, content| {
            contents.push(content.map(<[u8]>::to_vec));
        })?;
        let mut contents = contents.into_iter();
        let read = plans
            .into_iter()
            .map(|(session, commit, plan)| session_of(session, commit, plan?, &mut contents));
        Ok(read.collect())
    }

    /// Finds out the size of every file. That of one that is missing stays unknown.
    fn measure_files(&mut self, trees: &mut [Tree]) -> Result<(), StoreError> {
        let files = trees.iter().flat_map(|tree| &tree.files);
        let ids: Vec<String> = files.map(|file| file.id.clone()).collect();
        let sizes = self.measure(&ids)?;
        let files = trees.iter_mut().flat_map(|tree| &mut tree.files);
        for (file, object) in files.zip(sizes) {
            let blob = object.filter(|object| object.kind == ObjectKind::Blob);
            file.size = blob.map(|blob| blob.size);
        }
        Ok(())
    }

    /// Checks the sessions of the store that the report is about, or all of them: the commit and the tree of each, and the
    /// transcripts in it. It never holds more transcripts than go into one answer of Git, which is one when it is large.
    pub fn check_sessions(
        &mut self,
        heads: &Heads,
        report: &mut Contents<'_>,
    ) -> Result<(), StoreError> {
        heads.broken.iter().for_each(|one| report.broken_ref(one));
        let sessions: Vec<(SessionId, CommitId)> = heads
            .sessions
            .iter()
            .filter(|(session, _)| report.has_session(session))
            .map(|(session, commit)| (session.clone(), commit.clone()))
            .collect();
        let mut rest = sessions.as_slice();
        while !rest.is_empty() && !report.problems().is_hopeless() {
            let read = self.read_sessions(rest)?;
            let (now, later) = rest.split_at(read.len().min(rest.len()));
            let mut wanted: Vec<(&SessionId, &SessionManifests, &Manifest)> = Vec::new();
            let mut objects = Vec::new();
            for ((session, commit), read) in now.iter().zip(&read) {
                let manifests = match read {
                    Ok(manifests) => manifests,
                    Err(error) => {
                        let (file, fault) = error.in_session(commit).ok_or(error.clone())?;
                        report.invalid(session, commit, file.as_deref(), fault);
                        continue;
                    }
                };
                for snapshot in manifests.snapshots() {
                    if !report.has_snapshot(session, snapshot) {
                        continue;
                    }
                    let Some(manifest) = manifests.manifest(snapshot) else {
                        continue;
                    };
                    let stated = manifest.body().transcript().bytes();
                    let found = match manifests.transcript(snapshot) {
                        None => Transcript::Lost(Lost::Missing),
                        Some(blob) if blob.size != stated => Transcript::OtherSize,
                        Some(blob) if blob.size > MAX_TRANSCRIPT => {
                            Transcript::Lost(Lost::TooLarge)
                        }
                        Some(blob) => {
                            wanted.push((session, manifests, manifest));
                            objects.push(blob.clone());
                            continue;
                        }
                    };
                    report.snapshot(session, commit, manifest, &found);
                }
            }
            self.each(&objects, &mut |number, content| {
                let Some((session, manifests, manifest)) = wanted.get(number) else {
                    return;
                };
                let found = match content {
                    None => Transcript::Lost(Lost::Missing),
                    Some(content) => Transcript::Read {
                        bytes: content.len() as u64,
                        sha256: hex_digest(content),
                    },
                };
                report.snapshot(session, manifests.commit(), manifest, &found);
            })?;
            rest = later;
        }
        Ok(())
    }
}

/// What has to be read of a session.
struct Plan {
    top: Top,
    files: Vec<TreeFile>,
    /// `format` and the manifests, with their paths.
    wanted: Vec<(String, Object)>,
}

fn plan(top: Result<Top, StoreError>, tree: Tree) -> Result<Plan, StoreError> {
    let top = top?;
    if let Some(problem) = tree.problem {
        return Err(problem);
    }
    let mut wanted = Vec::new();
    for file in &tree.files {
        let Ok(path) = std::str::from_utf8(&file.path) else {
            continue;
        };
        let place = names::parse_session_path(path);
        if path == FORMAT_PATH || matches!(place, Some(SessionPath::Manifest { .. })) {
            let blob = readable(path, file, MAX_CANONICAL_BYTES as u64)?;
            wanted.extend(blob.map(|blob| (path.to_string(), blob)));
        }
    }
    let files = tree.files;
    Ok(Plan { top, files, wanted })
}

/// The session that a plan was made for. The next contents are those that it wants.
fn session_of(
    id: &SessionId,
    commit: &CommitId,
    plan: Plan,
    contents: &mut impl Iterator<Item = Option<Vec<u8>>>,
) -> ReadSession {
    let mut read: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    let mut lost = None;
    // All of them are taken, because those of the next session follow.
    for ((path, object), content) in plan.wanted.iter().zip(contents) {
        match content {
            Some(content) => drop(read.insert(path, content)),
            None => {
                lost.get_or_insert(damaged(path, Some(&object.id), Damage::Missing));
            }
        }
    }
    if let Some(error) = lost {
        return Err(error);
    }
    let refuse = || StoreError::SessionCommit {
        commit: commit.clone(),
    };
    let key = key_of(id, &read).ok_or_else(refuse)?;
    let Top { text, tree } = plan.top;
    let manifests = build(
        &key,
        commit,
        &tree,
        &plan.files,
        &read,
        Some(text),
        Sizes::Stated,
    )?;
    if key.id() != id {
        let snapshots = manifests.snapshots();
        let snapshot = snapshots.first().map_or("", |snapshot| snapshot.as_str());
        let path = names::session_path(SessionPath::Manifest { snapshot }).unwrap_or_default();
        return Err(StoreError::Session {
            commit: commit.clone(),
            error: problem(&path, SessionTreeProblem::OtherSession),
        });
    }
    Ok(manifests)
}

/// The key of a session, which only its manifests say. When none of them is of this session, another one makes the reader
/// of the tree say what is wrong.
fn key_of(id: &SessionId, contents: &BTreeMap<&str, Vec<u8>>) -> Option<SessionKey> {
    let manifests = contents
        .values()
        .filter_map(|bytes| Manifest::parse(bytes).ok());
    let mut other = None;
    for manifest in manifests {
        let key = manifest.body().session();
        if key.id() == id {
            return Some(key.clone());
        }
        other.get_or_insert(key.clone());
    }
    other.or_else(|| SessionKey::new("none:none"))
}

impl StoreError {
    /// What is wrong with the session at `commit`, in the words of the reports and with the path in its tree. None when the
    /// error is that Git gave no answer.
    pub fn in_session(&self, commit: &CommitId) -> Option<(Option<String>, Fault)> {
        Some(match self {
            StoreError::Session { error, .. } => (
                Some(error.path.clone()),
                Fault::Session(error.problem.clone()),
            ),
            StoreError::SessionCommit { .. } => (None, Fault::SessionCommit),
            StoreError::TooLarge { .. } => (None, Fault::Lost(Lost::TooLarge)),
            StoreError::Damaged { name, damage, .. } => {
                let is_path = !name.starts_with(commit.as_str());
                (is_path.then(|| name.clone()), Fault::Lost(lost(*damage)))
            }
            _ => return None,
        })
    }
}
